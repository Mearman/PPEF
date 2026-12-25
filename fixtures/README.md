# Parity fixtures

`recorded/*.json` hold inputs and the outputs the published `ppef@2.0.3` npm package gave for them. The Rust tests replay the inputs and compare.

They were recorded from a build of the `v2.0.3` tag whose `dist/` is byte-identical to the published tarball's. Each file is `{ "source": "ppef@2.0.3", "cases": [{ "fn": "...", "name": "...", "args": ..., "expected": ... }] }`.

Where JSON cannot express a value, a fixture writes `{"$num": "NaN"}` (or `Infinity`, `-Infinity`), and an expected failure is `{"$error": "message"}`.

`cli-commands.json` records command lines of the 2.0.3 `ppef` (arguments, input files, exit status, streams and written files); `cli-inputs.json` holds the inputs several of them share, referenced as `{"$shared": "name"}`, and `cli-schema-2.0.3.json` the schema that release published.
