//! One step through a loaded module: its values in its environment, the
//! state on stdin, its memory folder and nothing else, its memory capped.
//! Stdout and stderr are pipes, read as a process's are
//! (`worker::read_telling`), and its end is read as a process's
//! (`worker::outcome_of`): a module's step ends as a process's would.
use super::{Loaded, NotYet, P1, P2};
use crate::engine::worker::{self, Failure, Outcome, StepRun};
use std::os::fd::OwnedFd;
use wasmtime::{Store, StoreLimits, StoreLimitsBuilder};
use wasmtime_wasi::cli::OutputFile;
use wasmtime_wasi::p2::pipe::MemoryInputPipe;
use wasmtime_wasi::{FsPerms, I32Exit, WasiCtx};

/// Where the module finds `.itero/memory/`.
const MEMORY_DIR: &str = "/memory";

/// Runs `r` in a new instance of `loaded`, calling `told` each time it
/// prints, as `worker::run_step_telling` does for a process.
pub fn step(
    loaded: &Loaded,
    r: &StepRun,
    told: &(dyn Fn(Option<&str>) + Sync),
) -> Result<Outcome, Failure> {
    let dir = r
        .memory
        .parent()
        .ok_or_else(|| Failure::Error("the step has no memory folder".into()))?;
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    let pipe = || std::io::pipe().map_err(|e| format!("cannot make a pipe: {e}"));
    let (out, out_end) = pipe()?;
    let (err, err_end) = pipe()?;
    let mut b = WasiCtx::builder();
    b.stdin(MemoryInputPipe::new(format!(
        "{}\n",
        serde_json::Value::Object(r.input.clone())
    )))
    .stdout(OutputFile::new(std::fs::File::from(OwnedFd::from(out_end))))
    .stderr(OutputFile::new(std::fs::File::from(OwnedFd::from(err_end))))
    .arg(
        r.file
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("action"),
    );
    for (k, v) in &r.env {
        b.env(k, v);
    }
    let memory_file = r
        .memory
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    b.env("ITERO_MEMORY", format!("{MEMORY_DIR}/{memory_file}"));
    if let Some(since) = &r.waiting_since {
        b.env("ITERO_WAITING_SINCE", since);
    }
    b.preopened_dir(dir, MEMORY_DIR, FsPerms::ReadWrite)
        .map_err(|e| format!("cannot give it {}: {}", dir.display(), e.root_cause()))?;
    let limits = || -> StoreLimits {
        StoreLimitsBuilder::new()
            .memory_size(usize::try_from(r.memory_limit).unwrap_or(usize::MAX))
            .trap_on_grow_failure(true)
            .build()
    };
    let engine = super::engine();
    let on_stderr = worker::stderr_telling(told);
    // the module runs here while two threads read its pipes; its store, the
    // pipes' other ends with it, goes at the end of its arm, before they
    // are joined
    let (ended, stdout, stderr) = std::thread::scope(|s| {
        let o = s.spawn(|| worker::read_telling(Some(out), &|_| told(None)));
        let e = s.spawn(|| worker::read_telling(Some(err), &on_stderr));
        let ended: wasmtime::Result<i32> = match loaded {
            Loaded::Module(pre) => {
                let mut store = Store::new(
                    engine,
                    P1 {
                        ctx: b.build_p1(),
                        limits: limits(),
                    },
                );
                store.limiter(|s| &mut s.limits);
                (|| {
                    let i = pre.instantiate(&mut store)?;
                    let start = i.get_typed_func::<(), ()>(&mut store, "_start")?;
                    start.call(&mut store, ()).map(|()| 0)
                })()
            }
            Loaded::Component(pre) => {
                let mut store = Store::new(
                    engine,
                    P2 {
                        ctx: b.build(),
                        table: Default::default(),
                        limits: limits(),
                    },
                );
                store.limiter(|s| &mut s.limits);
                (|| {
                    let c = pre.instantiate(&mut store)?;
                    Ok(match c.wasi_cli_run().call_run(&mut store)? {
                        Ok(()) => 0,
                        Err(()) => 1,
                    })
                })()
            }
        };
        // what build left in it holds no pipe end, but nothing may
        drop(b);
        let read = |h: std::thread::ScopedJoinHandle<std::io::Result<Vec<u8>>>| {
            h.join().ok().and_then(Result::ok).unwrap_or_default()
        };
        (ended, read(o), read(e))
    });
    let code = match ended {
        Ok(code) => code,
        Err(e) if e.downcast_ref::<NotYet>().is_some() => worker::NOT_YET,
        Err(e) => match e.downcast_ref::<I32Exit>() {
            Some(x) => x.0,
            None => {
                let root = e.root_cause().to_string();
                let why = if root.starts_with("forcing trap when growing memory") {
                    format!(
                        "over its memory limit ({}): {root}",
                        crate::workspace::size_text(r.memory_limit)
                    )
                } else {
                    root
                };
                return Err(Failure::Error(worker::trap_why(&why, &stderr)));
            }
        },
    };
    worker::outcome_of(Some(code), "", &stdout, &stderr)
}
