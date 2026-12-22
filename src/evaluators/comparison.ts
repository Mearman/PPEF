/**
 * The inference of one comparison between two SUTs, shared by the claims evaluator and the exploratory evaluator so that both call a difference significant by the same rule.
 */

import {
	bootstrapIndependentDifferenceInterval,
	bootstrapMeanInterval,
} from "../statistical/bootstrap.js";
import type { BootstrapOptions, ConfidenceInterval } from "../statistical/bootstrap.js";
import { mean } from "../statistical/descriptive.js";
import { cohensDz } from "../statistical/effect-size.js";
import { cohensD, mannWhitneyUTest } from "../statistical/mann-whitney-u.js";
import { benjaminiHochberg } from "../statistical/multiple-comparisons.js";
import { wilcoxonSignedRank } from "../statistical/wilcoxon.js";
import { inCaseOrder } from "./observations.js";

/**
 * The computed statistics of one comparison, before correction.
 */
export interface Comparison {
	n: number;
	primaryValue?: number;
	baselineValue?: number;
	interval?: ConfidenceInterval;
	test: "wilcoxon-signed-rank" | "mann-whitney-u";
	pValue?: number;
	effectSize?: number;
}

const isConstant = (values: readonly number[]): boolean => values.every((v) => v === values[0]);

/**
 * Compare two SUTs' per-case values.
 *
 * @param primary - SUT values by case ID
 * @param baseline - Baseline values by case ID
 * @param pairing - `paired` uses the cases both ran; `independent` uses each sample whole
 * @param options - Bootstrap settings
 * @returns The statistics; the interval and p-value are absent with no observation
 */
export const compareObservations = (
	primary: Map<string, number>,
	baseline: Map<string, number>,
	pairing: "paired" | "independent",
	options: BootstrapOptions,
): Comparison => {
	if (pairing === "independent") {
		const a = inCaseOrder(primary);
		const b = inCaseOrder(baseline);
		const n = Math.min(a.length, b.length);
		const test = "mann-whitney-u";
		if (n === 0) return { n, test };
		return {
			n,
			test,
			primaryValue: mean(a),
			baselineValue: mean(b),
			interval: bootstrapIndependentDifferenceInterval(a, b, options),
			pValue: mannWhitneyUTest(a, b).pValue,
			// With no variation in either sample the standardised difference is undefined, not zero
			effectSize:
				n > 1 && !(isConstant(a) && isConstant(b))
					? cohensD(a, b) * Math.sign(mean(a) - mean(b))
					: undefined,
		};
	}

	const shared = [...primary.keys()].filter((caseId) => baseline.has(caseId));
	const a = inCaseOrder(primary, [...shared]);
	const b = inCaseOrder(baseline, [...shared]);
	const test = "wilcoxon-signed-rank";
	if (shared.length === 0) return { n: 0, test };
	const differences = a.map((value, index) => value - b[index]);
	return {
		n: shared.length,
		test,
		primaryValue: mean(a),
		baselineValue: mean(b),
		interval: bootstrapMeanInterval(differences, options),
		pValue: wilcoxonSignedRank(differences).pValue,
		effectSize: cohensDz(differences),
	};
};

/**
 * Something carrying a p-value to be corrected within its family.
 */
export interface Correctable {
	family: string;
	alpha: number;
	pValue: number;
	interval: ConfidenceInterval;
	apply: (adjustedPValue: number, significant: boolean) => void;
}

/**
 * Apply Benjamini-Hochberg within each family and label each comparison significant when the correction rejects its test and the interval of the difference excludes zero.
 *
 * @param comparisons - Every tested comparison
 */
export const correctFamilies = (comparisons: Correctable[]): void => {
	const families = new Map<string, Correctable[]>();
	for (const comparison of comparisons) {
		const members = families.get(comparison.family) ?? [];
		members.push(comparison);
		families.set(comparison.family, members);
	}
	for (const members of families.values()) {
		const { adjusted } = benjaminiHochberg(members.map((m) => m.pValue));
		for (const [index, member] of members.entries()) {
			const excludesZero = member.interval.lower > 0 || member.interval.upper < 0;
			member.apply(adjusted[index], adjusted[index] <= member.alpha && excludesZero);
		}
	}
};
