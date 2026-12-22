/**
 * Aggregation Functions
 *
 * Pure functions for computing aggregated statistics from evaluation results.
 * These functions are extracted from inline table generation code to ensure
 * separation of concerns.
 */

import { bootstrapMeanInterval } from "../statistical/bootstrap.js";
import { cohensDz } from "../statistical/effect-size.js";
import { wilcoxonSignedRank } from "../statistical/wilcoxon.js";
import { inCaseOrder, valuesByCase } from "../evaluators/observations.js";
import type { ComparisonMetrics, SummaryStats } from "../types/aggregate.js";
import type { EvaluationResult } from "../types/result.js";

/**
 * Compute summary statistics for an array of numbers.
 *
 * @param values - Array of numeric values
 * @returns Summary statistics
 */
export const computeSummaryStats = (values: number[]): SummaryStats => {
	if (values.length === 0) {
		return {
			n: 0,
			mean: Number.NaN,
			median: Number.NaN,
			min: Number.NaN,
			max: Number.NaN,
		};
	}

	const n = values.length;
	const sorted = [...values].sort((a, b) => a - b);
	const sum = values.reduce((accumulator, v) => accumulator + v, 0);
	const mean = sum / n;
	const min = sorted[0];
	const max = sorted[n - 1];

	// Median
	const midIndex = Math.floor(n / 2);
	const median = n % 2 === 0 ? (sorted[midIndex - 1] + sorted[midIndex]) / 2 : sorted[midIndex];

	// Standard deviation (sample)
	let std: number | undefined;
	if (n > 1) {
		const squaredDiffs = values.map((v) => (v - mean) ** 2);
		const variance = squaredDiffs.reduce((accumulator, v) => accumulator + v, 0) / (n - 1);
		std = Math.sqrt(variance);
	}

	// Bootstrap interval, which assumes no distribution; sorted so it does not depend on input order
	let confidence95: [number, number] | undefined;
	if (n > 1) {
		const { lower, upper } = bootstrapMeanInterval(sorted);
		confidence95 = [lower, upper];
	}

	// Percentiles
	const p25 = sorted[Math.floor(n * 0.25)];
	const p75 = sorted[Math.floor(n * 0.75)];

	return {
		n,
		mean,
		median,
		min,
		max,
		std,
		confidence95,
		sum,
		p25,
		p75,
	};
};

/**
 * Compute speedup ratio (baseline / treatment).
 *
 * @param baselineTime - Baseline execution time
 * @param treatmentTime - Treatment execution time
 * @returns Speedup ratio
 */
export const computeSpeedup = (baselineTime: number, treatmentTime: number): number => {
	if (treatmentTime === 0) return Infinity;
	return baselineTime / treatmentTime;
};

/**
 * Compute maximum speedup from multiple pairs.
 *
 * @param pairs - Array of [baseline, treatment] time pairs
 * @returns Maximum speedup ratio
 */
export const computeMaxSpeedup = (pairs: [number, number][]): number => {
	if (pairs.length === 0) return 0;
	return Math.max(...pairs.map(([b, t]) => computeSpeedup(b, t)));
};

/**
 * Compute comparison metrics between primary and baseline results.
 *
 * @param primaryResults - Full result objects from primary SUT
 * @param baselineResults - Full result objects from baseline SUT
 * @param metricName - Metric to compare
 * @returns Comparison metrics
 */
export const computeComparison = (
	primaryResults: EvaluationResult[],
	baselineResults: EvaluationResult[],
	metricName: string,
): ComparisonMetrics => {
	// One observation per case, matched between the two SUTs
	const primaryByCase = valuesByCase(primaryResults, metricName);
	const baselineByCase = valuesByCase(baselineResults, metricName);
	const shared = [...primaryByCase.keys()].filter((id) => baselineByCase.has(id));

	if (shared.length === 0) {
		return {
			deltas: { default: 0 },
			ratios: { default: 1 },
		};
	}

	const primaryValues = inCaseOrder(primaryByCase, [...shared]);
	const baselineValues = inCaseOrder(baselineByCase, [...shared]);
	const differences = primaryValues.map((value, index) => value - baselineValues[index]);

	const primaryStats = computeSummaryStats(primaryValues);
	const baselineStats = computeSummaryStats(baselineValues);

	const delta = primaryStats.mean - baselineStats.mean;
	const ratio = baselineStats.mean === 0 ? Infinity : primaryStats.mean / baselineStats.mean;

	const test = wilcoxonSignedRank(differences);

	return {
		deltas: { default: delta },
		ratios: { default: ratio },
		betterRate: differences.filter((d) => d > 0).length / differences.length,
		testedMetric: metricName,
		wStatistic: test.statistic,
		pValue: test.pValue,
		effectSize: cohensDz(differences),
	};
};

/**
 * Compute rankings from results.
 *
 * @param results - Results to rank
 * @param metricName - Metric to rank by
 * @param ascending - Sort ascending (lower is better)
 * @returns Ranked results with positions
 */
export const computeRankings = (
	results: EvaluationResult[],
	metricName: string,
	ascending = false,
): { result: EvaluationResult; rank: number; value: number }[] => {
	const withValues = results
		.map((result) => ({
			result,
			value: result.metrics.numeric[metricName] ?? Number.NaN,
		}))
		.filter(({ value }) => !Number.isNaN(value));

	// Sort
	withValues.sort((a, b) => (ascending ? a.value - b.value : b.value - a.value));

	// Assign ranks
	return withValues.map((item, index) => ({
		...item,
		rank: index + 1,
	}));
};
