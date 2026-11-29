//! WebAssembly actions: what one is, loaded once through .itero/wasm/,
//! refused with why when itero cannot run it, and a step through one ending
//! as a process's step would.
#![cfg(unix)]
use itero::engine::wasm;
use itero::engine::worker::{Failure, Outcome, StepRun};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/wasm")
        .join(name)
}

/// `from` copied into the workspace's actions/ as `name`, executable.
fn action(root: &Path, name: &str, from: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let f = root.join("actions").join(name);
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::copy(from, &f).unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
    f
}

/// The binary of a module written as text.
fn wasm_of(wat: &str) -> Vec<u8> {
    wat::parse_str(wat).unwrap()
}

#[test]
fn a_module_is_told_by_its_first_bytes() {
    let d = tempfile::tempdir().unwrap();
    assert!(wasm::is_module(&fixture("eylem.wasm")));
    assert!(wasm::is_module(&fixture("bileşen.wasm")));
    let sh = d.path().join("kabuk");
    std::fs::write(&sh, "#!/bin/sh\necho çay\n").unwrap();
    assert!(!wasm::is_module(&sh));
    let short = d.path().join("kısa");
    std::fs::write(&short, b"\0as").unwrap();
    assert!(!wasm::is_module(&short));
    assert!(!wasm::is_module(&d.path().join("yok")));
}

#[test]
fn a_module_and_a_component_load_and_their_compiled_code_is_kept() {
    let d = tempfile::tempdir().unwrap();
    for (name, from) in [("eylem", "eylem.wasm"), ("bileşen", "bileşen.wasm")] {
        let f = action(d.path(), name, &fixture(from));
        wasm::load(d.path(), &f).unwrap();
        let cache = d.path().join(".itero/wasm").join(format!("{name}.cwasm"));
        let written = std::fs::metadata(&cache).unwrap().modified().unwrap();
        // loaded again: the same file, not compiled again
        wasm::load(d.path(), &f).unwrap();
        assert_eq!(
            std::fs::metadata(&cache).unwrap().modified().unwrap(),
            written,
            "{name}"
        );
    }
}

#[test]
fn a_changed_module_is_compiled_again() {
    let d = tempfile::tempdir().unwrap();
    let f = action(d.path(), "eylem", &fixture("eylem.wasm"));
    wasm::load(d.path(), &f).unwrap();
    let sum = d.path().join(".itero/wasm/eylem.sha256");
    let before = std::fs::read_to_string(&sum).unwrap();
    action(d.path(), "eylem", &fixture("bileşen.wasm"));
    wasm::load(d.path(), &f).unwrap();
    assert_ne!(std::fs::read_to_string(&sum).unwrap(), before);
}

#[test]
fn a_cache_file_wasmtime_refuses_is_compiled_again() {
    let d = tempfile::tempdir().unwrap();
    let f = action(d.path(), "eylem", &fixture("eylem.wasm"));
    wasm::load(d.path(), &f).unwrap();
    std::fs::write(d.path().join(".itero/wasm/eylem.cwasm"), "bozuk").unwrap();
    wasm::load(d.path(), &f).unwrap();
}

#[test]
fn what_itero_cannot_run_is_refused_with_why() {
    let d = tempfile::tempdir().unwrap();
    // a module importing what itero does not give
    let http = d.path().join("ağ");
    std::fs::write(
        &http,
        wasm_of(
            r#"(module (import "wasi:http/outgoing-handler" "handle" (func)) (func (export "_start")))"#,
        ),
    )
    .unwrap();
    let e = wasm::load(d.path(), &http).err().unwrap();
    assert!(e.contains("wasi:http"), "{e}");
    // a module that is not a command: no _start
    let lib = d.path().join("kitaplık");
    std::fs::write(&lib, wasm_of(r#"(module (func (export "topla")))"#)).unwrap();
    let e = wasm::load(d.path(), &lib).err().unwrap();
    assert!(e.contains("_start"), "{e}");
    // the magic and nothing that reads
    let broken = d.path().join("bozuk");
    std::fs::write(&broken, b"\0asm\x01\0\0\0\x99").unwrap();
    let e = wasm::load(d.path(), &broken).err().unwrap();
    assert!(
        e.starts_with("not a WebAssembly module itero can read"),
        "{e}"
    );
}

/// A step of `file`, as the daemon gives it: args as environment variables
/// and on stdin, its memory in the workspace's .itero/memory/.
fn step(root: &Path, file: &Path, args: Value) -> StepRun {
    let mut input = serde_json::Map::new();
    input.insert("args".into(), args.clone());
    StepRun {
        file: file.to_path_buf(),
        root: root.to_path_buf(),
        workflow: "sipariş".into(),
        env: args
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.as_str().map_or(v.to_string(), str::to_string)))
            .collect(),
        input,
        memory: root.join(".itero/memory/sipariş"),
        waiting_since: None,
        quiet: 600,
        most: 86_400,
        memory_limit: wasm::MEMORY,
        now: String::new(),
    }
}

fn run(root: &Path, file: &Path, what: &str) -> Result<Outcome, Failure> {
    let loaded = wasm::load(root, file).unwrap();
    wasm::run::step(&loaded, &step(root, file, json!({ "what": what })), &|_| ())
}

#[test]
fn a_module_ends_as_a_process_would() {
    let d = tempfile::tempdir().unwrap();
    let f = action(d.path(), "eylem", &fixture("eylem.wasm"));
    assert_eq!(
        run(d.path(), &f, "çay"),
        Ok(Outcome::Done(json!({ "ok": "çay" })))
    );
    assert_eq!(
        run(d.path(), &f, "notyet"),
        Ok(Outcome::NotYet(json!({ "ödeme": "ödeme-1" })))
    );
    let e = run(d.path(), &f, "exit2");
    assert!(
        matches!(&e, Err(Failure::Error(w)) if w == "exit 2: disk dolu"),
        "{e:?}"
    );
    let e = run(d.path(), &f, "panic");
    assert!(
        matches!(&e, Err(Failure::Error(w))
            if w.starts_with("wasm trap: wasm `unreachable` instruction executed: ")
                && w.contains("ölçü taştı")),
        "{e:?}"
    );
}

#[test]
fn a_component_says_not_yet_through_iteros_step() {
    let d = tempfile::tempdir().unwrap();
    let f = action(d.path(), "bileşen", &fixture("bileşen.wasm"));
    assert_eq!(
        run(d.path(), &f, "iyi"),
        Ok(Outcome::Done(json!({ "ok": "bileşen" })))
    );
    // nothing after the call runs: "hiç" is not printed
    assert_eq!(
        run(d.path(), &f, "notyet"),
        Ok(Outcome::NotYet(json!({ "kalan": 3 })))
    );
    let e = run(d.path(), &f, "exit1");
    assert!(
        matches!(&e, Err(Failure::Error(w)) if w == "exit 1"),
        "{e:?}"
    );
}

#[test]
fn a_module_past_its_memory_ends_with_why() {
    let d = tempfile::tempdir().unwrap();
    let f = action(d.path(), "eylem", &fixture("eylem.wasm"));
    let loaded = wasm::load(d.path(), &f).unwrap();
    let mut s = step(d.path(), &f, json!({ "what": "hog" }));
    s.memory_limit = 64 << 20;
    let e = wasm::run::step(&loaded, &s, &|_| ());
    assert!(
        matches!(&e, Err(Failure::Error(w))
            if w.starts_with("over its memory limit (64MB)") && w.contains("48 MB")),
        "{e:?}"
    );
}

#[test]
fn a_module_reaches_its_memory_and_nothing_else() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join(".env"), "GİZLİ=şifre\n").unwrap();
    let f = action(d.path(), "eylem", &fixture("eylem.wasm"));
    let loaded = wasm::load(d.path(), &f).unwrap();
    let mut s = step(d.path(), &f, json!({ "what": "where" }));
    s.waiting_since = Some("2026-11-28T10:00:00Z".into());
    let out = wasm::run::step(&loaded, &s, &|_| ());
    let Ok(Outcome::Done(v)) = out else {
        panic!("{out:?}")
    };
    assert_eq!(v["what"], "where");
    assert_eq!(
        v["stdin"],
        json!({ "args": { "what": "where" } }).to_string()
    );
    assert_eq!(v["memory"], "/memory/sipariş");
    assert_eq!(v["wrote"], "bellek", "{v}");
    assert_eq!(
        std::fs::read_to_string(d.path().join(".itero/memory/sipariş")).unwrap(),
        "bellek"
    );
    assert_eq!(v["since"], "2026-11-28T10:00:00Z");
    assert_eq!(v["env_file"], "entity not found", "{v}");
    assert_eq!(v["net"], "refused");
    assert_eq!(v["argv"], "eylem");
}

#[test]
fn what_a_module_prints_on_stderr_is_its_progress() {
    let d = tempfile::tempdir().unwrap();
    let f = action(d.path(), "eylem", &fixture("eylem.wasm"));
    let loaded = wasm::load(d.path(), &f).unwrap();
    let said = std::sync::Mutex::new(vec![]);
    let told = |s: Option<&str>| {
        if let Some(s) = s {
            said.lock().unwrap().push(s.to_string())
        }
    };
    let out = wasm::run::step(
        &loaded,
        &step(d.path(), &f, json!({ "what": "say" })),
        &told,
    );
    assert_eq!(out, Ok(Outcome::Done(json!({ "ok": true }))));
    assert_eq!(
        said.lock().unwrap().last().map(String::as_str),
        Some("[2/2] bitti")
    );
}

#[test]
fn a_fresh_worker_runs_a_module_in_itself() {
    let d = tempfile::tempdir().unwrap();
    let f = action(d.path(), "eylem", &fixture("eylem.wasm"));
    let r = itero::engine::worker::run_step(&step(d.path(), &f, json!({ "what": "çay" })));
    assert_eq!(r, Ok(Outcome::Done(json!({ "ok": "çay" }))));
}

#[test]
fn copies_loading_one_module_at_once_all_load_it() {
    // a cold cache, as when a daemon starts its first copies together
    let d = tempfile::tempdir().unwrap();
    let f = action(d.path(), "eylem", &fixture("eylem.wasm"));
    let errors: Vec<String> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..8)
            .map(|_| s.spawn(|| wasm::load(d.path(), &f).err()))
            .collect();
        hs.into_iter().filter_map(|h| h.join().unwrap()).collect()
    });
    assert!(errors.is_empty(), "{errors:#?}");
}
