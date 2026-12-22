/**
 * Evaluator Configuration Zod Schemas
 *
 * Runtime-validated schemas for all evaluator config types.
 * Existing interfaces in types/evaluator.ts remain for class implementations;
 * these schemas are used by the CLI for config validation and JSON schema generation.
 */

import { z } from "zod";

// ============================================================================
// Shared Enums
// ============================================================================

/**
 * Built-in evaluation types.
 */
export const EvaluationTypeSchema = z
	.enum(["claims", "robustness", "metrics", "exploratory", "custom"])
	.describe("Evaluation type");
export type EvaluationTypeSchema = z.infer<typeof EvaluationTypeSchema>;

/**
 * Direction of comparison for claims.
 */
export const ComparisonDirectionSchema = z.enum(["greater", "less"]).describe("Asserted direction");
export type ComparisonDirectionSchema = z.infer<typeof ComparisonDirectionSchema>;

/**
 * Scope of claim validity.
 */
export const ValidityScopeSchema = z
	.enum(["global", "caseClass", "parameterRange", "localStructure"])
	.describe("Scope of claim validity");
export type ValidityScopeSchema = z.infer<typeof ValidityScopeSchema>;

/**
 * Metric direction for ranking interpretation.
 */
export const MetricDirectionSchema = z
	.enum(["higher-better", "lower-better"])
	.describe("Metric direction for ranking");
export type MetricDirectionSchema = z.infer<typeof MetricDirectionSchema>;

/**
 * Criterion type for metrics evaluation.
 */
export const MetricsCriterionTypeSchema = z
	.enum(["threshold", "baseline", "target-range"])
	.describe("Type of metrics criterion");
export type MetricsCriterionTypeSchema = z.infer<typeof MetricsCriterionTypeSchema>;

/**
 * Threshold comparison operator.
 */
export const ThresholdOperatorSchema = z
	.enum(["gt", "gte", "lt", "lte", "eq"])
	.describe("Comparison operator");
export type ThresholdOperatorSchema = z.infer<typeof ThresholdOperatorSchema>;

// ============================================================================
// Base Config
// ============================================================================

/**
 * Base configuration shared by all evaluators.
 */
export const EvaluatorConfigBase = z.object({
	name: z.string().optional().describe("Human-readable evaluator name"),
	description: z.string().optional().describe("Evaluator description"),
	options: z
		.record(z.string(), z.unknown())
		.optional()
		.describe("Additional evaluator-specific options"),
});

// ============================================================================
// Claims Evaluator
// ============================================================================

/**
 * Primitive value type for scope constraints.
 */
const PrimitiveSchema = z.union([z.string(), z.number(), z.boolean(), z.null()]);

const scopeSelection = {
	scopeConstraints: z
		.record(z.string(), z.union([PrimitiveSchema, z.array(PrimitiveSchema)]))
		.optional()
		.describe("Allowed values by key: caseClass, or a run configuration key"),
	parameterRanges: z
		.record(z.string(), z.tuple([z.number(), z.number()]))
		.optional()
		.describe("Inclusive [minimum, maximum] by run configuration key"),
};

const claimBase = {
	claimId: z.string().min(1).describe("Unique claim identifier"),
	description: z.string().min(1).describe("Human-readable claim description"),
	scope: ValidityScopeSchema,
	tags: z.array(z.string()).optional().describe("Tags for filtering"),
	citation: z.string().optional().describe("Citation/reference for the claim"),
};

/**
 * One setting of a claim judged over several.
 */
export const ClaimSettingSchema = z.strictObject({
	settingId: z.string().min(1).describe("Unique setting identifier"),
	sut: z.string().min(1).optional().describe("SUT of this setting"),
	baseline: z.string().min(1).optional().describe("Baseline of this setting"),
	...scopeSelection,
});

const measuredClaim = {
	...claimBase,
	...scopeSelection,
	sut: z.string().min(1).describe("SUT being evaluated"),
	metric: z.string().min(1).describe("Metric being assessed"),
	direction: ComparisonDirectionSchema,
	settings: z
		.array(ClaimSettingSchema)
		.min(1)
		.optional()
		.describe("Settings the claim is judged in"),
};

const significanceLevel = z.number().gt(0).lt(1);

const IntervalClaimSchema = z.strictObject({
	...measuredClaim,
	kind: z.literal("interval").optional(),
	baseline: z.string().min(1).optional().describe("Comparator; omit for an absolute claim"),
	threshold: z.number().optional().describe("Threshold on the difference, or on the value"),
	significanceLevel: significanceLevel.optional().describe("Primary level (default: 0.05)"),
	secondarySignificanceLevel: significanceLevel.optional().describe("Stricter level, reported"),
	family: z.string().min(1).optional().describe("Benjamini-Hochberg family (default: metric)"),
	pairing: z.enum(["paired", "independent"]).optional().describe("Default: paired"),
	pairingRationale: z.string().min(1).optional().describe("Why no pairing exists"),
});

const PointClaimSchema = z.strictObject({
	...measuredClaim,
	kind: z.literal("point"),
	threshold: z.number().describe("Fixed reference value"),
});

const DocumentedClaimSchema = z.strictObject({
	...claimBase,
	kind: z.literal("documented"),
	documentation: z
		.strictObject({
			outcome: z.enum(["satisfied", "violated", "inconclusive"]),
			comparison: z.string().min(1),
			citations: z.array(z.string().min(1)).min(1),
		})
		.optional()
		.describe("Documented comparison with prior work; pending without one"),
});

/**
 * A single evaluation claim (hypothesis). Unknown keys are rejected, so that a misspelt or unsupported field cannot silently change an outcome.
 */
export const EvaluationClaimSchema = z
	.discriminatedUnion("kind", [IntervalClaimSchema, PointClaimSchema, DocumentedClaimSchema])
	.meta({
		title: "EvaluationClaim",
		description: "An evaluation claim (hypothesis)",
	});
export type EvaluationClaimSchema = z.infer<typeof EvaluationClaimSchema>;

/**
 * Claims evaluator configuration.
 */
export const ClaimsEvaluatorConfigSchema = EvaluatorConfigBase.extend({
	$schema: z.string().optional().describe("JSON schema of the file, for editors"),
	claims: z.array(EvaluationClaimSchema).min(1).describe("Claims to evaluate"),
	significanceLevel: significanceLevel.optional().describe("Primary level (default: 0.05)"),
	secondarySignificanceLevel: significanceLevel.optional().describe("Stricter level, reported"),
	iterations: z.number().int().min(1).optional().describe("Bootstrap resamples (default: 10000)"),
	seed: z.number().int().optional().describe("Bootstrap seed (default: 42)"),
	minObservations: z
		.number()
		.int()
		.min(5)
		.optional()
		.describe("Fewest observations that decide an interval claim (default: 5)"),
})
	// A misspelt setting must not silently fall back to its default
	.strict()
	.meta({
		title: "ClaimsEvaluatorConfig",
		description: "Configuration for the claims evaluator",
	});
export type ClaimsEvaluatorConfigSchema = z.infer<typeof ClaimsEvaluatorConfigSchema>;

// ============================================================================
// Metrics Evaluator
// ============================================================================

/**
 * A single metrics evaluation criterion.
 *
 * Uses superRefine to enforce that the correct sub-fields are present
 * for each criterion type (threshold requires threshold field, etc.).
 */
export const MetricsCriterionSchema = z
	.object({
		criterionId: z.string().min(1).describe("Unique criterion identifier"),
		description: z.string().min(1).describe("Human-readable description"),
		type: MetricsCriterionTypeSchema,
		metric: z.string().min(1).describe("Metric to evaluate"),
		sut: z.string().min(1).describe('SUT to evaluate (or "*" for all SUTs)'),
		threshold: z
			.object({
				operator: ThresholdOperatorSchema,
				value: z.number().describe("Threshold value"),
			})
			.optional()
			.describe("Threshold operator and value (required when type is threshold)"),
		baseline: z
			.object({
				sut: z.string().min(1).describe("Baseline SUT identifier"),
				operator: ThresholdOperatorSchema,
			})
			.optional()
			.describe("Baseline comparison (required when type is baseline)"),
		targetRange: z
			.object({
				min: z.number().optional().describe("Minimum value"),
				max: z.number().optional().describe("Maximum value"),
				minInclusive: z.boolean().optional().describe("Whether min is inclusive"),
				maxInclusive: z.boolean().optional().describe("Whether max is inclusive"),
			})
			.optional()
			.describe("Target range (required when type is target-range)"),
		scopeConstraints: z
			.object({
				caseClass: z
					.union([z.string(), z.array(z.string())])
					.optional()
					.describe("Case class filter"),
			})
			.optional()
			.describe("Optional scope constraints"),
		tags: z.array(z.string()).optional().describe("Tags for filtering"),
	})
	.superRefine((data, ctx) => {
		if (data.type === "threshold" && !data.threshold) {
			ctx.addIssue({
				code: "custom",
				message: 'Criterion type "threshold" requires the "threshold" field',
				path: ["threshold"],
			});
		}
		if (data.type === "baseline" && !data.baseline) {
			ctx.addIssue({
				code: "custom",
				message: 'Criterion type "baseline" requires the "baseline" field',
				path: ["baseline"],
			});
		}
		if (data.type === "target-range" && !data.targetRange) {
			ctx.addIssue({
				code: "custom",
				message: 'Criterion type "target-range" requires the "targetRange" field',
				path: ["targetRange"],
			});
		}
	})
	.meta({
		title: "MetricsCriterion",
		description: "A metrics evaluation criterion",
	});
export type MetricsCriterionSchema = z.infer<typeof MetricsCriterionSchema>;

/**
 * Metrics evaluator configuration.
 */
export const MetricsEvaluatorConfigSchema = EvaluatorConfigBase.extend({
	criteria: z.array(MetricsCriterionSchema).min(1).describe("Criteria to evaluate"),
}).meta({
	title: "MetricsEvaluatorConfig",
	description: "Configuration for the metrics evaluator",
});
export type MetricsEvaluatorConfigSchema = z.infer<typeof MetricsEvaluatorConfigSchema>;

// ============================================================================
// Robustness Evaluator
// ============================================================================

/**
 * Robustness evaluator configuration.
 */
export const RobustnessEvaluatorConfigSchema = EvaluatorConfigBase.extend({
	metrics: z.array(z.string().min(1)).min(1).describe("Metrics to analyze"),
	perturbations: z.array(z.string().min(1)).min(1).describe("Perturbations applied"),
	intensityLevels: z.array(z.number()).optional().describe("Intensity levels tested"),
	runsPerLevel: z
		.number()
		.int()
		.min(1)
		.optional()
		.describe("Number of runs per perturbation level"),
}).meta({
	title: "RobustnessEvaluatorConfig",
	description: "Configuration for the robustness evaluator",
});
export type RobustnessEvaluatorConfigSchema = z.infer<typeof RobustnessEvaluatorConfigSchema>;

// ============================================================================
// Exploratory Evaluator
// ============================================================================

/**
 * Exploratory evaluator configuration.
 */
export const ExploratoryEvaluatorConfigSchema = EvaluatorConfigBase.extend({
	metrics: z
		.array(z.string().min(1))
		.optional()
		.describe("Metrics to analyze (all if not specified)"),
	suts: z.array(z.string().min(1)).optional().describe("SUTs to include (all if not specified)"),
	metricDirections: z
		.record(z.string(), MetricDirectionSchema)
		.optional()
		.describe("Metric directions for ranking interpretation"),
	significanceLevel: z
		.number()
		.min(0)
		.max(1)
		.optional()
		.describe("Significance level for statistical tests (default: 0.05)"),
	computeCorrelations: z.boolean().optional().describe("Whether to compute metric correlations"),
	analyzeCaseClassEffects: z.boolean().optional().describe("Whether to analyze case-class effects"),
}).meta({
	title: "ExploratoryEvaluatorConfig",
	description: "Configuration for the exploratory evaluator",
});
export type ExploratoryEvaluatorConfigSchema = z.infer<typeof ExploratoryEvaluatorConfigSchema>;

// ============================================================================
// Custom Evaluator
// ============================================================================

/**
 * Custom evaluator configuration.
 * Uses catchall to allow arbitrary additional properties.
 */
export const CustomEvaluatorConfigSchema = EvaluatorConfigBase.extend({
	customType: z.string().min(1).describe("Custom evaluator type name"),
})
	.catchall(z.unknown())
	.meta({
		title: "CustomEvaluatorConfig",
		description: "Configuration for a custom evaluator",
	});
export type CustomEvaluatorConfigSchema = z.infer<typeof CustomEvaluatorConfigSchema>;

// ============================================================================
// Evaluator Entry (for ExperimentConfig.evaluators array)
// ============================================================================

/**
 * A single evaluator entry combining type discriminant with config.
 */
export const EvaluatorEntrySchema = z
	.discriminatedUnion("type", [
		z.object({ type: z.literal("claims"), config: ClaimsEvaluatorConfigSchema }),
		z.object({ type: z.literal("metrics"), config: MetricsEvaluatorConfigSchema }),
		z.object({ type: z.literal("robustness"), config: RobustnessEvaluatorConfigSchema }),
		z.object({ type: z.literal("exploratory"), config: ExploratoryEvaluatorConfigSchema }),
		z.object({ type: z.literal("custom"), config: CustomEvaluatorConfigSchema }),
	])
	.meta({
		title: "EvaluatorEntry",
		description: "An evaluator configuration entry",
	});
export type EvaluatorEntrySchema = z.infer<typeof EvaluatorEntrySchema>;
