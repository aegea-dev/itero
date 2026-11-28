//! WebAssembly actions: what one is, loaded once through .itero/wasm/, and
//! refused with why when itero cannot run it.
#![cfg(unix)]
use itero::engine::wasm;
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
