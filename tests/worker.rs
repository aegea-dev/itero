//! The worker: one action file per step.

#[cfg(unix)]
mod steps {
    use itero::engine::worker::{self, Failure, Outcome, StepRun};
    use serde_json::{Value, json};
    use std::path::{Path, PathBuf};

    /// An executable shell action in `dir`, written by a child. These
    /// tests run steps side by side in this process: a step's child forked
    /// while this process has another's action open to write holds it until
    /// its exec, and on Linux running that action then is "Text file busy".
    fn action(dir: &Path, name: &str, body: &str) -> PathBuf {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let f = dir.join(name);
        let mut sh = Command::new("sh")
            .args(["-c", r#"cat > "$1" && chmod 755 "$1""#, "sh"])
            .arg(&f)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let script = format!("#!/bin/sh\n{body}\n");
        let mut stdin = sh.stdin.take().unwrap();
        stdin.write_all(script.as_bytes()).unwrap();
        drop(stdin);
        assert!(sh.wait().unwrap().success());
        f
    }

    fn step(dir: &Path, file: PathBuf, env: &[(&str, &str)], input: Value) -> StepRun {
        StepRun {
            file,
            root: dir.to_path_buf(),
            workflow: "deneme".into(),
            env: env
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            input: input.as_object().cloned().unwrap_or_default(),
            memory: dir.join(".itero/memory/sipariş"),
            waiting_since: None,
            quiet: 10,
            most: 10,
            memory_limit: itero::engine::wasm::MEMORY,
            now: String::new(),
        }
    }

    fn done(o: Result<Outcome, Failure>) -> Value {
        match o {
            Ok(Outcome::Done(m)) => m,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_action_reads_its_args_as_variables_and_on_stdin_and_prints_json() {
        let d = tempfile::tempdir().unwrap();
        let f = action(
            d.path(),
            "selam",
            r#"read -r input
printf '{"host": "%s", "input": %s, "where": "%s"}' "$host" "$input" "$(pwd)""#,
        );
        let out = done(worker::run_step(&step(
            d.path(),
            f,
            &[("host", "posta.örnek.test")],
            json!({"args": {"host": "posta.örnek.test", "sipariş": 43}}),
        )));
        assert_eq!(out["host"], "posta.örnek.test");
        assert_eq!(
            out["input"],
            json!({"args": {"host": "posta.örnek.test", "sipariş": 43}})
        );
        let here = std::fs::canonicalize(d.path()).unwrap();
        assert_eq!(out["where"], here.display().to_string());
    }

    #[test]
    fn what_it_printed_is_its_output_json_when_it_is_json_else_the_text() {
        let d = tempfile::tempdir().unwrap();
        for (name, body, output) in [
            ("sessiz", "exit 0", json!("")),
            ("sayı", "echo 524", json!(524)),
            ("tırnak", r#"echo '"524"'"#, json!("524")),
            ("evet", "echo true", json!(true)),
            ("liste", "echo '[1, 2]'", json!([1, 2])),
            ("nesne", r#"echo '{"sayı": 3}'"#, json!({"sayı": 3})),
            ("yazı", "printf '  çay hazır\n\n'", json!("çay hazır")),
            ("satırlar", "printf 'bir\niki\n'", json!("bir\niki")),
        ] {
            let f = action(d.path(), name, body);
            assert_eq!(
                done(worker::run_step(&step(d.path(), f, &[], json!({})))),
                output,
                "{name}"
            );
        }
    }

    #[test]
    fn exit_75_is_not_yet_and_keeps_what_it_printed() {
        let d = tempfile::tempdir().unwrap();
        let f = action(d.path(), "ödeme", r#"echo '{"ref": "ödeme-1"}'; exit 75"#);
        match worker::run_step(&step(d.path(), f, &[], json!({}))) {
            Ok(Outcome::NotYet(v)) => assert_eq!(v, json!({"ref": "ödeme-1"})),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn another_exit_is_an_error_with_the_end_of_stderr() {
        let d = tempfile::tempdir().unwrap();
        let f = action(d.path(), "bozuk", "echo 'bağlantı yok' >&2; exit 3");
        match worker::run_step(&step(d.path(), f, &[], json!({}))) {
            Err(Failure::Error(why)) => assert_eq!(why, "exit 3: bağlantı yok"),
            other => panic!("{other:?}"),
        }
        let missing = d.path().join("yok");
        let e = worker::run_step(&step(d.path(), missing, &[], json!({}))).unwrap_err();
        assert!(e.to_string().contains("cannot run"), "{e}");
    }

    #[test]
    fn memory_is_kept_between_runs_and_waiting_since_is_given() {
        let d = tempfile::tempdir().unwrap();
        let f = action(
            d.path(),
            "sayaç",
            r#"n=$(cat "$ITERO_MEMORY" 2>/dev/null || echo 0)
n=$((n + 1)); echo "$n" > "$ITERO_MEMORY"
printf '{"n": %s, "since": "%s"}' "$n" "$ITERO_WAITING_SINCE""#,
        );
        let s = step(d.path(), f, &[], json!({}));
        assert_eq!(done(worker::run_step(&s))["n"], 1);
        let mut again = s.clone();
        again.waiting_since = Some("2026-10-21T10:00:00Z".into());
        let out = done(worker::run_step(&again));
        assert_eq!(out["n"], 2);
        assert_eq!(out["since"], "2026-10-21T10:00:00Z");
    }

    #[test]
    fn each_line_an_action_prints_on_stderr_is_told_as_it_comes() {
        let d = tempfile::tempdir().unwrap();
        // lines in one write, then a line in two writes
        let f = action(
            d.path(),
            "uzun",
            "echo 'adım 1' >&2; sleep 0.2; printf 'adım 2\\nadım 3\\n' >&2; sleep 0.2; \
             printf 'adı' >&2; sleep 0.2; printf 'm 4\\n' >&2; sleep 0.2; echo bitti",
        );
        let told = std::sync::Mutex::new(vec![]);
        let out = worker::run_step_telling(&step(d.path(), f, &[], json!({})), &|line| {
            if let Some(l) = line {
                told.lock().unwrap().push(l.to_string());
            }
        });
        assert_eq!(done(out), "bitti");
        // the pipe hands over what was written in reads of any size: a
        // piece's last whole line is told, so "adım 2" is told only when it
        // came apart from "adım 3"; never a piece of a line
        let told = told.into_inner().unwrap();
        let printed = ["adım 1", "adım 2", "adım 3", "adım 4"];
        let order: Vec<usize> = told
            .iter()
            .map(|l| {
                printed
                    .iter()
                    .position(|p| p == l)
                    .unwrap_or_else(|| panic!("never printed: {l:?} in {told:?}"))
            })
            .collect();
        assert!(order.windows(2).all(|w| w[0] < w[1]), "{told:?}");
        for must in ["adım 1", "adım 3", "adım 4"] {
            assert!(told.iter().any(|l| l == must), "{must}: {told:?}");
        }
    }

    #[test]
    fn a_long_line_on_stderr_is_told_cut_to_200_characters() {
        let d = tempfile::tempdir().unwrap();
        let f = action(
            d.path(),
            "uzun",
            "printf 'ğ%.0s' $(seq 300) >&2; echo >&2; echo bitti",
        );
        let told = std::sync::Mutex::new(vec![]);
        let out = worker::run_step_telling(&step(d.path(), f, &[], json!({})), &|line| {
            if let Some(l) = line {
                told.lock().unwrap().push(l.to_string());
            }
        });
        assert_eq!(done(out), "bitti");
        assert_eq!(*told.lock().unwrap(), ["ğ".repeat(200)]);
    }

    /// `itero worker` ends as soon as its action has: nothing it runs
    /// beside it waits on a clock (a thread that looked every 50 ms made
    /// every step take 50 ms at least).
    #[test]
    fn the_worker_ends_as_soon_as_its_action_does() {
        use std::io::Write;
        use std::process::{Command, Stdio};
        use std::time::{Duration, Instant};
        let d = tempfile::tempdir().unwrap();
        let f = action(
            d.path(),
            "hızlı",
            "cat > /dev/null; echo '{\"tamam\": true}'",
        );
        let input = serde_json::to_string(&step(d.path(), f, &[], json!({"args": {}}))).unwrap();
        let mut took: Vec<Duration> = (0..7)
            .map(|_| {
                let began = Instant::now();
                let mut c = Command::new(env!("CARGO_BIN_EXE_itero"))
                    .arg("worker")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .spawn()
                    .unwrap();
                c.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
                let out = c.wait_with_output().unwrap();
                assert!(out.status.success());
                assert!(String::from_utf8_lossy(&out.stdout).contains("tamam"));
                began.elapsed()
            })
            .collect();
        took.sort();
        // a worker and a shell start in a few ms; room for a busy machine
        assert!(took[3] < Duration::from_millis(40), "{took:?}");
    }
}
