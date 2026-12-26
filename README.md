# PPEF - Portable Programmatic Evaluation Framework

[![GitHub](https://img.shields.io/badge/GitHub-181717?logo=github&logoColor=white)](https://github.com/Mearman/PPEF) [![npm](https://img.shields.io/badge/npm-CB3837?logo=npm&logoColor=white)](https://www.npmjs.com/package/ppef) [![CI](https://img.shields.io/github/actions/workflow/status/Mearman/PPEF/ci.yml?branch=main)](https://github.com/Mearman/PPEF/actions)

A claim-driven, deterministic evaluation framework for experiments, for researchers and engineers who need to show that one algorithm does better than another. You register subjects (the algorithms under test), cases (the inputs) and claims about the results; PPEF runs every subject on every case, aggregates the metrics and decides each claim with a stated statistical procedure.

PPEF is written in Rust and is used three ways:

| Package | Install | Guide |
| --- | --- | --- |
| Rust crate and native `ppef` command | `cargo add ppef` | [Rust](docs/rust.md), [command line](docs/cli.md) |
| Python package `ppef-eval` (import `ppef`) | `pip install ppef-eval` | [Python](docs/python.md) |
| npm package `ppef`, for Node and browsers | `npm install ppef` | [JavaScript and TypeScript](docs/javascript.md) |

The native command also installs from this repository, which is a Homebrew tap (macOS and Linux) and a Scoop bucket (Windows):

```sh
brew tap mearman/ppef https://github.com/Mearman/PPEF
brew install mearman/ppef/ppef
```

```powershell
scoop bucket add ppef https://github.com/Mearman/PPEF
scoop install ppef/ppef
```

The binaries are also attached to each [GitHub release](https://github.com/Mearman/PPEF/releases).

The Rust implementation starts at 3.0.0; earlier `ppef` releases on npm are the TypeScript package. If a registry does not offer 3.0.0 yet, build from a clone of this repository: see [Development](#development).

## Prerequisites

- To build from source: [Rust through rustup](https://rustup.rs), which reads the pinned toolchain from `rust-toolchain.toml`.
- Python package: CPython 3.10 or later.
- npm package: Node `^20.19.0 || >=22.12.0`, or a current browser.

## Quick start

This runs one experiment with the native command, using no host language: the subject is the program `cat`, which echoes its input (Linux and macOS).

From a clone, install the command:

```sh
cargo install --path crates/ppef
```

In an empty directory, save these three files. A `binary` subject runs `binaryCommand`; `module` and `exportName` must be present but are not read.

`experiment.json`:

```json
{
  "experiment": { "name": "echo" },
  "executor": { "repetitions": 3 },
  "suts": [
    {
      "id": "echo",
      "type": "binary",
      "binaryCommand": "cat",
      "module": "unused",
      "exportName": "unused",
      "registration": { "name": "Echo", "version": "1.0.0", "role": "primary" }
    }
  ],
  "cases": [{ "id": "hello", "module": "./case.json", "exportName": "hello" }],
  "metricsExtractor": { "module": "./metrics.json", "exportName": "length" },
  "output": { "path": "./results" }
}
```

`case.json`:

```json
{
  "hello": {
    "case": { "caseId": "hello", "caseClass": "basic", "inputs": {} },
    "input": { "length": 5 }
  }
}
```

`metrics.json`:

```json
{ "length": { "length": "/input/length" } }
```

Then run it:

```sh
ppef validate experiment.json
ppef run experiment.json
```

`results/` now holds a results file with three runs and an aggregates file. [Command line and evaluators](docs/cli.md) continues from here: claims, metric criteria, robustness and LaTeX tables. To test your own code rather than a program, use the [Python](docs/python.md) or [JavaScript](docs/javascript.md) package.

## Documentation

- [Command line and evaluators](docs/cli.md)
- [Rust](docs/rust.md), [Python](docs/python.md) and [JavaScript and TypeScript](docs/javascript.md)
- [Cross-language specification](spec/README.md): run IDs, module contracts, statistical procedures, conformance vectors
- [Parity with 2.x](docs/parity.md): what each TypeScript export became and what behaves differently
- [`ppef.schema.json`](ppef.schema.json): schemas of the configuration and every output, written by `ppef schema -o ppef.schema.json`

## Development

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
cargo xtask crate smoke    # packs the crate, installs it and runs docs/rust.md
cargo xtask python build   # wheel; `smoke` installs it and runs docs/python.md
cargo xtask npm build      # npm tarball; `smoke` installs it and runs docs/javascript.md
```

Layout: `crates/ppef` is the library, the native command and, behind the `python` and `wasm` features, the bindings; the npm manifest is in `npm/`; `xtask` builds and tests the packages; `Formula` and `bucket` are the Homebrew tap and Scoop bucket, rewritten by the release through `cargo xtask tap`; `fixtures/recorded` holds output recorded from `ppef@2.0.3`.

Conventions:

- All committed source is Rust. Besides manifests (among them `Formula/ppef.rb`, which Homebrew reads only as Ruby), CI configuration and documentation, nothing else is committed, and no JavaScript or TypeScript is written inside Rust strings: the glue, type declarations and stubs are generated at build time.
- Results must stay compatible with 2.x, as checked against the recorded fixtures.
- Run IDs are SHA-256 over RFC 8785 canonical inputs; change nothing that alters them.
- Conventional commits.

## Getting help

Open an [issue](https://github.com/Mearman/PPEF/issues) with the command you ran, its output and the version (`ppef --version`).

## Licence

MIT, see [LICENSE](LICENSE).
