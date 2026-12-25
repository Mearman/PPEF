//! Argument parsing with the commands, options, help texts and error messages of the 2.x command line, which used `commander`.

/// Which command to carry out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Command {
    /// `ppef run`, or `ppef <config-file>` when `bare`.
    Run(RunOptions),
    Validate {
        config: String,
    },
    Plan {
        config: String,
    },
    Aggregate {
        results: String,
        output: Option<String>,
        format: Option<String>,
    },
    Evaluate(EvaluateOptions),
    Schema {
        output: Option<String>,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct RunOptions {
    pub config: String,
    pub output: Option<String>,
    pub format: Option<String>,
    pub no_aggregate: bool,
    pub jobs: Option<i64>,
    pub verbose: bool,
    pub quiet: bool,
    pub dry_run: bool,
    pub unsafe_in_process: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct EvaluateOptions {
    pub input: String,
    pub evaluation_type: String,
    pub config: Option<String>,
    pub output: Option<String>,
    pub format: Option<String>,
    pub verbose: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Parsed {
    /// Help or the version, for standard output.
    Print(String),
    /// A usage error, for standard error.
    Fail(String),
    Command(Command),
}

struct Opt {
    short: Option<char>,
    long: &'static str,
    /// The placeholder of the option's value; `None` for a flag.
    value: Option<&'static str>,
    required: bool,
}

const fn flag(short: Option<char>, long: &'static str) -> Opt {
    Opt {
        short,
        long,
        value: None,
        required: false,
    }
}

const fn takes(short: char, long: &'static str, value: &'static str) -> Opt {
    Opt {
        short: Some(short),
        long,
        value: Some(value),
        required: false,
    }
}

struct Spec {
    name: &'static str,
    /// The name of the one positional argument, if there is one.
    argument: Option<&'static str>,
    options: &'static [Opt],
    help: &'static str,
}

const ROOT_HELP: &str = "Usage: ppef [options] [command] [config-file]

Portable Programmatic Evaluation Framework - CLI for experiment execution

Arguments:
  config-file                         Path to experiment configuration JSON file
                                      (shorthand for 'ppef run')

Options:
  -V, --version                       output the version number
  -h, --help                          display help for command

Commands:
  run [options] <config-file>         Run experiments from a configuration file
  validate <config-file>              Validate an experiment configuration file
  plan <config-file>                  Show execution plan without running
                                      experiments
  aggregate [options] <results-file>  Aggregate existing results from a JSON
                                      file
  evaluate [options] <input-file>     Evaluate results using the extensible
                                      evaluator system
  schema [options]                    Print the JSON Schema of the input and
                                      output files";

const ROOT: Spec = Spec {
    name: "",
    argument: Some("config-file"),
    options: &[flag(Some('V'), "version")],
    help: ROOT_HELP,
};

const COMMANDS: &[Spec] = &[
    Spec {
        name: "run",
        argument: Some("config-file"),
        options: &[
            takes('o', "output", "<path>"),
            takes('f', "format", "<format>"),
            flag(None, "no-aggregate"),
            takes('j', "jobs", "<number>"),
            flag(Some('v'), "verbose"),
            flag(Some('q'), "quiet"),
            flag(None, "dry-run"),
            flag(None, "unsafe-in-process"),
        ],
        help: "Usage: ppef run [options] <config-file>

Run experiments from a configuration file

Arguments:
  config-file            Path to experiment configuration JSON file

Options:
  -o, --output <path>    Output directory
  -f, --format <format>  Output format (json or json-pretty) (default:
                         \"json-pretty\")
  --no-aggregate         Skip aggregation
  -j, --jobs <number>    Override concurrency
  -v, --verbose          Verbose logging
  -q, --quiet            Suppress output
  --dry-run              Plan without running
  --unsafe-in-process    Run in-process without worker thread isolation (SUT
                         crashes can crash CLI)
  -h, --help             display help for command",
    },
    Spec {
        name: "validate",
        argument: Some("config-file"),
        options: &[],
        help: "Usage: ppef validate [options] <config-file>

Validate an experiment configuration file

Arguments:
  config-file  Path to experiment configuration JSON file

Options:
  -h, --help   display help for command",
    },
    Spec {
        name: "plan",
        argument: Some("config-file"),
        options: &[],
        help: "Usage: ppef plan [options] <config-file>

Show execution plan without running experiments

Arguments:
  config-file  Path to experiment configuration JSON file

Options:
  -h, --help   display help for command",
    },
    Spec {
        name: "aggregate",
        argument: Some("results-file"),
        options: &[
            takes('o', "output", "<path>"),
            takes('f', "format", "<format>"),
            flag(None, "group-by-case-class"),
            flag(None, "compute-comparisons"),
        ],
        help: "Usage: ppef aggregate [options] <results-file>

Aggregate existing results from a JSON file

Arguments:
  results-file           Path to results JSON file

Options:
  -o, --output <path>    Output file path
  -f, --format <format>  Output format (json or json-pretty) (default:
                         \"json-pretty\")
  --group-by-case-class  Group results by case class (default: true)
  --compute-comparisons  Compute comparisons with baselines (default: true)
  -h, --help             display help for command",
    },
    Spec {
        name: "evaluate",
        argument: Some("input-file"),
        options: &[
            Opt {
                short: Some('t'),
                long: "type",
                value: Some("<type>"),
                required: true,
            },
            takes('c', "config", "<path>"),
            takes('o', "output", "<path>"),
            takes('f', "format", "<format>"),
            flag(Some('v'), "verbose"),
        ],
        help: "Usage: ppef evaluate [options] <input-file>

Evaluate results using the extensible evaluator system

Arguments:
  input-file             Path to a results or aggregates JSON file

Options:
  -t, --type <type>      Evaluation type (claims|robustness|metrics|custom)
  -c, --config <path>    Evaluator configuration JSON file
  -o, --output <path>    Output file path
  -f, --format <format>  Output format (json|json-pretty|latex|markdown)
                         (default: \"json-pretty\")
  -v, --verbose          Verbose output with summary statistics
  -h, --help             display help for command",
    },
    Spec {
        name: "schema",
        argument: None,
        options: &[takes('o', "output", "<path>")],
        help: "Usage: ppef schema [options]

Print the JSON Schema of the input and output files

Options:
  -o, --output <path>  Write the schema to a file
  -h, --help           display help for command",
    },
];

#[derive(Default)]
struct Found {
    values: Vec<(&'static str, Option<String>)>,
    operands: Vec<String>,
    unknown: Option<String>,
    help: bool,
}

impl Found {
    fn has(&self, long: &str) -> bool {
        self.values.iter().any(|(name, _)| *name == long)
    }

    /// The last value given for an option.
    fn value(&self, long: &str) -> Option<String> {
        self.values
            .iter()
            .rev()
            .find(|(name, _)| *name == long)
            .and_then(|(_, value)| value.clone())
    }
}

fn missing_value(option: &Opt) -> String {
    let short = option
        .short
        .map(|short| format!("-{short}, "))
        .unwrap_or_default();
    format!(
        "error: option '{short}--{} {}' argument missing",
        option.long,
        option.value.unwrap_or_default()
    )
}

/// The number of single-character edits, counting a transposition as one.
fn edit_distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut table = vec![vec![0; b.len() + 1]; a.len() + 1];
    for (i, row) in table.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in table[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (table[i - 1][j] + 1)
                .min(table[i][j - 1] + 1)
                .min(table[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(table[i - 2][j - 2] + 1);
            }
            table[i][j] = best;
        }
    }
    table[a.len()][b.len()]
}

/// The suggestion `commander` appends to an unknown long option: the closest options within three edits that share over 40% of their characters.
fn suggestion(unknown: &str, spec: &Spec) -> String {
    let Some(word) = unknown.strip_prefix("--") else {
        return String::new();
    };
    let mut best = 3;
    let mut similar: Vec<&str> = Vec::new();
    let longs = spec
        .options
        .iter()
        .map(|option| option.long)
        .chain(["help"]);
    for candidate in longs.filter(|candidate| candidate.len() > 1) {
        let distance = edit_distance(word, candidate);
        let length = word.chars().count().max(candidate.len()) as f64;
        if (length - distance as f64) / length <= 0.4 {
            continue;
        }
        if distance < best {
            best = distance;
            similar = vec![candidate];
        } else if distance == best {
            similar.push(candidate);
        }
    }
    similar.sort_unstable();
    match similar.as_slice() {
        [] => String::new(),
        [only] => format!("\n(Did you mean --{only}?)"),
        several => format!("\n(Did you mean one of --{}?)", several.join(", --")),
    }
}

fn scan(spec: &Spec, args: &[String]) -> Result<Found, String> {
    let mut found = Found::default();
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        if arg == "--" {
            found.operands.extend(rest.by_ref().cloned());
        } else if arg == "-h" || arg == "--help" {
            found.help = true;
        } else if let Some(long) = arg.strip_prefix("--") {
            let (name, attached) = match long.split_once('=') {
                Some((name, value)) => (name, Some(value.to_owned())),
                None => (long, None),
            };
            match spec.options.iter().find(|option| option.long == name) {
                Some(option) if option.value.is_some() => {
                    let value = attached
                        .or_else(|| rest.next().cloned())
                        .ok_or_else(|| missing_value(option))?;
                    found.values.push((option.long, Some(value)));
                }
                Some(option) if attached.is_none() => found.values.push((option.long, None)),
                _ => {
                    found.unknown.get_or_insert_with(|| arg.clone());
                }
            }
        } else if arg.len() > 1 && arg.starts_with('-') {
            let mut cluster = arg[1..].chars();
            while let Some(short) = cluster.next() {
                let Some(option) = spec.options.iter().find(|o| o.short == Some(short)) else {
                    found
                        .unknown
                        .get_or_insert_with(|| format!("-{short}{}", cluster.as_str()));
                    break;
                };
                if option.value.is_none() {
                    found.values.push((option.long, None));
                    continue;
                }
                let attached = cluster.as_str();
                let value = if attached.is_empty() {
                    rest.next().cloned().ok_or_else(|| missing_value(option))?
                } else {
                    attached.to_owned()
                };
                found.values.push((option.long, Some(value)));
                break;
            }
        } else {
            found.operands.push(arg.clone());
        }
    }
    Ok(found)
}

/// The outcome that stands in for the command, if any. The checks are in `commander`'s order: help, mandatory options, unknown options, then the number of arguments.
fn check(spec: &Spec, found: &Found) -> Option<Parsed> {
    if found.help {
        return Some(Parsed::Print(spec.help.to_owned()));
    }
    if let Some(option) = spec
        .options
        .iter()
        .find(|option| option.required && !found.has(option.long))
    {
        let short = option.short.unwrap_or_default();
        return Some(Parsed::Fail(format!(
            "error: required option '-{short}, --{} {}' not specified",
            option.long,
            option.value.unwrap_or_default()
        )));
    }
    if let Some(unknown) = &found.unknown {
        return Some(Parsed::Fail(format!(
            "error: unknown option '{unknown}'{}",
            suggestion(unknown, spec)
        )));
    }
    let expected = usize::from(spec.argument.is_some());
    // The argument of the root command is optional.
    if let Some(argument) = spec.argument
        && found.operands.is_empty()
        && !spec.name.is_empty()
    {
        return Some(Parsed::Fail(format!(
            "error: missing required argument '{argument}'"
        )));
    }
    if found.operands.len() > expected {
        let command = if spec.name.is_empty() {
            String::new()
        } else {
            format!(" for '{}'", spec.name)
        };
        let plural = if expected == 1 { "" } else { "s" };
        return Some(Parsed::Fail(format!(
            "error: too many arguments{command}. Expected {expected} argument{plural} but got {}: {}.",
            found.operands.len(),
            found.operands.join(", ")
        )));
    }
    None
}

/// ECMAScript `parseInt(value, 10)`: the leading integer of the text.
fn parse_int(value: &str) -> Option<i64> {
    let value = value.trim_start();
    let sign = usize::from(value.starts_with(['-', '+']));
    let end = value[sign..]
        .find(|c: char| !c.is_ascii_digit())
        .map_or(value.len(), |at| at + sign);
    value[..end].parse().ok()
}

/// Parse the arguments after the program name.
pub(super) fn parse(args: &[String]) -> Parsed {
    let command = args
        .iter()
        .position(|arg| !arg.starts_with('-'))
        .and_then(|at| {
            let spec = COMMANDS.iter().find(|spec| spec.name == args[at])?;
            Some((at, spec))
        });
    let (spec, before, after) = match command {
        Some((at, spec)) => (spec, &args[..at], &args[at + 1..]),
        None => (&ROOT, &args[..0], args),
    };
    let scanned = scan(&ROOT, before).and_then(|root| Ok((root, scan(spec, after)?)));
    let (root, found) = match scanned {
        Ok(scanned) => scanned,
        Err(message) => return Parsed::Fail(message),
    };
    if root.has("version") || found.has("version") {
        return Parsed::Print(env!("CARGO_PKG_VERSION").to_owned());
    }
    if root.help {
        return Parsed::Print(ROOT.help.to_owned());
    }
    if let Some(unknown) = &root.unknown {
        return Parsed::Fail(format!(
            "error: unknown option '{unknown}'{}",
            suggestion(unknown, &ROOT)
        ));
    }
    if let Some(outcome) = check(spec, &found) {
        return outcome;
    }
    let argument = found.operands.first().cloned();
    let text = || argument.clone().unwrap_or_default();
    let run = || RunOptions {
        config: text(),
        output: found.value("output"),
        format: found.value("format"),
        no_aggregate: found.has("no-aggregate"),
        jobs: None,
        verbose: found.has("verbose"),
        quiet: found.has("quiet"),
        dry_run: found.has("dry-run"),
        unsafe_in_process: found.has("unsafe-in-process"),
    };
    Parsed::Command(match spec.name {
        "run" => {
            let mut options = run();
            if let Some(jobs) = found.value("jobs") {
                let Some(parsed) = parse_int(&jobs) else {
                    return Parsed::Fail(format!(
                        "error: option '-j, --jobs <number>' argument '{jobs}' is invalid."
                    ));
                };
                options.jobs = Some(parsed);
            }
            Command::Run(options)
        }
        "validate" => Command::Validate { config: text() },
        "plan" => Command::Plan { config: text() },
        "aggregate" => Command::Aggregate {
            results: text(),
            output: found.value("output"),
            format: found.value("format"),
        },
        "evaluate" => Command::Evaluate(EvaluateOptions {
            input: text(),
            evaluation_type: found.value("type").unwrap_or_default(),
            config: found.value("config"),
            output: found.value("output"),
            format: found.value("format"),
            verbose: found.has("verbose"),
        }),
        "schema" => Command::Schema {
            output: found.value("output"),
        },
        _ if argument.is_none() => return Parsed::Print(ROOT.help.to_owned()),
        _ => Command::Run(run()),
    })
}
