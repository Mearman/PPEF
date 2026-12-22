## [2.0.3](https://github.com/Mearman/ppef/compare/v2.0.2...v2.0.3) (2026-12-22)

### Build System

* **deps:** bump zod from 4.5.4 to 4.6.6 ([47244b6](https://github.com/Mearman/ppef/commit/47244b6c8db68748ccecf954c04795984b9fbb63))

## [2.0.2](https://github.com/Mearman/ppef/compare/v2.0.1...v2.0.2) (2026-12-22)

### Bug Fixes

* **aggregation:** compare only the metrics the baseline has ([613f6e2](https://github.com/Mearman/ppef/commit/613f6e2b6bc23cde46d6a4eccf6f05a65c68b8d7))
* **claims:** report excluded cases and reject ambiguous configurations ([26df5f0](https://github.com/Mearman/ppef/commit/26df5f0bc7fcf821acf34f5462fe99cb6da7e696))
* **executor:** keep at least one concurrent io slot ([a5d4ac2](https://github.com/Mearman/ppef/commit/a5d4ac212f5b8a3d3a061253c0b6189248f27a22))
* **statistical:** correct the rank sum test for ties and far tails ([f528189](https://github.com/Mearman/ppef/commit/f528189b14b2d65f090265590545de4682003927))

## [2.0.1](https://github.com/Mearman/ppef/compare/v2.0.0...v2.0.1) (2026-12-22)

### Bug Fixes

* **package:** add the licence file and field ([226dd84](https://github.com/Mearman/ppef/commit/226dd844f6d572faf0e7618f1a176eaecfd37f30))
* **package:** leave compiled tests out of the published package ([e4faaa4](https://github.com/Mearman/ppef/commit/e4faaa4b41e1ea857ebb16305ea2e1f621431817))

## [2.0.0](https://github.com/Mearman/ppef/compare/v1.6.4...v2.0.0) (2026-12-22)

### ⚠ BREAKING CHANGES

* the claims evaluator needs raw results (pass a results file to `ppef evaluate`);
  `direction: "equal"` and `minEffectSize` are removed and unknown claim fields are rejected;
  a `threshold` with `direction: "less"` is a value of the signed difference, not a magnitude;
  evidence fields changed (`interval`, `adjustedPValue`, no NaN placeholders); comparisons report
  `wStatistic` instead of `uStatistic`; `getTValue` is removed.

### Features

* decide claims by the paired interval procedure ([2120a74](https://github.com/Mearman/ppef/commit/2120a74ca7a444f41ef00b456927692f6df8b512))
* **statistical:** add the inference procedures of claim evaluation ([da5f452](https://github.com/Mearman/ppef/commit/da5f4526c4c6a501b3df22385c068e8fb4499907))

### Bug Fixes

* **cli:** name the offending field when a claim is invalid ([74bb036](https://github.com/Mearman/ppef/commit/74bb0369b3f8ea5dc7d079bb60d1aa44d75111c9))
* **cli:** validate an evaluator entry against the schema of its type ([dd77255](https://github.com/Mearman/ppef/commit/dd772550182228ecd23340c63fd2ee3177f404be))
* **executor:** record failed runs and each run's configuration ([bdf887c](https://github.com/Mearman/ppef/commit/bdf887ccf9f1b55adc3eb6c8bfa3c0d108d9a2de))
* **python:** make the cli subcommands reachable ([f0b6e03](https://github.com/Mearman/ppef/commit/f0b6e03231cfbd14db0d7d310793246688ab9ae5))
* **python:** satisfy the linter and type checker on failed-run records ([1fb1bac](https://github.com/Mearman/ppef/commit/1fb1bacd6b1ea13c24aaf0acc8a03e6419ee2ed6))
* **release:** release breaking changes as a major version ([11341d8](https://github.com/Mearman/ppef/commit/11341d8f897fc34dc703302ce4fa31888a464b79))

## [1.6.4](https://github.com/Mearman/ppef/compare/v1.6.3...v1.6.4) (2026-10-29)

### Documentation

* add the standard badge row to the README ([490f4d0](https://github.com/Mearman/ppef/commit/490f4d0957d5a0b25dba60b04d21497b4f924e21))

## [1.6.3](https://github.com/Mearman/ppef/compare/v1.6.2...v1.6.3) (2026-09-08)

### Continuous Integration

* **ci:** run the release on node 24 for npm trusted publishing support ([40c9049](https://github.com/Mearman/ppef/commit/40c90492721136a29be32fc0f8a8c0f585627130))

## [1.6.2](https://github.com/Mearman/ppef/compare/v1.6.1...v1.6.2) (2026-09-08)

### Bug Fixes

* **deps:** hold c8 at 11.0.0 for the node 18-21 matrix legs ([f5ce0cf](https://github.com/Mearman/ppef/commit/f5ce0cf5ffd0adda3f33134bc03855f547a37158))
* **release:** force one conventional-changelog-writer version across resolutions ([4ff8988](https://github.com/Mearman/ppef/commit/4ff89880d68283f526d2a915d1e7798dea422066))

### Build System

* **deps:** upgrade pygments to 2.21.0 and pytest to 9.1.1 in the lock ([6303ce7](https://github.com/Mearman/ppef/commit/6303ce75a30c22e886ce562242354ac62d9b9311))

### Continuous Integration

* **ci:** publish to npm through oidc trusted publishing ([40b1c70](https://github.com/Mearman/ppef/commit/40b1c705d1e61c385ff75b04093f50c79ecb6fdb))

### Chores

* **deps:** update every dependency to the newest release at least a week old ([862546f](https://github.com/Mearman/ppef/commit/862546f0d337446de69d68cb30b2d972f8af38f2))

## <small>1.6.1 (2026-09-08)</small>

- build(deps): allow the esbuild postinstall pnpm 10 blocks by default ([4ee20e3](https://github.com/Mearman/ppef/commit/4ee20e3))
- build(deps): pin pnpm to 10.29.3 instead of floating latest ([eb98d37](https://github.com/Mearman/ppef/commit/eb98d37))
- style(python): apply ruff format to the evaluate command and example tests ([32b9dc6](https://github.com/Mearman/ppef/commit/32b9dc6))

## 1.6.0 (2026-02-01)

- chore: update schema version to 1.5.0 ([17820a6](https://github.com/Mearman/ppef/commit/17820a6))
- chore(python): register integration pytest marker ([30374c4](https://github.com/Mearman/ppef/commit/30374c4))
- test: add sorting and search algorithm integration tests ([e485629](https://github.com/Mearman/ppef/commit/e485629))
- test(python): add integration tests for all example experiments ([54532ad](https://github.com/Mearman/ppef/commit/54532ad))
- fix(python): parse raw dicts into pydantic models in evaluate command ([fe86f93](https://github.com/Mearman/ppef/commit/fe86f93))
- feat(examples): add python modules for search-algorithms example ([eedddd8](https://github.com/Mearman/ppef/commit/eedddd8))
- feat(examples): add python modules for sorting-algorithms example ([5fca4a1](https://github.com/Mearman/ppef/commit/5fca4a1))
- feat(examples): add python modules for string-length example ([2728cef](https://github.com/Mearman/ppef/commit/2728cef))

## <small>1.5.1 (2026-02-01)</small>

- ci: migrate from npm to pnpm in workflow ([a3343ae](https://github.com/Mearman/ppef/commit/a3343ae))
- fix(deps): update dependencies to resolve security vulnerabilities ([288d214](https://github.com/Mearman/ppef/commit/288d214))
- fix(python): resolve all pyright strict mode errors ([f660cd1](https://github.com/Mearman/ppef/commit/f660cd1))
- chore: remove stale package-lock.json ([a2f58e8](https://github.com/Mearman/ppef/commit/a2f58e8))

## 1.5.0 (2026-02-01)

- ci: add python lint, typecheck, conformance, and test jobs ([a6a8a4e](https://github.com/Mearman/ppef/commit/a6a8a4e))
- chore: add python artifacts to gitignore ([cababea](https://github.com/Mearman/ppef/commit/cababea))
- feat(python): add aggregation pipeline with conformance tests ([f2fe625](https://github.com/Mearman/ppef/commit/f2fe625))
- feat(python): add executor, checkpoint manager, and binary sut ([37e232b](https://github.com/Mearman/ppef/commit/37e232b))
- feat(python): add four evaluators and evaluator registry ([e67fe54](https://github.com/Mearman/ppef/commit/e67fe54))
- feat(python): add latex renderer and json schema export ([8209b71](https://github.com/Mearman/ppef/commit/8209b71))
- feat(python): add pydantic type models for all ppef interfaces ([3850099](https://github.com/Mearman/ppef/commit/3850099))
- feat(python): add rfc 8785 canonicalization and run id generation ([876f1ae](https://github.com/Mearman/ppef/commit/876f1ae))
- feat(python): add statistical functions with conformance tests ([0443ad8](https://github.com/Mearman/ppef/commit/0443ad8))
- feat(python): add sut/case registries and result collector ([3e9d790](https://github.com/Mearman/ppef/commit/3e9d790))
- feat(python): add typer cli with five commands ([28917d8](https://github.com/Mearman/ppef/commit/28917d8))
- feat(python): scaffold project with uv, ruff, pyright, and pytest ([e144f12](https://github.com/Mearman/ppef/commit/e144f12))

## 1.4.0 (2026-02-01)

- docs: add cross-language specification section to readme ([ce8ac60](https://github.com/Mearman/ppef/commit/ce8ac60))
- feat(executor): adopt rfc 8785 jcs for run-id canonicalization ([bbec81f](https://github.com/Mearman/ppef/commit/bbec81f))
- feat(schemas): add zod schemas for all output types ([7d49f35](https://github.com/Mearman/ppef/commit/7d49f35))
- feat(schemas): generate output type $defs in ppef.schema.json ([456dace](https://github.com/Mearman/ppef/commit/456dace))
- feat(spec): add conformance test vectors for cross-language portability ([15653fa](https://github.com/Mearman/ppef/commit/15653fa))
- feat(spec): add cross-language prose specification ([b3a40fc](https://github.com/Mearman/ppef/commit/b3a40fc))
- feat(types): make provenance.runtime open-ended for cross-language support ([71ff5c4](https://github.com/Mearman/ppef/commit/71ff5c4))

### BREAKING CHANGE

- Provenance.runtime.nodeVersion is no longer a required field.
- runId values change due to new canonicalization algorithm.

## <small>1.3.1 (2026-01-30)</small>

- ci: expand test matrix to node 18 through 25 ([0660697](https://github.com/Mearman/ppef/commit/0660697))

## 1.3.0 (2026-01-30)

- fix(deps): sync package-lock.json with package.json ([2a576cd](https://github.com/Mearman/ppef/commit/2a576cd))
- fix(examples): update schema reference in experiment config template ([96c71b9](https://github.com/Mearman/ppef/commit/96c71b9))
- fix(executor): propagate base directory to worker threads executor ([771d52d](https://github.com/Mearman/ppef/commit/771d52d))
- fix(executor): resolve worker thread module paths and prevent recursive spawning ([cfe1a6a](https://github.com/Mearman/ppef/commit/cfe1a6a))
- fix(schemas): widen validation issue path type for zod 4 compatibility ([ccd05ed](https://github.com/Mearman/ppef/commit/ccd05ed))
- chore: add schemas subpath export and update example ([ed4ebff](https://github.com/Mearman/ppef/commit/ed4ebff))
- chore: ignore experiment results directories ([ec6833f](https://github.com/Mearman/ppef/commit/ec6833f))
- chore: regenerate ppef.schema.json with post-processing pipeline ([19827cb](https://github.com/Mearman/ppef/commit/19827cb))
- chore(claude): add settings.json with permissions ([c3a724e](https://github.com/Mearman/ppef/commit/c3a724e))
- chore(lint): add examples tsconfig and remove blanket eslint ignore ([59999d3](https://github.com/Mearman/ppef/commit/59999d3))
- chore(lint): exclude examples directory from eslint ([2832395](https://github.com/Mearman/ppef/commit/2832395))
- feat(cli): add exploratory evaluator to evaluate command ([6836818](https://github.com/Mearman/ppef/commit/6836818))
- feat(cli): add optional evaluators field to experiment config ([c113d98](https://github.com/Mearman/ppef/commit/c113d98))
- feat(cli): add schema support to run, validate, and plan commands ([dad6aba](https://github.com/Mearman/ppef/commit/dad6aba))
- feat(cli): add schema validation fields to experiment config ([f332c86](https://github.com/Mearman/ppef/commit/f332c86))
- feat(cli): add type coercion utilities for module boundary bridging ([f96cd54](https://github.com/Mearman/ppef/commit/f96cd54))
- feat(cli): add zod schemas for evaluator configurations ([523494e](https://github.com/Mearman/ppef/commit/523494e))
- feat(cli): make run the default command ([bb316f9](https://github.com/Mearman/ppef/commit/bb316f9))
- feat(cli): populate source module paths when loading sut and case definitions ([cfc9ba1](https://github.com/Mearman/ppef/commit/cfc9ba1))
- feat(examples): add runnable string-length example ([3e8fb83](https://github.com/Mearman/ppef/commit/3e8fb83))
- feat(examples): add search-algorithms example ([f14b1a5](https://github.com/Mearman/ppef/commit/f14b1a5))
- feat(examples): add two-sut experiment with claims and exploratory configs ([95cf7ad](https://github.com/Mearman/ppef/commit/95cf7ad))
- feat(executor): integrate json schema validation into run execution ([f0bb950](https://github.com/Mearman/ppef/commit/f0bb950))
- feat(executor): propagate schema config through worker threads ([9c35b6c](https://github.com/Mearman/ppef/commit/9c35b6c))
- feat(schemas): add json schema validator module ([0e1b8b1](https://github.com/Mearman/ppef/commit/0e1b8b1))
- feat(scripts): add 9-pass post-processing pipeline to schema generation ([99d082f](https://github.com/Mearman/ppef/commit/99d082f))
- feat(types): add error field to evaluation result ([635773a](https://github.com/Mearman/ppef/commit/635773a))
- feat(types): add source module tracking to sut and case definitions ([4f3e533](https://github.com/Mearman/ppef/commit/4f3e533))
- refactor: remove type assertions from collector, evaluators, and renderers ([5e8ee4a](https://github.com/Mearman/ppef/commit/5e8ee4a))
- refactor(cli): remove all type assertions from cli source files ([6e45403](https://github.com/Mearman/ppef/commit/6e45403))
- refactor(cli): replace config interfaces with zod schemas ([c329eae](https://github.com/Mearman/ppef/commit/c329eae))
- refactor(cli): replace manual validation with zod safe-parse ([fff9aca](https://github.com/Mearman/ppef/commit/fff9aca))
- refactor(cli): use zod validation in evaluate command ([fb2773d](https://github.com/Mearman/ppef/commit/fb2773d))
- refactor(examples): update metrics-only eval-config for string-length data ([4bbcb6e](https://github.com/Mearman/ppef/commit/4bbcb6e))
- refactor(executor): remove all type assertions from executor source files ([5a861b2](https://github.com/Mearman/ppef/commit/5a861b2))
- refactor(lint): ban type assertions and relax eslint-comments for executor files ([896150b](https://github.com/Mearman/ppef/commit/896150b))
- style(examples): fix lint errors in search-algorithms ([2ef1d9d](https://github.com/Mearman/ppef/commit/2ef1d9d))
- style(examples): fix lint errors in sorting-algorithms ([8cbe934](https://github.com/Mearman/ppef/commit/8cbe934))
- docs: add quick start example and update cli usage ([dbe6bb9](https://github.com/Mearman/ppef/commit/dbe6bb9))
- docs: add workflows section with cli usage examples ([64e4e53](https://github.com/Mearman/ppef/commit/64e4e53))
- docs(cli): add metadata to zod schemas for json schema output ([46bdb53](https://github.com/Mearman/ppef/commit/46bdb53))
- docs(examples): add reference-only disclaimer to robustness readme ([8a8a425](https://github.com/Mearman/ppef/commit/8a8a425))
- docs(examples): add sorting and search algorithms to examples index ([8540c67](https://github.com/Mearman/ppef/commit/8540c67))
- docs(examples): add top-level examples index ([7eb11d7](https://github.com/Mearman/ppef/commit/7eb11d7))
- docs(examples): fix broken references in custom evaluator guide ([314340a](https://github.com/Mearman/ppef/commit/314340a))
- docs(examples): update metrics-only readme for string-length data ([baac569](https://github.com/Mearman/ppef/commit/baac569))
- test(cli): add evaluator schema validation tests ([874eafb](https://github.com/Mearman/ppef/commit/874eafb))
- test(cli): add exploratory evaluator command tests ([27c64b2](https://github.com/Mearman/ppef/commit/27c64b2))
- test(cli): update validation tests for zod error format ([21eab44](https://github.com/Mearman/ppef/commit/21eab44))
- test(examples): add full pipeline integration tests ([19f7249](https://github.com/Mearman/ppef/commit/19f7249))
- test(examples): add integration tests for cli examples ([20209c9](https://github.com/Mearman/ppef/commit/20209c9))
- build: add zod 4 as runtime dependency ([3afb158](https://github.com/Mearman/ppef/commit/3afb158))
- build: convert scripts to typescript and add json schema generation ([0819eb3](https://github.com/Mearman/ppef/commit/0819eb3))
- build: include evaluator schemas in ppef.schema.json ([08e4e51](https://github.com/Mearman/ppef/commit/08e4e51))

## <small>1.2.1 (2026-01-30)</small>

- fix(release): publish to latest dist-tag instead of main ([c255101](https://github.com/Mearman/ppef/commit/c255101))

## 1.2.0 (2026-01-29)

- ci: add 15-minute timeout to test job ([2da376c](https://github.com/Mearman/ppef/commit/2da376c))
- fix(checkpoint): use repo root path for auto mode git detection ([d405d05](https://github.com/Mearman/ppef/commit/d405d05))
- fix(cli): add writefile implementation to filesystem mock ([e9991a3](https://github.com/Mearman/ppef/commit/e9991a3))
- fix(executor): clear timeout in wait-for-workers to prevent event loop hang ([0ac5a08](https://github.com/Mearman/ppef/commit/0ac5a08))
- fix(executor): handle null expander in inputs for expansion suts ([fa41313](https://github.com/Mearman/ppef/commit/fa41313))
- fix(executor): move progress callback after completed counter increment ([ee46551](https://github.com/Mearman/ppef/commit/ee46551))
- fix(executor): resolve worker entry path for source and compiled contexts ([4fab4ab](https://github.com/Mearman/ppef/commit/4fab4ab))
- fix(executor): run unit tests in-process to avoid worker thread failures ([c30c4f2](https://github.com/Mearman/ppef/commit/c30c4f2))
- fix(executor): update worker-entry module paths for ppef structure ([cd0b206](https://github.com/Mearman/ppef/commit/cd0b206))
- fix(executor): use in-process execution for all unit tests ([66c1bd9](https://github.com/Mearman/ppef/commit/66c1bd9))
- fix(metrics): pass unfiltered aggregates to baseline evaluation ([b38e356](https://github.com/Mearman/ppef/commit/b38e356))
- fix(robustness): validate empty arrays as errors instead of warnings ([f74bf2c](https://github.com/Mearman/ppef/commit/f74bf2c))
- fix(worker): correct projectroot path resolution ([0436f33](https://github.com/Mearman/ppef/commit/0436f33))
- style(executor): apply lint formatting to worker-executor ([8f3713e](https://github.com/Mearman/ppef/commit/8f3713e))
- chore(executor): add debug logging for execution tracing ([b957fcb](https://github.com/Mearman/ppef/commit/b957fcb))
- chore(executor): remove debug logging and fix unused parameter ([e9c6aff](https://github.com/Mearman/ppef/commit/e9c6aff))
- docs: rewrite readme with accurate architecture, add symlinks ([83f3bd7](https://github.com/Mearman/ppef/commit/83f3bd7))
- docs(examples): add custom evaluator example ([5e8728c](https://github.com/Mearman/ppef/commit/5e8728c))
- docs(examples): add metrics-only evaluation example ([ca3e5dd](https://github.com/Mearman/ppef/commit/ca3e5dd))
- docs(examples): add robustness-only evaluation example ([f4ac523](https://github.com/Mearman/ppef/commit/f4ac523))
- feat(cli): add binary sut configuration fields to sutconfig ([2d3eaed](https://github.com/Mearman/ppef/commit/2d3eaed))
- feat(cli): add evaluate command for all evaluation types ([abb877c](https://github.com/Mearman/ppef/commit/abb877c))
- feat(cli): add ibinaryconfig interface to command dependencies ([1b52024](https://github.com/Mearman/ppef/commit/1b52024))
- feat(cli): add unsafe-in-process flag and checkpoint merging ([3e5e537](https://github.com/Mearman/ppef/commit/3e5e537))
- feat(cli): pass binary configuration to module loader ([3c230d8](https://github.com/Mearman/ppef/commit/3c230d8))
- feat(cli): register evaluate command ([6af98a8](https://github.com/Mearman/ppef/commit/6af98a8))
- feat(evaluators): add barrel exports for evaluators module ([391bea9](https://github.com/Mearman/ppef/commit/391bea9))
- feat(evaluators): add core evaluator type abstraction ([082f0cc](https://github.com/Mearman/ppef/commit/082f0cc))
- feat(evaluators): add evaluator registry for plugin architecture ([96e3dec](https://github.com/Mearman/ppef/commit/96e3dec))
- feat(evaluators): add exploratory evaluator for hypothesis-free analysis ([fc7e11a](https://github.com/Mearman/ppef/commit/fc7e11a))
- feat(evaluators): implement claims evaluator class ([b0170bb](https://github.com/Mearman/ppef/commit/b0170bb))
- feat(evaluators): implement metrics evaluator class ([cff5e52](https://github.com/Mearman/ppef/commit/cff5e52))
- feat(evaluators): implement robustness evaluator class ([d79efdb](https://github.com/Mearman/ppef/commit/d79efdb))
- feat(executor): add binary sut serialization for worker threads ([450e97a](https://github.com/Mearman/ppef/commit/450e97a))
- feat(executor): add binary sut wrapper class for arbitrary executables ([98bc327](https://github.com/Mearman/ppef/commit/98bc327))
- feat(executor): add resource calculator for 75% resource allocation ([3e9252e](https://github.com/Mearman/ppef/commit/3e9252e))
- feat(executor): add serialized mode to worker-executor ([3dd29bd](https://github.com/Mearman/ppef/commit/3dd29bd))
- feat(executor): add worker threads executor for parallel execution ([6d4ff60](https://github.com/Mearman/ppef/commit/6d4ff60))
- feat(executor): export binarysut components from executor index ([ce954d1](https://github.com/Mearman/ppef/commit/ce954d1))
- feat(executor): integrate worker threads as default execution mode ([1d0c5c1](https://github.com/Mearman/ppef/commit/1d0c5c1))
- feat(executor): pass sut and case definitions to worker threads ([29388ee](https://github.com/Mearman/ppef/commit/29388ee))
- feat(loader): add binary sut support to module loader ([85c285f](https://github.com/Mearman/ppef/commit/85c285f))
- feat(renderers): implement generic render evaluation method ([44ab821](https://github.com/Mearman/ppef/commit/44ab821))
- feat(types): add exploratory evaluator type definitions ([6ad4ccc](https://github.com/Mearman/ppef/commit/6ad4ccc))
- feat(worker): add registry manifest support for worker threads ([b2e928e](https://github.com/Mearman/ppef/commit/b2e928e))
- feat(worker): add useRegistryManifest option to WorkerThreadsExecutor ([7942e0e](https://github.com/Mearman/ppef/commit/7942e0e))
- test: remove obsolete test files for deleted functions ([55734ed](https://github.com/Mearman/ppef/commit/55734ed))
- test: update tests for new evaluator class api ([bf2f15a](https://github.com/Mearman/ppef/commit/bf2f15a))
- test(cli): add binary sut integration tests ([24e282e](https://github.com/Mearman/ppef/commit/24e282e))
- test(cli): add comprehensive tests for config loader ([124cfbd](https://github.com/Mearman/ppef/commit/124cfbd))
- test(cli): resolve typescript compilation errors in test files ([3f21666](https://github.com/Mearman/ppef/commit/3f21666))
- test(config): use before and after hooks for temp directory setup ([6957e8f](https://github.com/Mearman/ppef/commit/6957e8f))
- test(evaluation): add metrics evaluation summary output ([c82e185](https://github.com/Mearman/ppef/commit/c82e185))
- test(evaluation): add PPEF example evaluation results ([5ec1212](https://github.com/Mearman/ppef/commit/5ec1212))
- test(evaluators): add unit tests for registry, metrics, and robustness ([7f8182c](https://github.com/Mearman/ppef/commit/7f8182c))
- test(executor): add binarysut unit tests ([101814a](https://github.com/Mearman/ppef/commit/101814a))
- test(executor): add checkpoint storage error handling and mode detection tests ([07c0f27](https://github.com/Mearman/ppef/commit/07c0f27))
- test(executor): add tests for onprogress and onresult callbacks ([b18f2d3](https://github.com/Mearman/ppef/commit/b18f2d3))
- test(registry): add missing import and fix unregister test ([490c90a](https://github.com/Mearman/ppef/commit/490c90a))
- test(robustness): add perturbation config to mock results ([8b31c3a](https://github.com/Mearman/ppef/commit/8b31c3a))
- refactor(cli,evaluators): add writeFile to IFileSystem interface ([6950647](https://github.com/Mearman/ppef/commit/6950647))
- test(cli,evaluators): add integration tests and improve test coverage ([0674c4b](https://github.com/Mearman/ppef/commit/0674c4b))
- refactor: delete old evaluator and analyzer files ([a6a824d](https://github.com/Mearman/ppef/commit/a6a824d))
- refactor: update index exports to remove legacy functions ([300da5b](https://github.com/Mearman/ppef/commit/300da5b))
- refactor(cli): use getas for type-safe evaluator retrieval ([68283c1](https://github.com/Mearman/ppef/commit/68283c1))
- refactor(evaluators): implement ievaluator on all evaluator classes ([4269e06](https://github.com/Mearman/ppef/commit/4269e06))
- refactor(evaluators): update registry to use ievaluator ([797bd26](https://github.com/Mearman/ppef/commit/797bd26))
- refactor(renderers): update interface for generic evaluation ([b775737](https://github.com/Mearman/ppef/commit/b775737))
- refactor(types): add ievaluator interface for registry storage ([dfa1285](https://github.com/Mearman/ppef/commit/dfa1285))

### Breaking change

- Worker threads are now the default. Use forceInProcess=true
  to opt out of worker thread isolation (not recommended for production use).

### BREAKING CHANGE

- Renderer.renderClaimSummary() removed.
  Use Renderer.renderEvaluation() with EvaluationOutput.

Resolves phase 3.1 of extensible evaluation system.

## 1.1.0 (2026-01-24)

- chore: add test-parallel-executor to gitignore ([7141b97](https://github.com/Mearman/ppef/commit/7141b97))
- chore: synchronize package-lock.json with package.json ([725d2f2](https://github.com/Mearman/ppef/commit/725d2f2))
- test: add cli core module tests ([f082590](https://github.com/Mearman/ppef/commit/f082590))
- test: add tests for createcheckpointstorage and getgitnamespace ([b125745](https://github.com/Mearman/ppef/commit/b125745))
- test: add tests for schema metrics validation and aggregators coverage ([436f0d1](https://github.com/Mearman/ppef/commit/436f0d1))
- test: add validate command unit tests with di ([e0f108d](https://github.com/Mearman/ppef/commit/e0f108d))
- test: fix integration test eslint issues ([9add5d2](https://github.com/Mearman/ppef/commit/9add5d2))
- test: fix optional chaining in perturbations tests ([f939f03](https://github.com/Mearman/ppef/commit/f939f03))
- test: fix typescript error in pipeline test ([eea73d0](https://github.com/Mearman/ppef/commit/eea73d0))
- test: improve test coverage for cli and parallel-executor ([a283940](https://github.com/Mearman/ppef/commit/a283940))
- test: increase test coverage to 67.64% ([314343c](https://github.com/Mearman/ppef/commit/314343c))
- test: use createcliprogram in cli index tests ([05b083f](https://github.com/Mearman/ppef/commit/05b083f))
- test(aggregation): add aggregators unit tests ([82c229e](https://github.com/Mearman/ppef/commit/82c229e))
- test(aggregation): add pipeline tests ([de839fc](https://github.com/Mearman/ppef/commit/de839fc))
- test(claims): add evaluator unit tests ([a24d2aa](https://github.com/Mearman/ppef/commit/a24d2aa))
- test(cli): add aggregate command tests for comparisons and error handling ([848f920](https://github.com/Mearman/ppef/commit/848f920))
- test(cli): add module-loader tests for getinputs validation ([5338bb2](https://github.com/Mearman/ppef/commit/5338bb2))
- test(cli): add output-writer test for directory creation error handling ([0aa6005](https://github.com/Mearman/ppef/commit/0aa6005))
- test(cli): fix output-writer test assertion ([c745746](https://github.com/Mearman/ppef/commit/c745746))
- test(cli): fix validate command test assertions ([6b9f0df](https://github.com/Mearman/ppef/commit/6b9f0df))
- test(collector): add result collector unit tests ([6dd5bee](https://github.com/Mearman/ppef/commit/6dd5bee))
- test(collector): add schema validator unit tests ([c9b9ca9](https://github.com/Mearman/ppef/commit/c9b9ca9))
- test(executor): add memory-monitor tests ([fc82fc1](https://github.com/Mearman/ppef/commit/fc82fc1))
- test(executor): add path handling tests to parallel-executor ([bdd0f60](https://github.com/Mearman/ppef/commit/bdd0f60))
- test(executor): add run-id generation tests ([d0f2288](https://github.com/Mearman/ppef/commit/d0f2288))
- test(executor): add tests for createexecutor and timeout behavior ([d2caa61](https://github.com/Mearman/ppef/commit/d2caa61))
- test(executor): add worker entry integration test template ([7d416d7](https://github.com/Mearman/ppef/commit/7d416d7))
- test(executor): auto-skip worker entry integration test based on build ([15923f5](https://github.com/Mearman/ppef/commit/15923f5))
- test(executor): fix failing tests in memory-monitor, run-id, checkpoint-manager ([4d3f298](https://github.com/Mearman/ppef/commit/4d3f298))
- test(executor): replace diagnostic tests with integration tests ([149cf89](https://github.com/Mearman/ppef/commit/149cf89))
- test(executor): update worker entry integration test ([a00321c](https://github.com/Mearman/ppef/commit/a00321c))
- test(parallel-executor): add di unit tests with mocks ([4949c34](https://github.com/Mearman/ppef/commit/4949c34))
- test(parallel-executor): fix custom worker count test ([76a7a3c](https://github.com/Mearman/ppef/commit/76a7a3c))
- test(robustness): fix type errors in analyzer and perturbations tests ([15ef4c7](https://github.com/Mearman/ppef/commit/15ef4c7))
- test(statistical): add mann-whitney-u unit tests ([86b17e3](https://github.com/Mearman/ppef/commit/86b17e3))
- feat: add aggregate command ([8342548](https://github.com/Mearman/ppef/commit/8342548))
- feat: add cli dependency and bin entry ([62e02be](https://github.com/Mearman/ppef/commit/62e02be))
- feat: add cli executable shim ([48a3d96](https://github.com/Mearman/ppef/commit/48a3d96))
- feat: add cli logging utilities ([80adcb5](https://github.com/Mearman/ppef/commit/80adcb5))
- feat: add cli type definitions ([d09c13b](https://github.com/Mearman/ppef/commit/d09c13b))
- feat: add config loader with validation ([5f09beb](https://github.com/Mearman/ppef/commit/5f09beb))
- feat: add dynamic module loader ([b7f6e8d](https://github.com/Mearman/ppef/commit/b7f6e8d))
- feat: add json schema for experiment config ([b278108](https://github.com/Mearman/ppef/commit/b278108))
- feat: add main cli entry point ([5ce204f](https://github.com/Mearman/ppef/commit/5ce204f))
- feat: add output writer ([f8d0070](https://github.com/Mearman/ppef/commit/f8d0070))
- feat: add plan command ([a8fa007](https://github.com/Mearman/ppef/commit/a8fa007))
- feat: add run command ([4239e2d](https://github.com/Mearman/ppef/commit/4239e2d))
- feat: add validate command ([1bf68e9](https://github.com/Mearman/ppef/commit/1bf68e9))
- feat(aggregators): export gettvalue function for testing ([ec09274](https://github.com/Mearman/ppef/commit/ec09274))
- feat(cli): add dependency injection interfaces ([747f6e7](https://github.com/Mearman/ppef/commit/747f6e7))
- fix: correct generateconfighash to handle nested objects ([7876fd3](https://github.com/Mearman/ppef/commit/7876fd3))
- fix: correct timestamp regex in output-writer test ([ce6fea6](https://github.com/Mearman/ppef/commit/ce6fea6))
- fix: resolve cli type errors and eslint issues ([9e2a6a8](https://github.com/Mearman/ppef/commit/9e2a6a8))
- fix: resolve executor worker-entry unit test type errors ([afbed71](https://github.com/Mearman/ppef/commit/afbed71))
- refactor: add command dependency interfaces and refactor validate ([0c9c1c9](https://github.com/Mearman/ppef/commit/0c9c1c9))
- refactor: extract createcliprogram for testability ([1ba6679](https://github.com/Mearman/ppef/commit/1ba6679))
- refactor: extract worker-executor with di for testability ([2a745c7](https://github.com/Mearman/ppef/commit/2a745c7))
- refactor(cli): implement di pattern for aggregate command ([b4c0dda](https://github.com/Mearman/ppef/commit/b4c0dda))
- refactor(cli): implement di pattern for plan command ([4c7e0cc](https://github.com/Mearman/ppef/commit/4c7e0cc))
- refactor(cli): implement di pattern for run command ([f92b375](https://github.com/Mearman/ppef/commit/f92b375))
- refactor(parallel-executor): add di interfaces for testability ([4b19f62](https://github.com/Mearman/ppef/commit/4b19f62))
- build: update eslint config for cli validation files ([2d59502](https://github.com/Mearman/ppef/commit/2d59502))
- docs: add cli example configurations ([4baddc6](https://github.com/Mearman/ppef/commit/4baddc6))

## <small>1.0.1 (2026-01-23)</small>

- fix: normalize repository url for npm publishing ([2263b8d](https://github.com/Mearman/ppef/commit/2263b8d))

## 1.0.0 (2026-01-23)

- ci: add github actions workflow with semantic-release ([9d667e6](https://github.com/Mearman/ppef/commit/9d667e6))
- ci: fix artifact naming conflict in matrix jobs ([aa23d9a](https://github.com/Mearman/ppef/commit/aa23d9a))
- fix: resolve all eslint issues ([4bead5a](https://github.com/Mearman/ppef/commit/4bead5a))
- docs: add readme with project overview ([bb2ba33](https://github.com/Mearman/ppef/commit/bb2ba33))
- chore: configure conventional commits validation ([823ebad](https://github.com/Mearman/ppef/commit/823ebad))
- chore: configure eslint with typescript flat config ([edabbcb](https://github.com/Mearman/ppef/commit/edabbcb))
- chore: configure gitignore for npm-based project ([fbd62be](https://github.com/Mearman/ppef/commit/fbd62be))
- chore: initialize project with typescript and npm ([792cf35](https://github.com/Mearman/ppef/commit/792cf35))
- chore: set up build scripts for dual esm/cjs output ([5d8e552](https://github.com/Mearman/ppef/commit/5d8e552))
- chore: set up husky git hooks ([7950c4c](https://github.com/Mearman/ppef/commit/7950c4c))
- feat: add aggregation pipeline for experiment results ([449a51b](https://github.com/Mearman/ppef/commit/449a51b))
- feat: add claim-driven evaluation system ([76e14e8](https://github.com/Mearman/ppef/commit/76e14e8))
- feat: add core type definitions ([fe9f94b](https://github.com/Mearman/ppef/commit/fe9f94b))
- feat: add executor with parallel execution and checkpointing ([feae71f](https://github.com/Mearman/ppef/commit/feae71f))
- feat: add latex renderer for result visualization ([0dc3ddf](https://github.com/Mearman/ppef/commit/0dc3ddf))
- feat: add main entry point exporting all modules ([3527451](https://github.com/Mearman/ppef/commit/3527451))
- feat: add registry for suts and test cases ([0a10c6f](https://github.com/Mearman/ppef/commit/0a10c6f))
- feat: add result collector with json schema ([f67abf7](https://github.com/Mearman/ppef/commit/f67abf7))
- feat: add robustness analysis with perturbations ([8dd7272](https://github.com/Mearman/ppef/commit/8dd7272))
- feat: add statistical tests (mann-whitney u) ([6f59efb](https://github.com/Mearman/ppef/commit/6f59efb))
- test: add integration tests for framework pipeline ([8e4c2bc](https://github.com/Mearman/ppef/commit/8e4c2bc))
