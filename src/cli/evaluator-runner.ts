/**
 * Validate an evaluator configuration and run the evaluator on results, for the `evaluate` command and for the evaluators declared in an experiment configuration.
 */

import type { z } from "zod";

import {
	EvaluatorRegistry,
	ClaimsEvaluator,
	RobustnessEvaluator,
	MetricsEvaluator,
	ExploratoryEvaluator,
} from "../evaluators/index.js";
import type { AggregatedResult } from "../types/aggregate.js";
import type {
	EvaluationContext,
	EvaluationOutput,
	EvaluationSummary,
	EvaluationType,
	ValidationResult,
} from "../types/evaluator.js";
import type { EvaluationResult } from "../types/result.js";
import {
	ClaimsEvaluatorConfigSchema,
	RobustnessEvaluatorConfigSchema,
	MetricsEvaluatorConfigSchema,
	ExploratoryEvaluatorConfigSchema,
} from "./evaluator-schemas.js";

/** What an evaluator runs on. */
export interface EvaluatorInput {
	aggregates: AggregatedResult[];
	rawResults?: EvaluationResult[];
	source: string;
}

/** A configuration that passed validation, ready to run. */
export interface PreparedEvaluator {
	warnings: string[];
	run: (input: EvaluatorInput) => { output: EvaluationOutput<unknown>; summary: EvaluationSummary };
}

const parse = <T>(schema: z.ZodType<T>, rawConfig: unknown): T => {
	const parsed = schema.safeParse(rawConfig);
	if (!parsed.success) {
		const issues = parsed.error.issues.map((i) => `  - ${i.path.join(".")}: ${i.message}`);
		throw new Error(`Evaluator configuration validation failed:\n${issues.join("\n")}`);
	}
	return parsed.data;
};

const check = (validation: ValidationResult): string[] => {
	if (!validation.valid) {
		const errors = (validation.errors ?? []).map((e) => `  - ${e}`);
		throw new Error(`Evaluator configuration validation failed:\n${errors.join("\n")}`);
	}
	return validation.warnings ?? [];
};

const context = (input: EvaluatorInput): EvaluationContext => ({
	aggregates: input.aggregates,
	rawResults: input.rawResults,
	metadata: { source: input.source },
});

/**
 * Validate an evaluator's configuration before anything is run.
 *
 * @param type - Evaluator type
 * @param rawConfig - Unvalidated configuration
 * @returns The evaluator bound to its configuration
 * @throws {Error} When the type is unsupported or the configuration is invalid
 */
export const prepareEvaluator = (type: EvaluationType, rawConfig: unknown): PreparedEvaluator => {
	switch (type) {
		case "claims": {
			const evaluator = EvaluatorRegistry.getOrThrow("claims", ClaimsEvaluator);
			const config = parse(ClaimsEvaluatorConfigSchema, rawConfig);
			return {
				warnings: check(evaluator.validateConfig(config)),
				run: (input) => {
					const output = evaluator.evaluate(config, context(input));
					return { output, summary: evaluator.summarize(output) };
				},
			};
		}
		case "metrics": {
			const evaluator = EvaluatorRegistry.getOrThrow("metrics", MetricsEvaluator);
			const config = parse(MetricsEvaluatorConfigSchema, rawConfig);
			return {
				warnings: check(evaluator.validateConfig(config)),
				run: (input) => {
					const output = evaluator.evaluate(config, context(input));
					return { output, summary: evaluator.summarize(output) };
				},
			};
		}
		case "exploratory": {
			const evaluator = EvaluatorRegistry.getOrThrow("exploratory", ExploratoryEvaluator);
			const config = parse(ExploratoryEvaluatorConfigSchema, rawConfig);
			return {
				warnings: check(evaluator.validateConfig(config)),
				run: (input) => {
					const output = evaluator.evaluate(config, context(input));
					return { output, summary: evaluator.summarize(output) };
				},
			};
		}
		case "robustness": {
			const evaluator = EvaluatorRegistry.getOrThrow("robustness", RobustnessEvaluator);
			const config = parse(RobustnessEvaluatorConfigSchema, rawConfig);
			return {
				warnings: check(evaluator.validateConfig(config)),
				run: (input) => {
					if (!input.rawResults || input.rawResults.length === 0) {
						throw new Error("Robustness evaluation requires raw results, but none found");
					}
					const output = evaluator.evaluate(config, input.rawResults);
					return { output, summary: evaluator.summarize(output) };
				},
			};
		}
		default:
			throw new Error(`Unsupported evaluator type: ${type}`);
	}
};
