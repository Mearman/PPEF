//! The npm package: `cargo xtask npm build` assembles and packs it, and `cargo xtask npm smoke [--browser]` installs the tarball into a fresh project and runs the programs of `docs/javascript.md` against it.
//!
//! Every script and declaration in the package is written by `wasm-bindgen`; the only addition is the shebang line of the `ppef` bin.

use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::docs;
use crate::run::checked;

/// The compiler release installed into the consumer project.
const TYPESCRIPT: &str = "typescript@6.0.3";
const SHEBANG: &str = "#!/usr/bin/env node\n";
/// How long the browser is given to report the page's result: a bound on a hang, far above the page's work of a few runs.
const BROWSER_LIMIT: Duration = Duration::from_secs(180);
/// How long the browser's children are given to exit: a bound on a hang, far above the time a killed process takes.
const RELEASE_LIMIT: Duration = Duration::from_secs(30);

/// Run a task of the package.
///
/// # Errors
/// A message naming the step that failed.
pub fn task(root: &Path, args: &[String]) -> Result<(), String> {
    let flags: Vec<&str> = args.iter().map(String::as_str).collect();
    match flags.as_slice() {
        ["build"] => build(root).map(|tarball| println!("{}", tarball.display())),
        ["smoke"] => smoke(root, false),
        ["smoke", "--browser"] => smoke(root, true),
        _ => Err("usage: cargo xtask npm <build|smoke [--browser]>".to_owned()),
    }
}

fn io<T>(outcome: std::io::Result<T>, path: &Path) -> Result<T, String> {
    outcome.map_err(|error| format!("{}: {error}", path.display()))
}

fn read(path: &Path) -> Result<String, String> {
    io(fs::read_to_string(path), path)
}

fn write(path: &Path, content: &str) -> Result<(), String> {
    io(fs::write(path, content), path)
}

fn copy(from: &Path, to: &Path) -> Result<(), String> {
    io(fs::copy(from, to), from).map(drop)
}

/// An empty directory at `path`.
fn fresh(path: &Path) -> Result<(), String> {
    if path.exists() {
        io(fs::remove_dir_all(path), path)?;
    }
    io(fs::create_dir_all(path), path)
}

/// The version recorded for `package` in a `Cargo.lock`.
fn locked_version<'a>(lock: &'a str, package: &str) -> Option<&'a str> {
    let name = format!("name = \"{package}\"");
    let mut lines = lock.lines();
    lines.find(|line| *line == name)?;
    lines
        .next()?
        .strip_prefix("version = \"")?
        .strip_suffix('"')
}

/// The workspace's version.
fn workspace_version(manifest: &str) -> Option<&str> {
    manifest
        .split_once("[workspace.package]")?
        .1
        .lines()
        .find_map(|line| line.strip_prefix("version = \"")?.strip_suffix('"'))
}

/// The `wasm-bindgen` command (`WASM_BINDGEN` overrides the one on the path), which must be the release the crates are built with.
fn wasm_bindgen(root: &Path) -> Result<String, String> {
    let lock = read(&root.join("Cargo.lock"))?;
    let wanted = locked_version(&lock, "wasm-bindgen").ok_or("Cargo.lock has no wasm-bindgen")?;
    let command = env::var("WASM_BINDGEN").unwrap_or_else(|_| "wasm-bindgen".to_owned());
    let install = format!("cargo install wasm-bindgen-cli --version {wanted} --locked");
    let output = Command::new(&command)
        .arg("--version")
        .output()
        .map_err(|error| format!("could not run {command} ({error}); {install}"))?;
    let found = String::from_utf8_lossy(&output.stdout);
    if found.split_whitespace().nth(1) == Some(wanted) {
        Ok(command)
    } else {
        Err(format!(
            "{command} is {}, but the lockfile needs {wanted}; {install}",
            found.trim()
        ))
    }
}

/// Where cargo writes, honouring `CARGO_TARGET_DIR`.
fn target_directory(root: &Path) -> PathBuf {
    env::var_os("CARGO_TARGET_DIR")
        .map_or_else(|| root.join("target"), |directory| root.join(directory))
}

/// Compile the binding and keep a copy of the module, since both builds write the same file.
fn compile(root: &Path, feature: &str, keep: &Path) -> Result<(), String> {
    let mut cargo = Command::new(env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned()));
    cargo.current_dir(root).args([
        "rustc",
        "--release",
        "--target",
        "wasm32-unknown-unknown",
        "--package",
        "ppef",
        "--lib",
        "--crate-type",
        "cdylib",
    ]);
    cargo.args(["--features", feature]);
    checked(&mut cargo)?;
    let built = target_directory(root).join("wasm32-unknown-unknown/release/ppef.wasm");
    copy(&built, keep)
}

fn npm() -> Command {
    Command::new(if cfg!(windows) { "npm.cmd" } else { "npm" })
}

/// Build the package and pack it, returning the tarball.
fn build(root: &Path) -> Result<PathBuf, String> {
    let bindgen = wasm_bindgen(root)?;
    let out = target_directory(root).join("npm");
    fresh(&out)?;
    let package = out.join("package");
    io(fs::create_dir_all(&package), &package)?;
    let library = out.join("library.wasm");
    let command_line = out.join("command-line.wasm");
    compile(root, "wasm", &library)?;
    compile(root, "wasm-cli", &command_line)?;

    for (directory, target, module) in [
        ("node", "experimental-nodejs-module", &library),
        ("bundler", "bundler", &library),
        ("web", "web", &library),
        ("cli", "experimental-nodejs-module", &command_line),
    ] {
        checked(
            Command::new(&bindgen)
                .args(["--target", target, "--out-name", "ppef", "--out-dir"])
                .arg(package.join(directory))
                .arg(module),
        )?;
    }

    let bin = package.join("cli/ppef.js");
    let script = read(&bin)?;
    write(&bin, &format!("{SHEBANG}{script}"))?;
    executable(&bin)?;

    let version = workspace_version(&read(&root.join("Cargo.toml"))?)
        .ok_or("Cargo.toml has no workspace version")?
        .to_owned();
    let manifest = read(&root.join("npm/package.json"))?;
    let placeholder = "\"version\": \"0.0.0\"";
    if !manifest.contains(placeholder) {
        return Err(format!("npm/package.json must contain {placeholder}"));
    }
    write(
        &package.join("package.json"),
        &manifest.replace(placeholder, &format!("\"version\": \"{version}\"")),
    )?;
    copy(&root.join("LICENSE"), &package.join("LICENSE"))?;
    copy(&root.join("docs/javascript.md"), &package.join("README.md"))?;
    copy(
        &root.join("ppef.schema.json"),
        &package.join("ppef.schema.json"),
    )?;
    no_node_imports(&package)?;
    no_snippets(&package)?;

    checked(
        npm()
            .current_dir(&package)
            .args(["pack", "--pack-destination"])
            .arg(&out),
    )?;
    Ok(out.join(format!("ppef-{version}.tgz")))
}

#[cfg(unix)]
fn executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    io(
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)),
        path,
    )
}

#[cfg(not(unix))]
fn executable(_path: &Path) -> Result<(), String> {
    Ok(())
}

/// The bundler and web builds must load where Node's modules do not exist.
fn no_node_imports(package: &Path) -> Result<(), String> {
    for directory in ["bundler", "web"] {
        let directory = package.join(directory);
        for entry in io(fs::read_dir(&directory), &directory)? {
            let path = io(entry, &directory)?.path();
            if path.extension().is_none_or(|extension| extension != "js") {
                continue;
            }
            let imports_node = read(&path)?.lines().any(|line| {
                let line = line.trim_start();
                (line.starts_with("import ") && line.contains("node:")) || line.contains("require(")
            });
            if imports_node {
                return Err(format!("{} imports a Node module", path.display()));
            }
        }
    }
    Ok(())
}

/// `wasm-bindgen` writes a `snippets` directory for JavaScript that a crate, ours or a dependency's, carries as source. There must be none.
fn no_snippets(package: &Path) -> Result<(), String> {
    for directory in ["node", "bundler", "web", "cli"] {
        let snippets = package.join(directory).join("snippets");
        if snippets.exists() {
            return Err(format!(
                "{} holds hand-written JavaScript",
                snippets.display()
            ));
        }
    }
    Ok(())
}

/// The names of the documented programs that Node runs, in order.
const PROGRAMS: [&str; 3] = ["library.mjs", "require.cjs", "binary.mjs"];

fn smoke(root: &Path, browser: bool) -> Result<(), String> {
    let tarball = build(root)?;
    let project = env::temp_dir().join(format!("ppef-npm-smoke-{}", std::process::id()));
    fresh(&project)?;
    docs::extract(&root.join("docs/javascript.md"), &project)?;
    checked(
        npm()
            .current_dir(&project)
            .args(["install", "--no-audit", "--no-fund"])
            .arg(&tarball)
            .arg(TYPESCRIPT),
    )?;

    for program in PROGRAMS {
        checked(Command::new("node").current_dir(&project).arg(program))?;
    }

    let bin = project.join(if cfg!(windows) {
        "node_modules/.bin/ppef.cmd"
    } else {
        "node_modules/.bin/ppef"
    });
    let ppef = |args: &[&str]| checked(Command::new(&bin).current_dir(&project).args(args));
    ppef(&["validate", "experiment.json"])?;
    ppef(&["run", "experiment.json", "--jobs", "2"])?;
    checked(Command::new("node").current_dir(&project).arg("verify.mjs"))?;

    checked(Command::new("node").current_dir(&project).args([
        "node_modules/typescript/bin/tsc",
        "--project",
        ".",
    ]))?;
    println!("types: ok");

    if browser {
        run_in_browser(&project)?;
    }
    remove_when_released(&project)
}

/// Remove `directory`, trying again while a process of the stopped browser still writes to it or holds a file in it open: killing the browser does not wait for its children.
fn remove_when_released(directory: &Path) -> Result<(), String> {
    let started = Instant::now();
    loop {
        match fs::remove_dir_all(directory) {
            Ok(()) => return Ok(()),
            Err(_) if started.elapsed() < RELEASE_LIMIT => {
                thread::sleep(Duration::from_millis(100))
            }
            Err(error) => return Err(format!("{}: {error}", directory.display())),
        }
    }
}

/// The Chrome or Chromium to drive: `CHROME`, or an installed one.
fn chrome() -> Result<PathBuf, String> {
    if let Some(path) = env::var_os("CHROME") {
        return Ok(PathBuf::from(path));
    }
    if cfg!(target_os = "macos") {
        let path = PathBuf::from("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome");
        if path.exists() {
            return Ok(path);
        }
    }
    if cfg!(windows) {
        let found = ["ProgramFiles", "ProgramFiles(x86)", "LocalAppData"]
            .iter()
            .filter_map(env::var_os)
            .map(|base| PathBuf::from(base).join("Google/Chrome/Application/chrome.exe"))
            .find(|path| path.exists());
        if let Some(path) = found {
            return Ok(path);
        }
    }
    let names = [
        "google-chrome",
        "google-chrome-stable",
        "chromium",
        "chromium-browser",
    ];
    env::var_os("PATH")
        .iter()
        .flat_map(env::split_paths)
        .flat_map(|directory| names.map(|name| directory.join(name)))
        .find(|path| path.is_file())
        .ok_or_else(|| "no Chrome or Chromium found; set CHROME to its path".to_owned())
}

/// The browser process, stopped when dropped.
struct Browser(Child);

impl Drop for Browser {
    fn drop(&mut self) {
        // Already gone is as good as stopped.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Serve the project, open `browser/index.html` headless and check what the page posts back to `/result`.
fn run_in_browser(project: &Path) -> Result<(), String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|error| error.to_string())?;
    let port = listener
        .local_addr()
        .map_err(|error| error.to_string())?
        .port();
    listener
        .set_nonblocking(true)
        .map_err(|error| error.to_string())?;
    let profile = project.join("chrome-profile");
    let mut command = Command::new(chrome()?);
    command
        .args([
            "--headless=new",
            "--disable-gpu",
            "--no-sandbox",
            "--no-first-run",
        ])
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg(format!("http://127.0.0.1:{port}/browser/index.html"))
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let browser = Browser(
        command
            .spawn()
            .map_err(|error| format!("could not start {command:?}: {error}"))?,
    );
    let started = Instant::now();
    while started.elapsed() < BROWSER_LIMIT {
        match listener.accept() {
            Ok((stream, _)) => {
                if let Some(result) = serve(stream, project)? {
                    drop(browser);
                    println!("browser: {result}");
                    return if result.starts_with("ok ") {
                        Ok(())
                    } else {
                        Err("the browser program failed".to_owned())
                    };
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(20));
            }
            Err(error) => return Err(error.to_string()),
        }
    }
    Err(format!(
        "the page reported nothing within {} seconds",
        BROWSER_LIMIT.as_secs()
    ))
}

/// Answer one request. A `POST` returns its body, the page's result.
fn serve(stream: TcpStream, project: &Path) -> Result<Option<String>, String> {
    let failed = |error: std::io::Error| error.to_string();
    stream.set_nonblocking(false).map_err(failed)?;
    // A connection the browser opens ahead of need and never uses must not stall the server.
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(failed)?;
    let mut reader = BufReader::new(stream);
    let mut request = String::new();
    if reader.read_line(&mut request).is_err() || request.is_empty() {
        return Ok(None);
    }
    let mut length = 0;
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).map_err(failed)?;
        if header.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().map_err(|_| "bad Content-Length")?;
        }
    }
    let mut words = request.split_whitespace();
    let (method, path) = (words.next().unwrap_or(""), words.next().unwrap_or("/"));
    if method == "POST" {
        let mut body = vec![0; length];
        reader.read_exact(&mut body).map_err(failed)?;
        respond(reader.get_mut(), "200 OK", "text/plain", b"").map_err(failed)?;
        return Ok(Some(String::from_utf8_lossy(&body).into_owned()));
    }
    let relative = path.split('?').next().unwrap_or("").trim_start_matches('/');
    let content = (!relative.split('/').any(|part| part == ".."))
        .then(|| fs::read(project.join(relative)).ok())
        .flatten();
    let kind = match relative.rsplit('.').next() {
        Some("html") => "text/html",
        Some("js") => "text/javascript",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    };
    match content {
        Some(body) => respond(reader.get_mut(), "200 OK", kind, &body),
        None => respond(reader.get_mut(), "404 Not Found", "text/plain", b""),
    }
    .map_err(failed)?;
    Ok(None)
}

fn respond(stream: &mut TcpStream, status: &str, kind: &str, body: &[u8]) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)
}

#[cfg(test)]
mod tests {
    use super::{locked_version, workspace_version};

    #[test]
    fn versions_are_read_from_the_manifests() {
        let lock = "[[package]]\nname = \"wasm-bindgen\"\nversion = \"1.2.3\"\n";
        assert_eq!(locked_version(lock, "wasm-bindgen"), Some("1.2.3"));
        assert_eq!(locked_version(lock, "absent"), None);
        let manifest = "[package]\nversion = \"0.0.1\"\n[workspace.package]\nversion = \"4.5.6\"\n";
        assert_eq!(workspace_version(manifest), Some("4.5.6"));
    }
}
