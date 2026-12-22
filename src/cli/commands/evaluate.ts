/**
 * Evaluate Command
 *
 * Evaluates results using the extensible evaluator system.
 * Supports claims, robustness, metrics, and custom evaluators.
 */

import { readFile, writeFile } from "node:fs/promises";

import type { Command } from "commander";

import type { ICommandLogger, IFileSystem } from "../command-deps.js";
import { toBufferEncoding } from "../type-utils.js";
import type { EvaluationType } from "../../types/evaluator.js";
import { prepareEvaluator } from "../evaluator-runner.js";
import { aggregateResults } from "../../aggregation/pipeline.js";
import type { AggregatedResult } from "../../types/aggregate.js";
import type { EvaluationResult } from "../../types/result.js";
import { LaTeXRenderer } from "../../renderers/latex-renderer.js";

/**
 * Supported output formats.
 */
type OutputFormat = "json" | "json-pretty" | "latex" | "markdown";

/**
 * Execute evaluate command with injected dependencies.
 *
 * This function is exported for testing.
 *
 * @param aggregatesFile - Path to a results or aggregates JSON file
 * @param options - Command options
 * @param dependencies - Injected dependencies
 */
export async function executeEvaluate(
	aggregatesFile: string,
	options: {
		type: EvaluationType;
		config?: string;
		output?: string;
		format?: OutputFormat;
		verbose?: boolean;
	},
	dependencies: {
		logger: ICommandLogger;
		fileSystem: IFileSystem;
		processExit: (code: number) => never;
	},
): Promise<void> {
	const { logger, fileSystem, processExit } = dependencies;

	try {
		logger.header("Evaluating Results");

		// Load aggregates
		logger.info(`Reading aggregates from: ${aggregatesFile}`);
		const content = await fileSystem.readFile(aggregatesFile, "utf-8");
		// eslint-disable-next-line @typescript-eslint/no-unsafe-assignment -- JSON.parse returns any; shape validated below
		const data: {
			aggregates?: AggregatedResult[];
			results?: EvaluationResult[];
		} = JSON.parse(content);

		// Raw results keep the per-case observations that claims and comparisons are paired on; aggregates are derived from them
		let aggregates: AggregatedResult[];
		let rawResults: EvaluationResult[] | undefined;

		if (Array.isArray(data.results) && data.results.length > 0) {
			rawResults = data.results;
			aggregates = aggregateResults(data.results);
			logger.info(`Found ${String(rawResults.length)} raw results`);
		} else if (Array.isArray(data.aggregates)) {
			aggregates = data.aggregates;
			logger.info(`Found ${String(aggregates.length)} aggregated results`);
		} else {
			throw new Error("Invalid file: must contain a non-empty 'results' or an 'aggregates' array");
		}

		// Load evaluator config as raw JSON (validated per type)
		let rawConfig: unknown;
		if (options.config) {
			logger.info(`Loading evaluator config from: ${options.config}`);
			const configContent = await fileSystem.readFile(options.config, "utf-8");
			rawConfig = JSON.parse(configContent);
		} else {
			logger.warn("No evaluator config provided - using default empty config");
			rawConfig = {};
		}

		logger.info(`Evaluator type: ${options.type}`);
		logger.subheader("Validating evaluator configuration...");
		const prepared = prepareEvaluator(options.type, rawConfig);
		for (const warning of prepared.warnings) {
			logger.warn(`  - ${warning}`);
		}
		logger.info("Configuration valid");

		logger.subheader("Running evaluation...");
		const { output, summary } = prepared.run({ aggregates, rawResults, source: aggregatesFile });

		logger.info(`Evaluation complete: ${output.type}`);

		// Display summary
		if (options.verbose) {
			logger.subheader("Evaluation Summary");
			logger.info(`Total items: ${summary.total}`);
			if (summary.passed !== undefined) {
				logger.info(`Passed: ${summary.passed}`);
			}
			if (summary.failed !== undefined) {
				logger.info(`Failed: ${summary.failed}`);
			}
			if (summary.inconclusive !== undefined) {
				logger.info(`Inconclusive: ${summary.inconclusive}`);
			}
			if (summary.passRate !== undefined) {
				logger.info(`Pass rate: ${(summary.passRate * 100).toFixed(1)}%`);
			}
			if (summary.additional) {
				logger.info(`Additional:`);
				for (const [key, value] of Object.entries(summary.additional)) {
					logger.info(`  ${key}: ${value}`);
				}
			}
		}

		// Determine output path
		const format = options.format ?? "json-pretty";
		// Never the input path, whatever it is called
		const defaultOutputName = `${aggregatesFile.replace(/(-aggregates|-results)?(-[^/]*)?\.json$/, "$2")}-evaluation-${options.type}`;
		const outputPath = options.output ?? defaultOutputName;

		// Format and write output
		logger.subheader("Writing output...");
		let outputContent: string;
		let outputFilename: string;

		if (format === "latex") {
			// Use LaTeX renderer
			const renderer = new LaTeXRenderer();
			const rendered = renderer.renderEvaluation(output);
			outputContent = rendered.content;
			outputFilename = rendered.filename;
			if (options.output) {
				outputFilename = options.output;
			}
			await fileSystem.writeFile(outputFilename, outputContent, "utf-8");
		} else {
			// JSON output
			outputContent =
				format === "json-pretty" ? JSON.stringify(output, null, 2) : JSON.stringify(output);
			outputFilename = outputPath.endsWith(".json") ? outputPath : `${outputPath}.json`;
			await fileSystem.writeFile(outputFilename, outputContent, "utf-8");
		}

		logger.info(`Output written to: ${outputFilename}`);
		logger.info("");
		logger.info("Evaluation completed successfully!");
	} catch (error) {
		if (error instanceof Error) {
			logger.error(error.message);
			if (options.verbose && error.stack) {
				logger.debug(error.stack);
			}
		} else {
			logger.error(String(error));
		}
		processExit(1);
	}
}

const VALID_OUTPUT_FORMATS = new Set<string>(["json", "json-pretty", "latex", "markdown"]);

const EVALUATION_TYPE_MAP = new Map<string, EvaluationType>([
	["claims", "claims"],
	["robustness", "robustness"],
	["metrics", "metrics"],
	["exploratory", "exploratory"],
	["custom", "custom"],
]);

function toEvaluationType(value: string): EvaluationType {
	const mapped = EVALUATION_TYPE_MAP.get(value);
	if (mapped === undefined) {
		throw new Error(`Invalid evaluation type: ${value}`);
	}
	return mapped;
}

function isOutputFormat(value: unknown): value is OutputFormat {
	return typeof value === "string" && VALID_OUTPUT_FORMATS.has(value);
}

/**
 * Register the evaluate command.
 *
 * @param program - Commander program instance
 */
export function registerEvaluateCommand(program: Command): void {
	program
		.command("evaluate")
		.description("Evaluate results using the extensible evaluator system")
		.argument("<input-file>", "Path to a results or aggregates JSON file")
		.requiredOption("-t, --type <type>", "Evaluation type (claims|robustness|metrics|custom)")
		.option("-c, --config <path>", "Evaluator configuration JSON file")
		.option("-o, --output <path>", "Output file path")
		.option(
			"-f, --format <format>",
			"Output format (json|json-pretty|latex|markdown)",
			"json-pretty",
		)
		.option("-v, --verbose", "Verbose output with summary statistics")
		.action(async (aggregatesFile: string, options: Record<string, unknown>) => {
			const { createLogger } = await import("../logger.js");

			const logger = createLogger();

			const parsedOptions: {
				type: EvaluationType;
				config?: string;
				output?: string;
				format?: OutputFormat;
				verbose?: boolean;
			} = {
				type: toEvaluationType(String(options.type)),
				config: typeof options.config === "string" ? options.config : undefined,
				output: typeof options.output === "string" ? options.output : undefined,
				format: isOutputFormat(options.format) ? options.format : undefined,
				verbose: typeof options.verbose === "boolean" ? options.verbose : undefined,
			};

			await executeEvaluate(aggregatesFile, parsedOptions, {
				logger,
				fileSystem: {
					readFile: (path: string, encoding: string) => readFile(path, toBufferEncoding(encoding)),
					writeFile: (path: string, data: string, encoding: string) =>
						writeFile(path, data, toBufferEncoding(encoding)),
				},
				processExit: (code: number) => process.exit(code),
			});
		});
}
