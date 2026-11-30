//! WebAssembly actions: a wasip1 module or a component of itero's world
//! (`wit/world.wit`), run through wasmtime in a warm copy's worker or a
//! fresh one. Here: what is one, compiling it once into `.itero/wasm/`, and
//! the load `ws check`, the copy and the worker share, so what one refuses
//! the others refuse.
pub mod build;
pub mod run;

use sha2::Digest;
use std::path::Path;
use std::sync::OnceLock;
use wasmtime::component::{Component, ResourceTable};
use wasmtime::{Engine, Module, StoreLimits};
use wasmtime_wasi::p2::bindings::sync::CommandPre;
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView, p1::WasiP1Ctx};

/// What `warm` on a module's step is told, by `ws check` and the daemon.
pub const WARM: &str = "warm: a WebAssembly action is always kept loaded: drop warm";

/// The memory a module may take when neither its step nor the workspace
/// says (`limits.memory`).
pub const MEMORY: u64 = 512 << 20;

/// `MEMORY`, for serde: a step written without `memory_limit`.
pub fn memory_default() -> u64 {
    MEMORY
}

/// itero's world and the WASI files it includes, as a component's build is
/// given them: (path under `wit/`, text).
pub const WIT: &[(&str, &str)] = &[
    ("world.wit", include_str!("wit/world.wit")),
    ("deps/cli.wit", include_str!("wit/deps/cli.wit")),
    ("deps/clocks.wit", include_str!("wit/deps/clocks.wit")),
    (
        "deps/filesystem.wit",
        include_str!("wit/deps/filesystem.wit"),
    ),
    ("deps/io.wit", include_str!("wit/deps/io.wit")),
    ("deps/random.wit", include_str!("wit/deps/random.wit")),
    ("deps/sockets.wit", include_str!("wit/deps/sockets.wit")),
];

/// The interface of itero's world a component calls.
const STEP: &str = "itero:action/step@0.1.0";

/// A sum as text: two hex digits a byte.
pub(crate) fn hex(sum: &[u8]) -> String {
    sum.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether `file` is WebAssembly: its first four bytes are `\0asm`.
pub fn is_module(file: &Path) -> bool {
    let mut head = [0u8; 4];
    std::fs::File::open(file)
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head))
        .is_ok()
        && &head == b"\0asm"
}

/// A component's preamble: its layer is 1, a module's 0.
fn is_component(bytes: &[u8]) -> bool {
    bytes.get(4..8) == Some(&[0x0d, 0x00, 0x01, 0x00])
}

/// The one engine: `ws check`, the build and the copies compile alike, so
/// one's cache file is the others'.
pub fn engine() -> &'static Engine {
    static ENGINE: OnceLock<Engine> = OnceLock::new();
    ENGINE.get_or_init(Engine::default)
}

/// A wasip1 module's store.
pub struct P1 {
    pub ctx: WasiP1Ctx,
    pub limits: StoreLimits,
}

/// A component's store.
pub struct P2 {
    pub ctx: WasiCtx,
    pub table: ResourceTable,
    pub limits: StoreLimits,
}

impl WasiView for P2 {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.ctx,
            table: &mut self.table,
        }
    }
}

/// A module loaded, its imports given: an instance a step from it.
pub enum Loaded {
    Module(wasmtime::InstancePre<P1>),
    Component(CommandPre<P2>),
}

/// A component called itero's `not-yet`: its run ends there, not yet.
#[derive(Debug)]
pub struct NotYet;

impl std::fmt::Display for NotYet {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("not yet")
    }
}

impl std::error::Error for NotYet {}

/// What compiling gave: a module or a component.
enum Compiled {
    Module(Module),
    Component(Component),
}

/// `file` compiled, from `.itero/wasm/` when it was before, its imports
/// given: what a copy runs, and what `ws check` refuses when it cannot.
pub fn load(root: &Path, file: &Path) -> Result<Loaded, String> {
    load_telling(root, file).map(|(loaded, _)| loaded)
}

/// `load`, and whether this call compiled it: compiling leaves hundreds of
/// MB in the process (a JavaScript or Python component's 540 MB on a Mac),
/// so a warm copy that did ends after its step.
pub fn load_telling(root: &Path, file: &Path) -> Result<(Loaded, bool), String> {
    let bytes = std::fs::read(file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
    let unreadable = |e: wasmtime::Error| {
        format!(
            "not a WebAssembly module itero can read: {}",
            e.root_cause()
        )
    };
    let name = file
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("action");
    let dir = root.join(".itero").join("wasm");
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    let cache = dir.join(format!("{name}.cwasm"));
    let sum_file = dir.join(format!("{name}.sha256"));
    let sum = hex(&sha2::Sha256::digest(&bytes));
    let component = is_component(&bytes);
    let e = engine();
    let mapped = |path: &Path| -> wasmtime::Result<Compiled> {
        // SAFETY: the file is itero's own, written below by this engine's
        // precompile; wasmtime refuses one of another version or settings
        Ok(if component {
            Compiled::Component(unsafe { Component::deserialize_file(e, path)? })
        } else {
            Compiled::Module(unsafe { Module::deserialize_file(e, path)? })
        })
    };
    // one copy compiles while the others wait, then map what it wrote: a
    // daemon starts its first copies of an action together
    let lock_file = dir.join(format!("{name}.lock"));
    let lock = std::fs::File::create(&lock_file)
        .and_then(|f| f.lock().map(|()| f))
        .map_err(|e| format!("cannot lock {}: {e}", lock_file.display()))?;
    let kept = std::fs::read_to_string(&sum_file).is_ok_and(|s| s.trim() == sum);
    let mut fresh = false;
    let compiled = match kept.then(|| mapped(&cache)) {
        Some(Ok(c)) => c,
        // never compiled, changed, or refused: compiled now
        _ => {
            let code = if component {
                e.precompile_component(&bytes)
            } else {
                e.precompile_module(&bytes)
            }
            .map_err(unreadable)?;
            // through a temporary file of its own and a rename: a copy
            // mapping the old one keeps it whole
            let tmp = dir.join(format!("{name}.cwasm.{}", std::process::id()));
            std::fs::write(&tmp, code)
                .and_then(|()| std::fs::rename(&tmp, &cache))
                .map_err(|e| format!("cannot write {}: {e}", cache.display()))?;
            std::fs::write(&sum_file, &sum)
                .map_err(|e| format!("cannot write {}: {e}", sum_file.display()))?;
            fresh = true;
            mapped(&cache).map_err(unreadable)?
        }
    };
    drop(lock);
    let refused = |e: wasmtime::Error| format!("itero cannot run it: {}", e.root_cause());
    match compiled {
        Compiled::Module(m) => {
            if m.get_export("_start").is_none() {
                return Err(
                    "itero cannot run it: a module itero runs is a command, with a _start; this one has none"
                        .into(),
                );
            }
            let mut l = wasmtime::Linker::<P1>::new(e);
            wasmtime_wasi::p1::add_to_linker_sync(&mut l, |s: &mut P1| &mut s.ctx)
                .map_err(refused)?;
            Ok((
                Loaded::Module(l.instantiate_pre(&m).map_err(refused)?),
                fresh,
            ))
        }
        Compiled::Component(c) => {
            let mut l = wasmtime::component::Linker::<P2>::new(e);
            wasmtime_wasi::p2::add_to_linker_sync(&mut l).map_err(refused)?;
            l.instance(STEP)
                .and_then(|mut i| {
                    i.func_wrap("not-yet", |_, (): ()| -> wasmtime::Result<()> {
                        Err(wasmtime::Error::new(NotYet))
                    })
                })
                .map_err(refused)?;
            let pre = l.instantiate_pre(&c).map_err(refused)?;
            Ok((
                Loaded::Component(CommandPre::new(pre).map_err(refused)?),
                fresh,
            ))
        }
    }
}
