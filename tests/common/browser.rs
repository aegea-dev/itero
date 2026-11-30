//! A `#browser` step run as the worker runs it, on a tab of a test's
//! Chrome, in a workspace of its own (its log is read by some tests).
#![allow(dead_code)]
use itero::browser::cdp;
use itero::engine::worker::{self, Outcome, StepRun};
use serde_json::{Map, Value};
use std::path::PathBuf;

pub struct Tab {
    pub ws: String,
    pub root: tempfile::TempDir,
}

pub fn tab(port: u16) -> Tab {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("itero.config.json"), "{}").unwrap();
    Tab {
        ws: cdp::new_window(port, "about:blank").unwrap().ws,
        root,
    }
}

/// The step in a headless Chrome.
pub fn step(t: &Tab, args: Value) -> Result<Value, String> {
    step_as(t, "headless", args, &|_| ())
}

/// The step as if its Chrome were in `mode`, what it says given to
/// `told`.
pub fn step_as(
    t: &Tab,
    mode: &str,
    args: Value,
    told: &(dyn Fn(Option<&str>) + Sync),
) -> Result<Value, String> {
    let mut input = Map::new();
    input.insert("args".into(), args);
    let r = StepRun {
        file: PathBuf::from(worker::BROWSER),
        root: t.root.path().to_path_buf(),
        workflow: "tarayıcı".into(),
        env: [
            ("ITERO_BROWSER_TAB", t.ws.as_str()),
            ("ITERO_BROWSER_MODE", mode),
            ("ITERO_BROWSER_RUN", "koşu"),
            ("ITERO_BROWSER_STEP", "2"),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect(),
        input,
        memory: t.root.path().join("hafıza"),
        waiting_since: None,
        quiet: 60,
        most: 60,
        memory_limit: itero::engine::wasm::MEMORY,
        now: String::new(),
    };
    match worker::run_step_telling(&r, told) {
        Ok(Outcome::Done(v)) => Ok(v),
        Ok(other) => panic!("{other:?}"),
        Err(e) => Err(e.to_string()),
    }
}

/// The workspace's log lines of `event`.
pub fn logged(t: &Tab, event: &str) -> Vec<Value> {
    let text = std::fs::read_to_string(t.root.path().join(".itero/itero.log")).unwrap_or_default();
    text.lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|l| l["event"] == event)
        .collect()
}

/// Until `ok`, for 30 seconds at most.
fn wait_until(what: &str, mut ok: impl FnMut() -> bool) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !ok() {
        assert!(std::time::Instant::now() < end, "never: {what}");
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// The watched page, from a connection of the test's own, once it has
/// loaded and the watcher has had a moment to look.
pub fn watched(state: &std::path::Path, path: &str) -> itero::browser::cdp::Cdp {
    let active = state.join("itero/browser/headless/DevToolsActivePort");
    // Chrome makes the file, then writes its port in it
    let mut port = String::new();
    wait_until("Chrome said its port", || {
        let text = std::fs::read_to_string(&active).unwrap_or_default();
        port = text.lines().next().unwrap_or_default().trim().to_string();
        port.parse::<u16>().is_ok()
    });
    let mut ws = String::new();
    wait_until("the page opened", || {
        let list: Value = itero::net::client(std::time::Duration::from_secs(10))
            .unwrap()
            .get(format!("http://127.0.0.1:{port}/json/list"))
            .send()
            .and_then(|r| r.json())
            .unwrap_or(serde_json::json!([]));
        ws = list
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["url"].as_str().unwrap_or_default().ends_with(path))
            .map(|t| t["webSocketDebuggerUrl"].as_str().unwrap().to_string())
            .unwrap_or_default();
        !ws.is_empty()
    });
    let mut c = itero::browser::cdp::Cdp::connect(&ws, std::time::Duration::from_secs(10)).unwrap();
    wait_until("the page loaded", || {
        c.eval("document.readyState").unwrap_or_default() == "complete"
    });
    std::thread::sleep(std::time::Duration::from_millis(1500));
    c
}
