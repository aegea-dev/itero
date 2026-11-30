//! `itero ws build [<name>]`: each folder in `src/` (or the one named)
//! built by its language's own tool into `actions/<name>`, checked as `ws
//! check` checks a module; a component whose source did not change is not
//! built again. The tools here are fakes that say how they were called and
//! write a fixture where the real one would write its module.
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Output;

fn file(d: &Path, rel: &str, text: &str) {
    let p = d.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/wasm")
        .join(name)
}

/// A fake tool in `<d>/bin`: it writes its name and arguments, one a line,
/// to `<d>/called`, its environment to `<d>/called.env`, then runs `then`.
fn tool(d: &Path, name: &str, then: &str) {
    let bin = d.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let f = bin.join(name);
    std::fs::write(
        &f,
        format!(
            "#!/bin/sh\n\
             printf '%s\\n' \"{name}\" \"$@\" > \"$CALLED\"; env > \"$CALLED.env\"\n\
             {then}\n"
        ),
    )
    .unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// What a fake tool given `-o <file>` does: the module copied there.
const COPY_TO_O: &str = r#"out=; while [ $# -gt 0 ]; do [ "$1" = -o ] && out="$2"; shift; done
cp "$FAKE_WASM" "$out""#;

/// A fake cargo: the module copied where cargo writes a binary for wasip1,
/// and the JSON line that says so.
fn cargo(d: &Path) {
    tool(
        d,
        "cargo",
        r#"dir="$PWD/target/wasm32-wasip1/release"; mkdir -p "$dir"
cp "$FAKE_WASM" "$dir/eylem.wasm"
echo '{"reason":"compiler-artifact","executable":null}'
echo "{\"reason\":\"compiler-artifact\",\"executable\":\"$dir/eylem.wasm\"}"
echo '{"reason":"build-finished","success":true}'"#,
    );
}

fn build(d: &Path, args: &[&str], module: &Path) -> Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_itero"))
        .args(["ws", "build"])
        .args(args)
        .current_dir(d)
        .env("PATH", format!("{}:/usr/bin:/bin", d.join("bin").display()))
        .env("CALLED", d.join("called"))
        .env("FAKE_WASM", module)
        .env("ITERO_NO_SECRET_STORE", "1")
        .env("XDG_STATE_HOME", d.join("durum"))
        .env("XDG_CACHE_HOME", d.join("önbellek"))
        .output()
        .unwrap()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn said(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

fn called(d: &Path) -> Vec<String> {
    lines(&d.join("called"))
}

fn lines(f: &Path) -> Vec<String> {
    std::fs::read_to_string(f)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect()
}

fn workspace() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    file(d.path(), "itero.config.json", "{}");
    d
}

#[test]
fn rust_is_built_for_wasip1_and_lands_in_actions_executable() {
    let d = workspace();
    file(
        d.path(),
        "src/çevir/Cargo.toml",
        "[package]\nname = \"eylem\"\n",
    );
    cargo(d.path());
    let o = build(d.path(), &["çevir"], &fixture("eylem.wasm"));
    assert!(o.status.success(), "{}", said(&o));
    let c = called(d.path());
    assert_eq!(
        &c[..6],
        [
            "cargo",
            "build",
            "--release",
            "--target",
            "wasm32-wasip1",
            "--message-format=json-render-diagnostics"
        ],
        "{c:?}"
    );
    let action = d.path().join("actions/çevir");
    assert!(itero::engine::wasm::is_module(&action));
    assert_eq!(
        std::fs::read(&action).unwrap(),
        std::fs::read(fixture("eylem.wasm")).unwrap()
    );
    assert_eq!(
        std::fs::metadata(&action).unwrap().permissions().mode() & 0o111,
        0o111
    );
    let kb = std::fs::metadata(fixture("eylem.wasm"))
        .unwrap()
        .len()
        .div_ceil(1024);
    assert_eq!(
        String::from_utf8_lossy(&o.stdout).trim(),
        format!("built actions/çevir from src/çevir/ (Rust, {kb} KB)")
    );
    // compiled under the action's own name: its copy maps it, compiling nothing
    let cache = d.path().join(".itero/wasm");
    assert!(cache.join("çevir.cwasm").is_file());
    let (_, compiled) = itero::engine::wasm::load_telling(d.path(), &action).unwrap();
    assert!(!compiled, "the copy compiled it again");
}

#[test]
fn go_is_built_with_goos_wasip1_and_goarch_wasm() {
    let d = workspace();
    file(d.path(), "src/git/go.mod", "module git\n");
    tool(d.path(), "go", COPY_TO_O);
    let o = build(d.path(), &["git"], &fixture("eylem.wasm"));
    assert!(o.status.success(), "{}", said(&o));
    let c = called(d.path());
    assert_eq!(&c[..3], ["go", "build", "-o"], "{c:?}");
    assert_eq!(c[4], ".", "{c:?}");
    let env = lines(&d.path().join("called.env"));
    assert!(env.iter().any(|l| l == "GOOS=wasip1"));
    assert!(env.iter().any(|l| l == "GOARCH=wasm"));
    assert!(itero::engine::wasm::is_module(
        &d.path().join("actions/git")
    ));
    assert!(String::from_utf8_lossy(&o.stdout).contains("(Go, "));
    assert_eq!(left_in_build(d.path()), Vec::<String>::new());
}

/// What a build left in its working folder: nothing, the module is in
/// `actions/` and its compiled form in `.itero/wasm/`.
fn left_in_build(d: &Path) -> Vec<String> {
    std::fs::read_dir(d.join(".itero/wasm/build"))
        .map(|r| {
            r.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn javascript_and_python_are_built_against_iteros_wit() {
    let d = workspace();
    // as the tool sees it: a Mac's temporary folder is behind a link
    let wit = d.path().canonicalize().unwrap().join(".itero/wit");
    file(d.path(), "src/js/app.js", "export const run = {};\n");
    file(d.path(), "src/py/app.py", "class Run: pass\n");
    tool(d.path(), "jco", COPY_TO_O);
    tool(d.path(), "componentize-py", COPY_TO_O);

    let o = build(d.path(), &["js"], &fixture("bileşen.wasm"));
    assert!(o.status.success(), "{}", said(&o));
    let c = called(d.path());
    let wit_s = wit.display().to_string();
    assert_eq!(
        &c[..11],
        [
            "jco",
            "componentize",
            "app.js",
            "--wit",
            &wit_s,
            "-n",
            "action",
            "-d",
            "http",
            "-d",
            "fetch-event"
        ],
        "{c:?}"
    );
    assert_eq!(c[11], "-o", "{c:?}");
    assert!(itero::engine::wasm::is_module(&d.path().join("actions/js")));
    assert!(String::from_utf8_lossy(&o.stdout).contains("(JavaScript, "));

    let o = build(d.path(), &["py"], &fixture("bileşen.wasm"));
    assert!(o.status.success(), "{}", said(&o));
    let c = called(d.path());
    assert_eq!(
        &c[..7],
        [
            "componentize-py",
            "-d",
            &wit_s,
            "-w",
            "action",
            "componentize",
            "app"
        ],
        "{c:?}"
    );
    assert_eq!(c[7], "-o", "{c:?}");
    assert!(String::from_utf8_lossy(&o.stdout).contains("(Python, "));

    // itero's world and WASI's files, as itero has them
    for (path, text) in itero::engine::wasm::WIT {
        assert_eq!(&std::fs::read_to_string(wit.join(path)).unwrap(), text);
    }
}

#[test]
fn a_missing_tool_is_said_with_how_to_install_it() {
    let d = workspace();
    file(d.path(), "src/js/app.js", "export const run = {};\n");
    std::fs::create_dir_all(d.path().join("bin")).unwrap();
    let o = build(d.path(), &["js"], &fixture("bileşen.wasm"));
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));
    assert!(
        said(&o).contains(
            "needs jco: npm install -g @bytecodealliance/jco @bytecodealliance/componentize-js"
        ),
        "{}",
        said(&o)
    );
    assert!(!d.path().join("actions/js").exists());
}

#[test]
fn a_folder_with_none_or_two_languages_is_refused_naming_what_it_looks_for() {
    let d = workspace();
    std::fs::create_dir_all(d.path().join("src/boş")).unwrap();
    file(d.path(), "src/iki/Cargo.toml", "[package]\n");
    file(d.path(), "src/iki/app.py", "\n");
    file(d.path(), "src/üç/go.mod", "\n");
    file(d.path(), "src/üç/app.js", "\n");
    file(d.path(), "src/üç/app.py", "\n");
    let o = build(d.path(), &["boş"], &fixture("eylem.wasm"));
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(
        err(&o),
        "src/boş/\n  error: has none of Cargo.toml, go.mod, app.js, app.py\n1 error, 0 warnings\n"
    );
    let o = build(d.path(), &["iki"], &fixture("eylem.wasm"));
    assert_eq!(o.status.code(), Some(1));
    assert!(
        err(&o).contains("src/iki/\n  error: has Cargo.toml and app.py: one language a folder"),
        "{}",
        err(&o)
    );
    let o = build(d.path(), &["üç"], &fixture("eylem.wasm"));
    assert!(
        err(&o).contains("  error: has go.mod, app.js and app.py: one language a folder"),
        "{}",
        err(&o)
    );
    let o = build(d.path(), &["yok"], &fixture("eylem.wasm"));
    assert_eq!(o.status.code(), Some(1));
    assert!(
        err(&o).starts_with("error: no folder src/yok/: a module's source is in src/<name>/\n"),
        "{}",
        err(&o)
    );
    let o = build(d.path(), &["../dış"], &fixture("eylem.wasm"));
    assert!(
        err(&o).starts_with("error: ../dış: the name of a folder in src/, not a path\n"),
        "{}",
        err(&o)
    );
    assert!(!d.path().join("actions").exists());
}

#[test]
fn a_failed_build_leaves_the_action_as_it_was() {
    let d = workspace();
    file(d.path(), "src/çevir/Cargo.toml", "[package]\n");
    file(d.path(), "actions/çevir", "eski");
    tool(
        d.path(),
        "cargo",
        "echo 'error[E0425]: cannot find value `x`' >&2; exit 101",
    );
    let o = build(d.path(), &["çevir"], &fixture("eylem.wasm"));
    assert_eq!(o.status.code(), Some(1));
    let s = said(&o);
    assert!(s.contains("error[E0425]: cannot find value `x`"), "{s}");
    assert!(
        s.contains("src/çevir/\n  error: cargo could not build it: its messages are above"),
        "{s}"
    );
    assert_eq!(
        std::fs::read_to_string(d.path().join("actions/çevir")).unwrap(),
        "eski"
    );
}

#[test]
fn what_itero_cannot_run_is_not_written() {
    let d = workspace();
    file(d.path(), "src/çevir/Cargo.toml", "[package]\n");
    let http = d.path().join("ağ.wasm");
    std::fs::write(
        &http,
        wat::parse_str(
            r#"(module (import "wasi:http/outgoing-handler" "handle" (func)) (func (export "_start")))"#,
        )
        .unwrap(),
    )
    .unwrap();
    cargo(d.path());
    let o = build(d.path(), &["çevir"], &http);
    assert_eq!(o.status.code(), Some(1));
    let s = said(&o);
    assert!(
        s.contains("src/çevir/\n  error: itero cannot run it: ") && s.contains("wasi:http"),
        "{s}"
    );
    assert!(!d.path().join("actions/çevir").exists());
    assert_eq!(left_in_build(d.path()), Vec::<String>::new());
}

#[test]
fn a_crate_of_more_than_one_binary_is_refused_naming_them() {
    let d = workspace();
    file(d.path(), "src/çevir/Cargo.toml", "[package]\n");
    tool(
        d.path(),
        "cargo",
        r#"dir="$PWD/target/wasm32-wasip1/release"; mkdir -p "$dir"
for b in birinci ikinci; do
  cp "$FAKE_WASM" "$dir/$b.wasm"
  echo "{\"reason\":\"compiler-artifact\",\"executable\":\"$dir/$b.wasm\"}"
done"#,
    );
    let o = build(d.path(), &["çevir"], &fixture("eylem.wasm"));
    assert_eq!(o.status.code(), Some(1));
    assert!(
        said(&o).contains("  error: builds birinci.wasm and ikinci.wasm: an action is one binary"),
        "{}",
        said(&o)
    );
    assert!(!d.path().join("actions/çevir").exists());
}

#[test]
fn json_says_what_was_built() {
    let d = workspace();
    file(d.path(), "src/çevir/Cargo.toml", "[package]\n");
    cargo(d.path());
    let o = build(d.path(), &["çevir", "--json"], &fixture("eylem.wasm"));
    assert!(o.status.success(), "{}", said(&o));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    let bytes = std::fs::metadata(fixture("eylem.wasm")).unwrap().len();
    assert_eq!(
        v,
        serde_json::json!({
            "built": [{"action": "çevir", "file": "actions/çevir", "language": "rust",
                       "bytes": bytes, "up_to_date": false}],
            "errors": [],
            "warnings": []
        })
    );
}

#[test]
fn with_a_context_it_says_it_builds_on_this_machine() {
    let d = workspace();
    file(d.path(), "src/çevir/Cargo.toml", "[package]\n");
    cargo(d.path());
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_itero"))
        .args(["--context", "x", "ws", "build", "çevir"])
        .current_dir(d.path())
        .env("XDG_STATE_HOME", d.path().join("durum"))
        .env("XDG_CONFIG_HOME", d.path().join("ayar"))
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(
        said(&o).contains("itero ws build works on this machine: run it on x's server"),
        "{}",
        said(&o)
    );
    assert!(!d.path().join("actions/çevir").exists());
}

#[test]
fn every_folder_in_src_is_built_and_every_problem_told_at_once() {
    let d = workspace();
    file(d.path(), "src/çevir/Cargo.toml", "[package]\n");
    cargo(d.path());
    file(d.path(), "src/git/go.mod", "module git\n");
    tool(d.path(), "go", "echo 'main.go:3: undefined: ğ' >&2; exit 1");
    file(d.path(), "src/py/app.py", "\n");
    file(d.path(), "src/notlar/oku.md", "\n");
    file(d.path(), "src/.gizli/Cargo.toml", "[package]\n");
    file(d.path(), "src/dosya.txt", "\n");
    let o = build(d.path(), &[], &fixture("eylem.wasm"));
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));
    // the one that built did, whatever the others did
    assert!(itero::engine::wasm::is_module(
        &d.path().join("actions/çevir")
    ));
    assert!(
        String::from_utf8_lossy(&o.stdout)
            .starts_with("built actions/çevir from src/çevir/ (Rust, "),
        "{}",
        said(&o)
    );
    let e = err(&o);
    assert!(e.contains("main.go:3: undefined: ğ"), "{e}");
    let told = &e[e.find("src/git/\n").expect("src/git/ told")..];
    assert_eq!(
        told,
        "src/git/\n  error: go could not build it: its messages are above\n\
         src/py/\n  error: needs componentize-py: pip install componentize-py\n\
         src/notlar/\n  warning: has none of Cargo.toml, go.mod, app.js, app.py: not built\n\
         2 errors, 1 warning\n"
    );
    assert!(!d.path().join("actions/.gizli").exists());
    assert!(!d.path().join("actions/git").exists());
}

#[test]
fn json_tells_the_problems_as_ws_check_does() {
    let d = workspace();
    file(d.path(), "src/py/app.py", "\n");
    std::fs::create_dir_all(d.path().join("src/boş")).unwrap();
    let o = build(d.path(), &["--json"], &fixture("eylem.wasm"));
    assert_eq!(o.status.code(), Some(1));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["built"], serde_json::json!([]));
    assert_eq!(
        v["errors"],
        serde_json::json!([{"message": "needs componentize-py: pip install componentize-py",
                            "at": "src/py", "file": "src/py/", "place": ""}])
    );
    assert_eq!(v["warnings"][0]["file"], "src/boş/");
}

#[test]
fn nothing_to_build_is_said() {
    let d = workspace();
    let o = build(d.path(), &[], &fixture("eylem.wasm"));
    assert!(o.status.success(), "{}", said(&o));
    assert_eq!(err(&o), "nothing to build: no folder in src/\n");
}

#[test]
fn a_component_whose_source_did_not_change_is_not_built_again() {
    let d = workspace();
    file(d.path(), "src/js/app.js", "export const run = {};\n");
    file(d.path(), "src/js/node_modules/paket/index.js", "1\n");
    tool(d.path(), "jco", COPY_TO_O);
    let module = fixture("bileşen.wasm");
    let o = build(d.path(), &["js"], &module);
    assert!(o.status.success(), "{}", said(&o));
    let again = |what: &str| {
        std::fs::remove_file(d.path().join("called")).ok();
        let o = build(d.path(), &[], &module);
        assert!(o.status.success(), "{what}: {}", said(&o));
        (
            String::from_utf8_lossy(&o.stdout).into_owned(),
            d.path().join("called").exists(),
        )
    };
    let up = "actions/js is up to date with src/js/\n".to_string();
    assert_eq!(again("unchanged"), (up.clone(), false));
    // what the tool installs or leaves is not the source
    file(d.path(), "src/js/node_modules/paket/index.js", "2\n");
    assert_eq!(again("node_modules"), (up.clone(), false));
    // a changed source, a new file, a replaced or removed action: built again
    file(
        d.path(),
        "src/js/app.js",
        "export const run = { run() {} };\n",
    );
    assert!(again("changed").1);
    assert_eq!(again("built").0, up);
    file(d.path(), "src/js/yardım.js", "\n");
    assert!(again("new file").1);
    std::fs::write(d.path().join("actions/js"), "başka").unwrap();
    assert!(again("replaced").1);
    std::fs::remove_file(d.path().join("actions/js")).unwrap();
    assert!(again("removed").1);
    assert!(itero::engine::wasm::is_module(&d.path().join("actions/js")));
}

#[test]
fn rust_and_go_always_run_their_tool_which_builds_only_what_changed() {
    let d = workspace();
    file(d.path(), "src/çevir/Cargo.toml", "[package]\n");
    cargo(d.path());
    let o = build(d.path(), &["çevir"], &fixture("eylem.wasm"));
    assert!(o.status.success(), "{}", said(&o));
    std::fs::remove_file(d.path().join("called")).unwrap();
    let o = build(d.path(), &["çevir"], &fixture("eylem.wasm"));
    assert!(o.status.success(), "{}", said(&o));
    assert!(d.path().join("called").exists());
    assert!(String::from_utf8_lossy(&o.stdout).starts_with("built actions/çevir"));
}
