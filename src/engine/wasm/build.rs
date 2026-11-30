//! `itero ws build [<name>]`: each folder in `src/` (or the one named)
//! built into `actions/<name>` by its language's own tool, checked as `ws
//! check` checks a module, then put in place. Cargo and Go build only what
//! changed, so they always run; a component's tools build it all again, so
//! one whose source did not change is not built. itero installs no
//! toolchain: a missing one is said with how to get it.
use crate::answer::workspace::{Told, told_as_is};
use crate::problem::Problem;
use crate::workspace::Workspace;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Rust,
    Go,
    JavaScript,
    Python,
}

impl Language {
    /// The file that tells each in a source folder.
    const ALL: [(Language, &'static str); 4] = [
        (Language::Rust, "Cargo.toml"),
        (Language::Go, "go.mod"),
        (Language::JavaScript, "app.js"),
        (Language::Python, "app.py"),
    ];

    pub fn name(self) -> &'static str {
        match self {
            Language::Rust => "Rust",
            Language::Go => "Go",
            Language::JavaScript => "JavaScript",
            Language::Python => "Python",
        }
    }

    /// The program it runs, and how to get it when it is not there.
    fn tool(self) -> (&'static str, &'static str) {
        match self {
            Language::Rust => (
                "cargo",
                "https://rustup.rs, then rustup target add wasm32-wasip1",
            ),
            Language::Go => ("go", "https://go.dev/dl"),
            Language::JavaScript => (
                "jco",
                "npm install -g @bytecodealliance/jco @bytecodealliance/componentize-js",
            ),
            Language::Python => ("componentize-py", "pip install componentize-py"),
        }
    }

    /// A component, whose tool builds it all each time.
    fn component(self) -> bool {
        matches!(self, Language::JavaScript | Language::Python)
    }
}

/// An action built, or found up to date with its source.
#[derive(Debug, serde::Serialize)]
pub struct Built {
    pub action: String,
    /// Under the workspace: `actions/<name>`.
    pub file: PathBuf,
    pub language: Language,
    pub bytes: u64,
    /// A component whose source did not change since it was built: not
    /// built again.
    pub up_to_date: bool,
}

/// What `itero ws build` did: the actions it built or found up to date, and
/// every problem, each told under its folder as `ws check` tells them.
#[derive(Debug, serde::Serialize)]
pub struct Report {
    pub built: Vec<Built>,
    pub errors: Vec<Told>,
    pub warnings: Vec<Told>,
}

/// Every folder in `src/`, or the one named, built in turn: one that fails
/// leaves its action as it was and the others are built. `each` is told of
/// each action as it is done. A name that is not a folder in `src/` is
/// refused before anything is built.
pub fn build(
    ws: &Workspace,
    only: Option<&str>,
    mut each: impl FnMut(&Built),
) -> Result<Report, String> {
    let names = match only {
        Some(name) => {
            if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\']) {
                return Err(format!("{name}: the name of a folder in src/, not a path"));
            }
            if !ws.root.join("src").join(name).is_dir() {
                return Err(format!(
                    "no folder src/{name}/: a module's source is in src/<name>/"
                ));
            }
            vec![name.to_string()]
        }
        None => folders(&ws.root.join("src"))?,
    };
    let mut report = Report {
        built: vec![],
        errors: vec![],
        warnings: vec![],
    };
    for name in names {
        let told = |message: String| {
            told_as_is(
                &Problem::new(format!("src/{name}"), message).placed(format!("src/{name}/"), ""),
            )
        };
        match one(ws, &name) {
            Ok(Some(b)) => {
                each(&b);
                report.built.push(b);
            }
            Ok(None) if only.is_some() => report
                .errors
                .push(told(format!("has none of {}", looked_for()))),
            // a folder of something else, when every folder is built
            Ok(None) => report
                .warnings
                .push(told(format!("has none of {}: not built", looked_for()))),
            Err(e) => report.errors.push(told(e)),
        }
    }
    Ok(report)
}

/// The folders in `src/` by name, not the hidden ones; none without `src/`.
fn folders(src: &Path) -> Result<Vec<String>, String> {
    let entries = match std::fs::read_dir(src) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(format!("cannot read {}: {e}", src.display())),
    };
    let mut names = vec![];
    for e in entries {
        let e = e.map_err(|e| format!("cannot read {}: {e}", src.display()))?;
        let name = e.file_name().to_string_lossy().into_owned();
        if !name.starts_with('.') && e.path().is_dir() {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

/// The files that tell a language, as a message lists them.
fn looked_for() -> String {
    let all: Vec<&str> = Language::ALL.iter().map(|(_, f)| *f).collect();
    all.join(", ")
}

/// `src/<name>/` built, checked, and put at `actions/<name>`; none when the
/// folder holds none of the files that tell a language. A failure leaves
/// the action as it was.
fn one(ws: &Workspace, name: &str) -> Result<Option<Built>, String> {
    let src = ws.root.join("src").join(name);
    let found: Vec<(Language, &str)> = Language::ALL
        .into_iter()
        .filter(|(_, f)| src.join(f).is_file())
        .collect();
    let language = match found.as_slice() {
        [(l, _)] => *l,
        [] => return Ok(None),
        [rest @ .., (_, last)] => {
            let rest: Vec<&str> = rest.iter().map(|(_, f)| *f).collect();
            return Err(format!(
                "has {} and {last}: one language a folder",
                rest.join(", ")
            ));
        }
    };
    let actions = ws
        .actions
        .first()
        .cloned()
        .unwrap_or_else(|| ws.root.join("actions"));
    let file = actions.join(name);
    let shown = file.strip_prefix(&ws.root).unwrap_or(&file).to_path_buf();
    // what a component was built from, and the action it made
    let record = ws
        .root
        .join(".itero")
        .join("wasm")
        .join(format!("{name}.source"));
    let source = if language.component() {
        let sum = source_sum(&src)?;
        if std::fs::read_to_string(&record)
            .ok()
            .as_deref()
            .map(str::trim)
            == Some(format!("{sum} {}", file_sum(&file)).as_str())
        {
            let bytes = std::fs::metadata(&file)
                .map_err(|e| format!("cannot read {}: {e}", file.display()))?
                .len();
            return Ok(Some(Built {
                action: name.into(),
                file: shown,
                language,
                bytes,
                up_to_date: true,
            }));
        }
        Some(sum)
    } else {
        None
    };
    let (program, get) = language.tool();
    if !crate::needs::found(program, std::env::var_os("PATH").as_deref()) {
        return Err(format!("needs {program}: {get}"));
    }
    let work = ws.root.join(".itero").join("wasm").join("build");
    std::fs::create_dir_all(&work).map_err(|e| format!("cannot make {}: {e}", work.display()))?;
    let out = work.join(format!("{name}.wasm"));
    let staged = work.join(name);
    // the working files go, built or not: the module is in actions/ then,
    // and its compiled form in .itero/wasm/
    let _gone = Gone([out.clone(), staged.clone()]);
    let made = match language {
        Language::Rust => rust(&src)?,
        Language::Go => {
            run(
                Command::new(program)
                    .args(["build", "-o"])
                    .arg(&out)
                    .arg(".")
                    .env("GOOS", "wasip1")
                    .env("GOARCH", "wasm"),
                &src,
            )?;
            out.clone()
        }
        Language::JavaScript | Language::Python => {
            let wit = ws.root.join(".itero").join("wit");
            for (path, text) in super::WIT {
                let f = wit.join(path);
                let dir = f.parent().expect("a file under wit/");
                std::fs::create_dir_all(dir)
                    .and_then(|()| std::fs::write(&f, text))
                    .map_err(|e| format!("cannot write {}: {e}", f.display()))?;
            }
            let mut c = Command::new(program);
            if language == Language::JavaScript {
                c.args(["componentize", "app.js", "--wit"]).arg(&wit).args([
                    "-n",
                    "action",
                    "-d",
                    "http",
                    "-d",
                    "fetch-event",
                    "-o",
                ]);
            } else {
                c.arg("-d")
                    .arg(&wit)
                    .args(["-w", "action", "componentize", "app", "-o"]);
            }
            run(c.arg(&out), &src)?;
            out.clone()
        }
    };
    // under the action's own name, so the cache `load` writes is the one
    // the action's copy maps: compiled once, here
    std::fs::copy(&made, &staged).map_err(|e| {
        format!(
            "cannot copy {} to {}: {e}",
            made.display(),
            staged.display()
        )
    })?;
    // checked as ws check and a copy load it, before it is an action
    super::load(&ws.root, &staged)?;
    std::fs::create_dir_all(&actions)
        .map_err(|e| format!("cannot make {}: {e}", actions.display()))?;
    // through a temporary file and a rename: a copy reading the old one
    // keeps it whole
    let tmp = actions.join(format!(".{name}.new"));
    std::fs::copy(&staged, &tmp)
        .and_then(|_| std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)))
        .and_then(|()| std::fs::rename(&tmp, &file))
        .map_err(|e| format!("cannot write {}: {e}", file.display()))?;
    let bytes = std::fs::metadata(&file)
        .map_err(|e| format!("cannot read {}: {e}", file.display()))?
        .len();
    if let Some(sum) = source {
        std::fs::write(&record, format!("{sum} {}\n", file_sum(&file)))
            .map_err(|e| format!("cannot write {}: {e}", record.display()))?;
    }
    Ok(Some(Built {
        action: name.into(),
        file: shown,
        language,
        bytes,
        up_to_date: false,
    }))
}

/// The folders a tool fills that are not the source.
const NOT_SOURCE: [&str; 3] = ["target", "node_modules", "__pycache__"];

/// What a component is built from, as one sum: each file under `src` (by
/// its path there, in order) but the tools' own folders, and itero's WIT,
/// so a new itero's world builds it again.
fn source_sum(src: &Path) -> Result<String, String> {
    use sha2::Digest;
    fn walk(dir: &Path, under: &Path, h: &mut sha2::Sha256) -> Result<(), String> {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .and_then(|r| r.collect::<Result<Vec<_>, _>>())
            .map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let path = e.path();
            let kind = e
                .file_type()
                .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
            let rel = path.strip_prefix(under).unwrap_or(&path);
            if kind.is_dir() {
                if !NOT_SOURCE.iter().any(|n| e.file_name() == *n) {
                    walk(&path, under, h)?;
                }
                continue;
            }
            let bytes = if kind.is_symlink() {
                std::fs::read_link(&path).map(|t| t.as_os_str().as_encoded_bytes().to_vec())
            } else {
                std::fs::read(&path)
            }
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
            // each file's path and length before it: no two folders sum alike
            h.update(rel.as_os_str().as_encoded_bytes());
            h.update([0]);
            h.update((bytes.len() as u64).to_le_bytes());
            h.update(&bytes);
        }
        Ok(())
    }
    let mut h = sha2::Sha256::new();
    walk(src, src, &mut h)?;
    for (path, text) in super::WIT {
        h.update(path.as_bytes());
        h.update([0]);
        h.update(text.as_bytes());
    }
    Ok(super::hex(&h.finalize()))
}

/// The sum of an action's file; empty when there is none to read.
fn file_sum(file: &Path) -> String {
    use sha2::Digest;
    std::fs::read(file)
        .map(|b| super::hex(&sha2::Sha256::digest(&b)))
        .unwrap_or_default()
}

/// Files removed when it goes, each if it is there.
struct Gone([PathBuf; 2]);

impl Drop for Gone {
    fn drop(&mut self) {
        for f in &self.0 {
            // a file a tool never wrote is not there: nothing to remove
            let _ = std::fs::remove_file(f);
        }
    }
}

/// Cargo's build for wasip1; the module's path from its JSON messages.
fn rust(src: &Path) -> Result<PathBuf, String> {
    let out = Command::new("cargo")
        .args([
            "build",
            "--release",
            "--target",
            "wasm32-wasip1",
            "--message-format=json-render-diagnostics",
        ])
        .current_dir(src)
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("cannot run cargo: {e}"))?;
    if !out.status.success() {
        return Err("cargo could not build it: its messages are above".into());
    }
    let mut built: Vec<PathBuf> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|v| v["reason"] == "compiler-artifact")
        .filter_map(|v| v["executable"].as_str().map(PathBuf::from))
        .filter(|p| p.extension().is_some_and(|x| x == "wasm"))
        .collect();
    match built.len() {
        1 => Ok(built.remove(0)),
        0 => Err("cargo built no binary: a module is a binary crate (src/main.rs)".into()),
        _ => {
            // in order: cargo tells them as each is done
            let mut names: Vec<String> = built
                .iter()
                .filter_map(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .collect();
            names.sort();
            let (last, rest) = names.split_last().expect("more than one");
            Err(format!(
                "builds {} and {last}: an action is one binary",
                rest.join(", ")
            ))
        }
    }
}

/// A tool run in `src`, its output shown as it goes, on stderr: stdout is
/// the build's own line or JSON. Its failure said.
fn run(c: &mut Command, src: &Path) -> Result<(), String> {
    let program = c.get_program().to_string_lossy().to_string();
    let status = c
        .current_dir(src)
        .stdin(Stdio::null())
        .stdout(std::io::stderr())
        .status()
        .map_err(|e| format!("cannot run {program}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "{program} could not build it: its messages are above"
        ))
    }
}
