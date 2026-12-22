/**
 * Evaluation Claims Type Definitions
 *
 * A claim is a testable assertion about a SUT, registered before the runs that adjudicate it. Each claim is decided by one of three rules, chosen by its `kind`:
 *
 * - `interval` (default): a bias-corrected bootstrap confidence interval against a threshold, for a comparison with a baseline or an absolute assertion on the SUT alone;
 * - `point`: the measured value against a fixed reference value;
 * - `documented`: a documented comparison with prior work, for assertions that cannot be computed.
 *
 * A claim of either computed kind can be judged over several settings, stated with the claim.
 */

import type { Primitive } from "./case.js";

/**
 * Scope of claim validity.
 *
 * - `global`: Claim should hold across all cases
 * - `caseClass`: Claim holds within specific case classes
 * - `parameterRange`: Claim holds for specific parameter ranges
 * - `localStructure`: Claim depends on local graph structure
 */
export type ValidityScope = "global" | "caseClass" | "parameterRange" | "localStructure";

/**
 * Asserted direction.
 */
export type ComparisonDirection = "greater" | "less";

/**
 * Selection of the runs a claim or setting covers.
 */
export interface ScopeSelection {
	/**
	 * Allowed values by key. The key `caseClass` matches the run's case class; every other key matches the run's configuration.
	 */
	scopeConstraints?: Record<string, Primitive | Primitive[]>;

	/** Inclusive [minimum, maximum] by configuration key */
	parameterRanges?: Record<string, [number, number]>;
}

/**
 * One setting of a claim judged over several, for example one method at one budget.
 *
 * A setting overrides the claim's SUT, baseline and selection keys that it names.
 */
export interface ClaimSetting extends ScopeSelection {
	settingId: string;
	sut?: string;
	baseline?: string;
}

/**
 * Fields common to every claim.
 */
export interface ClaimBase {
	/** Unique identifier for this claim */
	claimId: string;

	/** Human-readable description */
	description: string;

	/** Scope of validity */
	scope: ValidityScope;

	/** Tags for filtering */
	tags?: readonly string[];

	/** Citation/reference for the claim */
	citation?: string;
}

/**
 * Fields common to claims computed from runs.
 */
export interface MeasuredClaim extends ClaimBase, ScopeSelection {
	/** SUT being evaluated */
	sut: string;

	/** Metric being assessed */
	metric: string;

	/** Asserted direction */
	direction: ComparisonDirection;

	/**
	 * Settings the claim is judged in. The claim is satisfied only if every setting is, violated only if every setting is, and inconclusive otherwise; it is pending while any setting is.
	 */
	settings?: ClaimSetting[];
}

/**
 * A claim decided by the interval rule.
 *
 * With a `baseline` it compares the two SUTs on the cases in scope; without one it is absolute, on the SUT's own values.
 */
export interface IntervalClaim extends MeasuredClaim {
	kind?: "interval";

	/** Comparator, omitted for an absolute claim */
	baseline?: string;

	/** Value the interval must lie beyond: of the difference (SUT - baseline), or of the SUT's value when absolute (default 0) */
	threshold?: number;

	/** Primary significance level; the interval has confidence 1 - level (default 0.05) */
	significanceLevel?: number;

	/** Stricter level, reported beside the outcome without deciding it */
	secondarySignificanceLevel?: number;

	/** Benjamini-Hochberg family of the comparison (default: the metric) */
	family?: string;

	/**
	 * `paired` (default) matches the two SUTs case by case; `independent` is for disjoint samples and needs `pairingRationale`.
	 */
	pairing?: "paired" | "independent";

	/** Why no pairing exists */
	pairingRationale?: string;
}

/**
 * A point check of the measured mean against a fixed reference value.
 */
export interface PointClaim extends MeasuredClaim {
	kind: "point";

	/** Reference value */
	threshold: number;
}

/**
 * A claim adjudicated by documentation, such as originality against prior work.
 */
export interface DocumentedClaim extends ClaimBase {
	kind: "documented";

	/** The documented comparison; the claim is pending without one */
	documentation?: {
		outcome: "satisfied" | "violated" | "inconclusive";
		comparison: string;
		citations: string[];
	};
}

/**
 * An evaluation claim (hypothesis).
 */
export type EvaluationClaim = IntervalClaim | PointClaim | DocumentedClaim;

/**
 * Status of a claim evaluation.
 *
 * `pending` means the runs that would adjudicate the claim have not been made.
 */
export type ClaimStatus = "satisfied" | "violated" | "inconclusive" | "pending";

/**
 * Evidence supporting a claim evaluation.
 */
export interface ClaimEvidence {
	/** Number of observations: paired cases, or cases of the SUT for an absolute or point claim (the smaller sample when independent) */
	n: number;

	/** Cases in scope that have runs but give no observation: no value of the metric, or no pair */
	excludedCases?: number;

	/** Mean SUT value over the observations */
	primaryValue?: number;

	/** Mean baseline value over the observations */
	baselineValue?: number;

	/** primaryValue - baselineValue */
	delta?: number;

	/** primaryValue / baselineValue, absent when the baseline is zero */
	ratio?: number;

	/** Bias-corrected bootstrap interval of the mean difference, or of the mean for an absolute claim */
	interval?: { lower: number; upper: number; level: number };

	/** The outcome at the secondary level */
	secondary?: {
		interval: { lower: number; upper: number; level: number };
		status: ClaimStatus;
	};

	/** Significance test of a comparison */
	test?: "wilcoxon-signed-rank" | "mann-whitney-u";

	/** Unadjusted p-value */
	pValue?: number;

	/** Benjamini-Hochberg adjusted p-value within the family */
	adjustedPValue?: number;

	/** Whether the correction rejects the test and the interval of the difference excludes zero */
	significant?: boolean;

	/** Cohen's d_z (Cohen's d when independent); descriptive only */
	effectSize?: number;
}

/**
 * Result of one setting of a claim.
 */
export interface SettingEvaluation {
	settingId: string;
	status: ClaimStatus;
	evidence: ClaimEvidence;
	reason?: string;
}

/**
 * Result of evaluating a single claim.
 */
export interface ClaimEvaluation {
	/** The claim being evaluated */
	claim: EvaluationClaim;

	/** Evaluation status */
	status: ClaimStatus;

	/** Supporting evidence, absent for documented claims and claims judged over settings */
	evidence?: ClaimEvidence;

	/** Results of each setting */
	settings?: SettingEvaluation[];

	/** Number of settings with each status */
	tallies?: Record<ClaimStatus, number>;

	/** Reason for an inconclusive status */
	inconclusiveReason?: string;

	/** Reason for a pending status */
	pendingReason?: string;

	/** Additional notes */
	notes?: string[];
}

/**
 * Summary of all claim evaluations.
 */
export interface ClaimEvaluationSummary {
	/** Schema version */
	version: string;

	/** Generation timestamp */
	timestamp: string;

	/** Individual claim evaluations */
	evaluations: ClaimEvaluation[];

	/** Summary statistics */
	summary: {
		/** Total claims evaluated */
		total: number;

		/** Claims satisfied */
		satisfied: number;

		/** Claims violated */
		violated: number;

		/** Claims inconclusive */
		inconclusive: number;

		/** Claims pending */
		pending: number;

		/** Satisfaction rate (satisfied / (satisfied + violated)) */
		satisfactionRate: number;
	};
}
