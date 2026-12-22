/**
 * Observations: one value per SUT and case, the unit every claim and comparison is computed on.
 */

import { mean } from "../statistical/descriptive.js";
import type { ScopeSelection } from "../types/claims.js";
import type { EvaluationResult } from "../types/result.js";

/**
 * Get a metric value from a result, from the top-level metrics first and then `metrics.numeric`.
 *
 * @param result - Evaluation result
 * @param metric - Metric name
 * @returns The value, or undefined when the result has no finite value of the metric
 */
export const metricValue = (result: EvaluationResult, metric: string): number | undefined => {
	const top = result.metrics[metric];
	const value = typeof top === "number" ? top : result.metrics.numeric[metric];
	return Number.isFinite(value) ? value : undefined;
};

/**
 * Whether a run falls within a scope selection.
 *
 * @param result - Evaluation result
 * @param selection - Constraints and ranges
 * @returns True when every constraint and range holds
 */
export const inScope = (result: EvaluationResult, selection: ScopeSelection): boolean => {
	for (const [key, allowed] of Object.entries(selection.scopeConstraints ?? {})) {
		const actual = key === "caseClass" ? result.run.caseClass : result.run.config?.[key];
		if (actual === undefined) return false;
		if (!(Array.isArray(allowed) ? allowed : [allowed]).includes(actual)) return false;
	}
	for (const [key, [minimum, maximum]] of Object.entries(selection.parameterRanges ?? {})) {
		const actual = result.run.config?.[key];
		if (typeof actual !== "number" || actual < minimum || actual > maximum) return false;
	}
	return true;
};

/**
 * Mean of a metric per case over a set of runs (repetitions of a case are one observation).
 *
 * @param runs - Runs of one SUT
 * @param metric - Metric name
 * @returns Value by case ID; a case with no finite value is absent
 */
export const valuesByCase = (runs: EvaluationResult[], metric: string): Map<string, number> => {
	const collected = new Map<string, number[]>();
	for (const result of runs) {
		const value = metricValue(result, metric);
		if (value === undefined) continue;
		const existing = collected.get(result.run.caseId) ?? [];
		existing.push(value);
		collected.set(result.run.caseId, existing);
	}
	return new Map(
		[...collected].map(([caseId, values]) => [caseId, mean(values.sort((a, b) => a - b))]),
	);
};

/**
 * Values in case ID order, so that resampling does not depend on the order of the runs.
 *
 * @param values - Value by case ID
 * @param caseIds - Cases to take, all present in `values`
 * @returns The values ordered by case ID
 */
export const inCaseOrder = (values: Map<string, number>, caseIds?: string[]): number[] =>
	(caseIds ?? [...values.keys()])
		.sort()
		.map((caseId) => values.get(caseId))
		.filter((value): value is number => value !== undefined);
