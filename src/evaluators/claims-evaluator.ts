/**
 * Claims Evaluator
 *
 * Decides registered claims from raw evaluation results:
 *
 * 1. a claim whose runs have not been made is pending;
 * 2. otherwise the runs in its validity scope give one observation per case;
 * 3. an interval claim is satisfied when the bias-corrected bootstrap interval of the mean (paired difference, or value) lies wholly beyond the threshold in the asserted direction, violated when it lies wholly on the other side, and inconclusive when it overlaps the threshold or there are too few observations;
 * 4. the significance test, its Benjamini-Hochberg correction and the effect size are reported beside the outcome and never decide it.
 */

import type {
	ClaimEvaluation,
	ClaimEvaluationSummary,
	ClaimEvidence,
	ClaimSetting,
	ClaimStatus,
	ComparisonDirection,
	EvaluationClaim,
	IntervalClaim,
	PointClaim,
	SettingEvaluation,
} from "../types/claims.js";
import type {
	IEvaluator,
	ClaimsEvaluatorConfig,
	ClaimsEvaluatorData,
	EvaluationContext,
	Evaluator,
	EvaluationOutput,
	EvaluationSummary,
	ValidationResult,
} from "../types/evaluator.js";
import type { EvaluationResult } from "../types/result.js";
import { bootstrapMeanInterval } from "../statistical/bootstrap.js";
import type { BootstrapOptions, ConfidenceInterval } from "../statistical/bootstrap.js";
import { mean } from "../statistical/descriptive.js";
import { compareObservations, correctFamilies } from "./comparison.js";
import type { Correctable } from "./comparison.js";
import { inCaseOrder, inScope, valuesByCase } from "./observations.js";

/** Fewest observations from which an interval claim can be decided. */
export const MINIMUM_OBSERVATIONS = 5;

const DEFAULT_SIGNIFICANCE = 0.05;

/** A decided claim or setting, before it is placed in a claim evaluation. */
interface Judgement {
	status: ClaimStatus;
	evidence: ClaimEvidence;
	reason?: string;
}

const intervalStatus = (
	interval: ConfidenceInterval,
	threshold: number,
	direction: ComparisonDirection,
): ClaimStatus => {
	const above = interval.lower > threshold;
	const below = interval.upper < threshold;
	if (!above && !below) return "inconclusive";
	return above === (direction === "greater") ? "satisfied" : "violated";
};

const isLevel = (value: number): boolean => value > 0 && value < 1;

const caseCount = (runs: EvaluationResult[]): number => new Set(runs.map((r) => r.run.caseId)).size;

/** The evidence field recording cases that have runs but no observation, omitted when there are none. */
const excluded = (count: number): { excludedCases?: number } =>
	count > 0 ? { excludedCases: count } : {};

/**
 * Claims evaluator - evaluates registered claims against raw results.
 */
export class ClaimsEvaluator
	implements Evaluator<ClaimsEvaluatorConfig, EvaluationContext, ClaimsEvaluatorData>, IEvaluator
{
	/** Type identifier */
	readonly type = "claims" as const;

	/** Schema version */
	private static readonly VERSION = "2.0.0";

	/**
	 * Validate claims evaluator configuration.
	 *
	 * @param config - Configuration to validate
	 * @returns Validation result
	 */
	validateConfig(config: ClaimsEvaluatorConfig): ValidationResult {
		const errors: string[] = [];
		const warnings: string[] = [];

		if (!Array.isArray(config.claims)) {
			errors.push("claims must be an array");
			return { valid: false, errors, warnings };
		}

		if (config.claims.length === 0) {
			warnings.push("No claims provided - evaluation will produce empty results");
		}

		if (config.minObservations !== undefined && config.minObservations < MINIMUM_OBSERVATIONS) {
			errors.push(`minObservations must be at least ${String(MINIMUM_OBSERVATIONS)}`);
		}
		if (config.iterations !== undefined && !(config.iterations >= 1)) {
			errors.push("iterations must be at least 1");
		}
		for (const level of [config.significanceLevel, config.secondarySignificanceLevel]) {
			if (level !== undefined && !isLevel(level)) {
				errors.push("significance levels must lie strictly between 0 and 1");
			}
		}

		const identifiers = new Set<string>();
		for (const [index, claim] of config.claims.entries()) {
			errors.push(...this.validateClaim(claim, index));
			warnings.push(...this.unselectedScope(claim, index));
			if (identifiers.has(claim.claimId)) {
				errors.push(`Claim[${String(index)}]: duplicate claimId ${claim.claimId}`);
			}
			identifiers.add(claim.claimId);
		}

		return {
			valid: errors.length === 0,
			errors: errors.length > 0 ? errors : undefined,
			warnings: warnings.length > 0 ? warnings : undefined,
		};
	}

	/**
	 * Warn of a claim whose scope is narrower than global while nothing selects its runs.
	 *
	 * @param claim - Claim to check
	 * @param index - Index in claims array (for the message)
	 * @returns At most one warning
	 */
	private unselectedScope(claim: EvaluationClaim, index: number): string[] {
		if (claim.kind === "documented" || claim.scope === "global") return [];
		const selects = [claim, ...(claim.settings ?? [])].some(
			(selection) => selection.scopeConstraints ?? selection.parameterRanges,
		);
		return selects
			? []
			: [
					`Claim[${String(index)}]: scope is ${claim.scope} but no scopeConstraints or parameterRanges select runs, so it is decided on all cases`,
				];
	}

	/**
	 * Validate a single claim.
	 *
	 * @param claim - Claim to validate
	 * @param index - Index in claims array (for error messages)
	 * @returns Array of error messages
	 */
	private validateClaim(claim: EvaluationClaim, index: number): string[] {
		const errors: string[] = [];
		const prefix = `Claim[${String(index)}]`;

		if (!claim.claimId) errors.push(`${prefix}: claimId is required`);
		if (!claim.description) errors.push(`${prefix}: description is required`);
		if (!["global", "caseClass", "parameterRange", "localStructure"].includes(claim.scope)) {
			errors.push(`${prefix}: scope must be a valid ValidityScope`);
		}
		if (claim.kind === "documented") {
			if (claim.documentation?.citations.length === 0) {
				errors.push(`${prefix}: a documented comparison needs at least one citation`);
			}
			return errors;
		}

		if (!claim.sut) errors.push(`${prefix}: sut is required`);
		if (!claim.metric) errors.push(`${prefix}: metric is required`);
		if (!["greater", "less"].includes(claim.direction)) {
			errors.push(`${prefix}: direction must be 'greater' or 'less'`);
		}
		if (claim.threshold !== undefined && !Number.isFinite(claim.threshold)) {
			errors.push(`${prefix}: threshold must be a number`);
		}
		if (claim.settings?.length === 0) {
			errors.push(`${prefix}: settings must not be empty`);
		}
		const settingIds = claim.settings?.map((setting) => setting.settingId) ?? [];
		if (new Set(settingIds).size < settingIds.length) {
			errors.push(`${prefix}: settingId values must be distinct`);
		}
		if (claim.kind === "point") return errors;

		for (const level of [claim.significanceLevel, claim.secondarySignificanceLevel]) {
			if (level !== undefined && !isLevel(level)) {
				errors.push(`${prefix}: significance levels must lie strictly between 0 and 1`);
			}
		}
		if (claim.pairing === "independent" && !claim.pairingRationale) {
			errors.push(`${prefix}: independent samples need a pairingRationale`);
		}
		return errors;
	}

	/**
	 * Evaluate claims against raw results.
	 *
	 * @param config - Claims evaluator configuration
	 * @param input - Evaluation context; `rawResults` is required
	 * @returns Evaluation output
	 * @throws {Error} When the context has no raw results
	 */
	evaluate(
		config: ClaimsEvaluatorConfig,
		input: EvaluationContext,
	): EvaluationOutput<ClaimsEvaluatorData> {
		const results = input.rawResults;
		if (!results) {
			throw new Error(
				"Claims are decided from paired observations: provide rawResults (a results file, not an aggregates file)",
			);
		}

		const comparisons: Correctable[] = [];
		const evaluations = config.claims.map((claim) =>
			this.evaluateClaim(claim, config, results, comparisons),
		);
		// Fills in the adjusted p-values once every family is complete
		correctFamilies(comparisons);

		return {
			type: "claims",
			version: ClaimsEvaluator.VERSION,
			timestamp: new Date().toISOString(),
			data: this.createClaimSummary(evaluations),
			metadata: {
				inputSource: input.metadata?.source,
				config,
			},
		};
	}

	private evaluateClaim(
		claim: EvaluationClaim,
		config: ClaimsEvaluatorConfig,
		results: EvaluationResult[],
		comparisons: Correctable[],
	): ClaimEvaluation {
		if (claim.kind === "documented") {
			return claim.documentation
				? { claim, status: claim.documentation.outcome, notes: [claim.documentation.comparison] }
				: { claim, status: "pending", pendingReason: "No documented comparison with prior work" };
		}

		const judge = (setting?: ClaimSetting): Judgement => {
			const sut = setting?.sut ?? claim.sut;
			const selection = {
				scopeConstraints: { ...claim.scopeConstraints, ...setting?.scopeConstraints },
				parameterRanges: { ...claim.parameterRanges, ...setting?.parameterRanges },
			};
			const runsOf = (id: string): EvaluationResult[] =>
				results.filter((r) => r.run.sut === id && inScope(r, selection));
			return claim.kind === "point"
				? this.judgePoint(claim, sut, runsOf)
				: this.judgeInterval(
						claim,
						config,
						sut,
						setting?.baseline ?? claim.baseline,
						runsOf,
						comparisons,
					);
		};

		if (!claim.settings) {
			const { status, evidence, reason } = judge();
			return {
				claim,
				status,
				evidence,
				inconclusiveReason: status === "inconclusive" ? reason : undefined,
				pendingReason: status === "pending" ? reason : undefined,
			};
		}

		const settings: SettingEvaluation[] = claim.settings.map((setting) => ({
			settingId: setting.settingId,
			...judge(setting),
		}));
		const tallies: Record<ClaimStatus, number> = {
			satisfied: 0,
			violated: 0,
			inconclusive: 0,
			pending: 0,
		};
		for (const setting of settings) tallies[setting.status]++;

		let status: ClaimStatus = "inconclusive";
		if (tallies.pending > 0) status = "pending";
		else if (tallies.satisfied === settings.length) status = "satisfied";
		else if (tallies.violated === settings.length) status = "violated";

		return {
			claim,
			status,
			settings,
			tallies,
			inconclusiveReason: status === "inconclusive" ? "Settings do not agree" : undefined,
			pendingReason: status === "pending" ? "Some settings have no runs" : undefined,
		};
	}

	private judgePoint(
		claim: PointClaim,
		sut: string,
		runsOf: (id: string) => EvaluationResult[],
	): Judgement {
		const runs = runsOf(sut);
		if (runs.length === 0) {
			return { status: "pending", evidence: { n: 0 }, reason: `No runs of ${sut} in scope` };
		}
		const values = inCaseOrder(valuesByCase(runs, claim.metric));
		const left = excluded(caseCount(runs) - values.length);
		if (values.length === 0) {
			return {
				status: "inconclusive",
				evidence: { n: 0, ...left },
				reason: `No run of ${sut} has a value of ${claim.metric}`,
			};
		}
		const measured = mean(values);
		const beyond =
			claim.direction === "greater" ? measured > claim.threshold : measured < claim.threshold;
		return {
			status: beyond ? "satisfied" : "violated",
			evidence: { n: values.length, primaryValue: measured, ...left },
		};
	}

	private judgeInterval(
		claim: IntervalClaim,
		config: ClaimsEvaluatorConfig,
		sut: string,
		baseline: string | undefined,
		runsOf: (id: string) => EvaluationResult[],
		comparisons: Correctable[],
	): Judgement {
		const runs = runsOf(sut);
		const baselineRuns = baseline === undefined ? undefined : runsOf(baseline);
		const missing = [
			runs.length === 0 ? sut : undefined,
			baselineRuns?.length === 0 ? baseline : undefined,
		].filter((id) => id !== undefined);
		if (missing.length > 0) {
			return {
				status: "pending",
				evidence: { n: 0 },
				reason: `No runs of ${missing.join(" or ")} in scope`,
			};
		}

		const alpha = claim.significanceLevel ?? config.significanceLevel ?? DEFAULT_SIGNIFICANCE;
		const secondaryAlpha = claim.secondarySignificanceLevel ?? config.secondarySignificanceLevel;
		const minimum = config.minObservations ?? MINIMUM_OBSERVATIONS;
		const threshold = claim.threshold ?? 0;
		const primaryValues = valuesByCase(runs, claim.metric);
		const baselineValues = baselineRuns && valuesByCase(baselineRuns, claim.metric);

		const inferAt = (level: number): { evidence: ClaimEvidence; interval?: ConfidenceInterval } => {
			const options: BootstrapOptions = {
				level,
				iterations: config.iterations,
				seed: config.seed,
			};
			if (baselineValues === undefined) {
				const values = inCaseOrder(primaryValues);
				if (values.length === 0) return { evidence: { n: 0 } };
				const interval = bootstrapMeanInterval(values, options);
				return {
					evidence: { n: values.length, primaryValue: mean(values), interval },
					interval,
				};
			}
			const comparison = compareObservations(
				primaryValues,
				baselineValues,
				claim.pairing ?? "paired",
				options,
			);
			const { primaryValue, baselineValue } = comparison;
			const delta =
				primaryValue === undefined || baselineValue === undefined
					? undefined
					: primaryValue - baselineValue;
			const ratio =
				primaryValue === undefined || baselineValue === undefined || baselineValue === 0
					? undefined
					: primaryValue / baselineValue;
			return { evidence: { ...comparison, delta, ratio }, interval: comparison.interval };
		};

		const { evidence, interval } = inferAt(1 - alpha);
		// Independent samples share no cases, so each side is counted on its own
		const cases =
			claim.pairing === "independent" && baselineRuns
				? caseCount(runs) + caseCount(baselineRuns)
				: caseCount([...runs, ...(baselineRuns ?? [])]);
		const used =
			claim.pairing === "independent" && baselineValues
				? primaryValues.size + baselineValues.size
				: evidence.n;
		Object.assign(evidence, excluded(cases - used));
		const enough = evidence.n >= minimum;
		const statusAt = (candidate: ConfidenceInterval | undefined): ClaimStatus =>
			enough && candidate ? intervalStatus(candidate, threshold, claim.direction) : "inconclusive";

		if (secondaryAlpha !== undefined && interval) {
			const secondary = inferAt(1 - secondaryAlpha).interval;
			if (secondary) evidence.secondary = { interval: secondary, status: statusAt(secondary) };
		}

		// Too few observations to decide also keeps a comparison out of its correction family
		if (enough && interval && evidence.pValue !== undefined) {
			comparisons.push({
				family: claim.family ?? claim.metric,
				alpha,
				pValue: evidence.pValue,
				interval,
				apply: (adjustedPValue, significant) => {
					evidence.adjustedPValue = adjustedPValue;
					evidence.significant = significant;
				},
			});
		}

		const status = statusAt(interval);
		let reason: string | undefined;
		if (!enough) {
			reason = `${String(evidence.n)} observations, fewer than ${String(minimum)}`;
		} else if (status === "inconclusive") {
			reason = "The confidence interval overlaps the threshold";
		}
		return { status, evidence, reason };
	}

	/**
	 * Create a claim evaluation summary.
	 *
	 * @param evaluations - Completed claim evaluations
	 * @returns Summary with counts and rates
	 */
	private createClaimSummary(evaluations: ClaimEvaluation[]): ClaimEvaluationSummary {
		const count = (status: ClaimStatus): number =>
			evaluations.filter((e) => e.status === status).length;
		const satisfied = count("satisfied");
		const violated = count("violated");
		const definitive = satisfied + violated;

		return {
			version: ClaimsEvaluator.VERSION,
			timestamp: new Date().toISOString(),
			evaluations,
			summary: {
				total: evaluations.length,
				satisfied,
				violated,
				inconclusive: count("inconclusive"),
				pending: count("pending"),
				satisfactionRate: definitive > 0 ? satisfied / definitive : 0,
			},
		};
	}

	/**
	 * Summarize evaluation output.
	 *
	 * @param output - Evaluation output to summarize
	 * @returns Summary statistics
	 */
	summarize(output: EvaluationOutput<ClaimsEvaluatorData>): EvaluationSummary {
		const { summary } = output.data;

		return {
			total: summary.total,
			passed: summary.satisfied,
			failed: summary.violated,
			inconclusive: summary.inconclusive,
			passRate: summary.satisfactionRate,
			additional: {
				pending: summary.pending,
				satisfactionRate: summary.satisfactionRate,
			},
		};
	}
}
