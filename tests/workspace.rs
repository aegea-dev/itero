//! The workspace: itero.config.json, and the workflows, actions and connectors
//! in its folders.
use itero::workspace;
use std::path::Path;

fn write(root: &Path, rel: &str, text: &str) {
    let f = root.join(rel);
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(f, text).unwrap();
}

#[test]
fn defaults_are_one_workflows_and_one_actions_folder_and_no_port() {
    let d = tempfile::tempdir().unwrap();
    write(d.path(), "itero.config.json", "{}");
    let ws = workspace::find(d.path()).unwrap();
    // the OS gives one when the daemon starts, kept in .itero/port
    assert_eq!(ws.port, None);
    assert_eq!(ws.daemon_port(), None);
    std::fs::create_dir_all(d.path().join(".itero")).unwrap();
    std::fs::write(d.path().join(".itero/port"), "50123\n").unwrap();
    assert_eq!(ws.daemon_port(), Some(50123));
    assert_eq!(ws.workflows, [d.path().join("workflows")]);
    assert_eq!(ws.actions, [d.path().join("actions")]);
}

#[test]
fn a_workspace_without_its_folders_has_no_workflows_and_its_daemon_idles() {
    let d = tempfile::tempdir().unwrap();
    write(d.path(), "itero.config.json", "{}");
    let ws = workspace::find(d.path()).unwrap();
    let names: Vec<String> = ws.flows().unwrap().into_iter().map(|(n, _)| n).collect();
    assert_eq!(
        names,
        ["keep", "load", "load-record", "logs", "models"],
        "only the built-in ones"
    );
    assert!(ws.connector_files().unwrap().is_empty());
    let exe = Path::new(env!("CARGO_BIN_EXE_itero"));
    let pass = itero::engine::daemon::run_once(&ws, chrono::Utc::now(), exe).unwrap();
    assert_eq!(pass, itero::engine::daemon::Pass::default());
}

#[test]
fn no_manifest_is_an_error_saying_how_to_make_one() {
    let d = tempfile::tempdir().unwrap();
    let e = workspace::find(d.path()).unwrap_err().to_string();
    assert!(e.contains("itero.config.json"), "{e}");
    // an itero.toml from before is named, with where it goes
    write(d.path(), "itero.toml", "port = 8787\n");
    let e = workspace::find(d.path()).unwrap_err().to_string();
    assert!(
        e.contains("itero.toml") && e.contains("itero.config.json"),
        "{e}"
    );
}

#[test]
fn the_manifest_says_how_it_runs_and_what_it_is() {
    let d = tempfile::tempdir().unwrap();
    write(
        d.path(),
        "itero.config.json",
        r#"{
          "name": "ev-isleri",
          "version": "0.1.0",
          "description": "Posta ve siparişler",
          "metadata": { "kapı": 1 },
          "port": 8799,
          "folders": { "workflows": ["iş akışları"], "actions": ["eylemler", "~/ortak"], "connectors": ["kaynaklar"] }
        }"#,
    );
    let ws = workspace::find(d.path()).unwrap();
    assert_eq!(ws.port, Some(8799));
    assert_eq!(ws.daemon_port(), Some(8799));
    assert_eq!(ws.workflows, [d.path().join("iş akışları")]);
    assert_eq!(ws.actions[0], d.path().join("eylemler"));
    assert!(ws.actions[1].ends_with("ortak"));
    assert_eq!(ws.connectors, [d.path().join("kaynaklar")]);
    // what it is, a person's own keys in metadata; how it runs is not among them
    assert_eq!(ws.meta["name"], "ev-isleri");
    assert_eq!(ws.meta["version"], "0.1.0");
    assert_eq!(ws.meta["metadata"]["kapı"], 1);
    assert!(!ws.meta.contains_key("port") && !ws.meta.contains_key("folders"));
}

fn executable(root: &Path, rel: &str, text: &str) {
    use std::os::unix::fs::PermissionsExt;
    write(root, rel, text);
    std::fs::set_permissions(root.join(rel), std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn simple(d: &Path) -> workspace::Workspace {
    write(d, "itero.config.json", "{}");
    workspace::find(d).unwrap()
}

#[test]
fn workflows_are_named_after_their_files() {
    let d = tempfile::tempdir().unwrap();
    let ws = simple(d.path());
    write(
        d.path(),
        "workflows/posta-uyarısı.json",
        r##"{ "on": [{ "event": "mail.received" }], "steps": ["#notify"] }"##,
    );
    write(
        d.path(),
        "workflows/sipariş.json",
        r##"{ "steps": ["#ship"] }"##,
    );
    let flows = ws.flows().unwrap();
    let names: Vec<&str> = flows.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "keep",
            "load",
            "load-record",
            "logs",
            "models",
            "posta-uyarısı",
            "sipariş"
        ]
    );
    write(d.path(), "workflows/bozuk.json", r##"{ "steps": [] }"##);
    let e = format!("{:#}", ws.flows().unwrap_err());
    assert!(e.contains("steps is empty (workflows/bozuk/steps)"), "{e}");
}

#[test]
fn an_action_is_its_latest_version_unless_pinned() {
    #[cfg(unix)]
    {
        let d = tempfile::tempdir().unwrap();
        let ws = simple(d.path());
        executable(d.path(), "actions/notify@0.2", "#!/bin/sh\n");
        executable(d.path(), "actions/notify@0.10", "#!/bin/sh\n");
        executable(d.path(), "actions/kargola", "#!/bin/sh\n");
        let file = |n: &str, v: Option<&str>| {
            ws.action_file(n, v)
                .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        };
        assert_eq!(file("notify", None).unwrap(), "notify@0.10");
        assert_eq!(file("notify", Some("0.2")).unwrap(), "notify@0.2");
        assert_eq!(file("kargola", None).unwrap(), "kargola");
        let e = format!("{:#}", file("notify", Some("0.3")).unwrap_err());
        assert!(e.contains("notify@0.3"), "{e}");
        let e = format!("{:#}", file("yok", None).unwrap_err());
        assert!(e.contains("no action yok"), "{e}");
        write(d.path(), "actions/çalışmaz", "#!/bin/sh\n");
        let e = format!("{:#}", file("çalışmaz", None).unwrap_err());
        assert!(e.contains("not executable"), "{e}");
    }
}

#[test]
fn a_connector_sends_messages_of_its_file_name() {
    #[cfg(unix)]
    {
        let d = tempfile::tempdir().unwrap();
        let ws = simple(d.path());
        executable(d.path(), "connectors/mail.received", "#!/bin/sh\n");
        let s = ws.connector_files().unwrap();
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].0, "mail.received");
        executable(d.path(), "connectors/posta", "#!/bin/sh\n");
        let e = format!("{:#}", ws.connector_files().unwrap_err());
        assert!(e.contains("posta") && e.contains("message type"), "{e}");
    }
}

#[test]
fn an_action_entry_holds_no_args() {
    let d = tempfile::tempdir().unwrap();
    let ws = simple(d.path());
    write(
        d.path(),
        "itero.config.json",
        r##"{ "action": {
              "kargola": { "description": "Kargoya verir", "args": { "firma": "PTT Kargo" } },
              "sade": { "description": "Args yok" } } }"##,
    );
    let _ = ws;
    let ps = refused(d.path());
    assert!(
        ps.iter().any(|(place, m)| place == "action.kargola"
            && m == "args are gone: an action's args are written in the step that runs it"),
        "{ps:?}"
    );
    assert!(
        !ps.iter()
            .any(|(place, m)| place == "action.sade" && m.contains("gone")),
        "{ps:?}"
    );
}

/// What `find` refuses in the workspace at `d`: each problem's place in
/// itero.config.json and its message.
fn refused(d: &Path) -> Vec<(String, String)> {
    let e = workspace::find(d).map(|_| ()).unwrap_err();
    let bad = workspace::BadConfig::of(&e).unwrap_or_else(|| panic!("not the config's: {e:#}"));
    assert!(
        bad.problems
            .iter()
            .all(|p| p.file.as_deref() == Some("itero.config.json")),
        "{:?}",
        bad.problems
    );
    bad.problems
        .iter()
        .map(|p| (p.place.clone(), p.message.clone()))
        .collect()
}

#[test]
fn a_connectors_entry_holds_no_args() {
    let d = tempfile::tempdir().unwrap();
    simple(d.path());
    write(
        d.path(),
        "itero.config.json",
        r#"{ "connector": {
              "posta.geldi": { "args": { "user": "ayşe@örnek.test" } },
              "sade.olay": { "description": "Args yok" } } }"#,
    );
    let ps = refused(d.path());
    assert!(
        ps.iter().any(|(place, m)| place == "connector.posta.geldi"
            && m.starts_with("args are gone")
            && m.contains(r#"{ "event": "posta.geldi", "args": {...} }"#)),
        "{ps:?}"
    );
    assert!(
        !ps.iter()
            .any(|(place, m)| place == "connector.sade.olay" && m.contains("gone")),
        "{ps:?}"
    );
}

#[test]
fn meta_is_free_and_limits_have_defaults() {
    let d = tempfile::tempdir().unwrap();
    let ws = simple(d.path());
    assert!(ws.meta.is_empty());
    let l = &ws.limits;
    assert_eq!((l.workflows, l.runs, l.steps, l.logs), (100, 1000, 64, 3));
    assert_eq!((l.space, l.log), (1 << 30, 10 << 20));
    assert_eq!(l.keep, std::time::Duration::from_secs(86_400));
    assert_eq!(l.quiet, std::time::Duration::from_secs(600));
    assert_eq!(l.most, std::time::Duration::from_secs(86_400));
    assert_eq!(l.history, std::time::Duration::from_secs(30 * 86_400));
    assert_eq!(l.memory, 512 << 20);
    write(
        d.path(),
        "itero.config.json",
        r#"{ "description": "Ev: posta ve siparişler", "tags": ["ev", "küçük"], "metadata": { "sahibi": "ayşe" },
             "limits": { "runs": 5, "space": "500MB", "keep": "2h", "log": "64KB", "quiet": "30m", "most": "6h", "history": "7d", "memory": "1GB" } }"#,
    );
    let ws = workspace::find(d.path()).unwrap();
    assert_eq!(ws.meta["metadata"]["sahibi"], "ayşe");
    assert_eq!(ws.meta["tags"], serde_json::json!(["ev", "küçük"]));
    assert_eq!(ws.limits.runs, 5);
    assert_eq!(ws.limits.workflows, 100);
    assert_eq!(ws.limits.space, 500 << 20);
    assert_eq!(ws.limits.log, 64 << 10);
    assert_eq!(ws.limits.keep, std::time::Duration::from_secs(7200));
    assert_eq!(ws.limits.quiet, std::time::Duration::from_secs(1800));
    assert_eq!(ws.limits.most, std::time::Duration::from_secs(6 * 3600));
    assert_eq!(
        ws.limits.history,
        std::time::Duration::from_secs(7 * 86_400)
    );
    assert_eq!(ws.limits.memory, 1 << 30);
}

#[test]
fn an_actions_entry_limits_are_gone_and_say_where_to_write_them() {
    let d = tempfile::tempdir().unwrap();
    write(
        d.path(),
        "itero.config.json",
        r#"{ "action": { "uzun-iş": { "limits": { "quiet": "2h" } }, "kısa": {} } }"#,
    );
    let ps = refused(d.path());
    assert!(
        ps.iter().any(|(place, m)| place == "action.uzun-iş"
            && m == r##"limits are gone: write them on the steps that run it: { "#uzun-iş": { "limits": { "quiet": "1h" } } }"##),
        "{ps:?}"
    );
    assert!(
        !ps.iter()
            .any(|(_, m)| m.contains("gone") && !m.contains("uzun-iş")),
        "{ps:?}"
    );
}

#[test]
fn limit_mistakes_are_named() {
    // each as find refuses it: its place in the config and what it says
    for (manifest, place, says) in [
        (
            r#"{"limits": {"koşu": 5}}"#,
            "limits",
            r#""koşu" is not a key"#,
        ),
        (
            r#"{"limits": {"space": "çok"}}"#,
            "limits.space",
            r#"a size like 10MB or 1GB, not "çok""#,
        ),
        (
            r#"{"limits": {"keep": "bir gün"}}"#,
            "limits.keep",
            r#"a duration like 30m or 1d, not "bir gün""#,
        ),
        (
            r#"{"limits": {"steps": 0}}"#,
            "limits.steps",
            "at least 1, not 0",
        ),
        (
            r#"{"limits": {"quiet": "sessiz"}}"#,
            "limits.quiet",
            r#"a duration like 30m or 1d, not "sessiz""#,
        ),
        (
            r#"{"limits": {"most": "0s"}}"#,
            "limits.most",
            r#"at least 1s, not "0s""#,
        ),
        (
            r#"{"limits": {"memory": "çok"}}"#,
            "limits.memory",
            r#"a size like 10MB or 1GB, not "çok""#,
        ),
        (
            r#"{"id": "01a0"}"#,
            "",
            "id is given by itero and cannot be set",
        ),
        (
            r#"{"port": "sekiz"}"#,
            "port",
            r#"a number from 1 to 65535, not "sekiz""#,
        ),
        (
            r#"{"folders": {"eylemler": ["x"]}}"#,
            "folders",
            r#""eylemler" is not a key"#,
        ),
        (r#"["ş"]"#, "", r#"an object, not ["ş"]"#),
        ("{ bozuk", "", "not JSON: "),
    ] {
        let d = tempfile::tempdir().unwrap();
        write(d.path(), "itero.config.json", manifest);
        let ps = refused(d.path());
        assert!(
            ps.iter().any(|(p, m)| p == place && m.starts_with(says)),
            "{manifest}: {ps:?}"
        );
    }
}

#[test]
fn more_workflows_than_the_limit_is_an_error() {
    let d = tempfile::tempdir().unwrap();
    write(
        d.path(),
        "itero.config.json",
        r#"{"limits": {"workflows": 2}}"#,
    );
    let ws = workspace::find(d.path()).unwrap();
    for n in ["bir", "iki", "üç"] {
        write(
            d.path(),
            &format!("workflows/{n}.json"),
            r##"{ "steps": ["#gönder"] }"##,
        );
    }
    let e = format!("{:#}", ws.flows().unwrap_err());
    assert!(e.contains("3 workflows") && e.contains("limits"), "{e}");
}

#[test]
fn subfolders_group_and_names_stay_the_file_names() {
    #[cfg(unix)]
    {
        let d = tempfile::tempdir().unwrap();
        let ws = simple(d.path());
        write(
            d.path(),
            "workflows/siparişler/sipariş.json",
            r##"{ "on": [{ "event": "sipariş.geldi" }], "steps": ["#gönder"] }"##,
        );
        write(
            d.path(),
            "workflows/posta/derin/uyarı.json",
            r##"{ "steps": ["#gönder"] }"##,
        );
        executable(d.path(), "actions/kargo/gönder", "#!/bin/sh\n");
        executable(d.path(), "actions/kargo/eski/gönder@0.1", "#!/bin/sh\n");
        executable(d.path(), "connectors/posta/posta.geldi", "#!/bin/sh\n");
        // tools' folders are never looked into
        executable(d.path(), "actions/.venv/bin/python", "#!/bin/sh\n");
        executable(
            d.path(),
            "actions/web/node_modules/.bin/vite",
            "#!/bin/sh\n",
        );
        executable(d.path(), "connectors/.cache/eski.kaynak", "#!/bin/sh\n");
        let names: Vec<String> = ws.flows().unwrap().into_iter().map(|(n, _)| n).collect();
        assert_eq!(
            names,
            [
                "keep",
                "load",
                "load-record",
                "logs",
                "models",
                "sipariş",
                "uyarı"
            ]
        );
        let file = |n: &str, v: Option<&str>| ws.action_file(n, v).unwrap();
        assert!(file("gönder", None).ends_with("actions/kargo/eski/gönder@0.1"));
        assert!(file("gönder", Some("0.1")).ends_with("gönder@0.1"));
        assert!(ws.action_file("python", None).is_err());
        assert!(ws.action_file("vite", None).is_err());
        let connectors: Vec<String> = ws
            .connector_files()
            .unwrap()
            .into_iter()
            .map(|(k, _)| k)
            .collect();
        assert_eq!(connectors, ["posta.geldi"]);
    }
}

#[test]
fn one_name_twice_in_a_kind_is_an_error_naming_both_files() {
    #[cfg(unix)]
    {
        let d = tempfile::tempdir().unwrap();
        let ws = simple(d.path());
        write(
            d.path(),
            "workflows/a/sipariş.json",
            r##"{ "steps": ["#gönder"] }"##,
        );
        write(
            d.path(),
            "workflows/b/sipariş.json",
            r##"{ "steps": ["#gönder"] }"##,
        );
        let e = format!("{:#}", ws.flows().unwrap_err());
        assert!(
            e.contains("workflows/a/sipariş.json") && e.contains("workflows/b/sipariş.json"),
            "{e}"
        );
        executable(d.path(), "actions/a/gönder", "#!/bin/sh\n");
        executable(d.path(), "actions/b/gönder", "#!/bin/sh\n");
        let e = format!("{:#}", ws.action_file("gönder", None).unwrap_err());
        assert!(
            e.contains("actions/a/gönder") && e.contains("actions/b/gönder"),
            "{e}"
        );
        executable(d.path(), "connectors/a/posta.geldi", "#!/bin/sh\n");
        executable(d.path(), "connectors/b/posta.geldi", "#!/bin/sh\n");
        let e = format!("{:#}", ws.connector_files().unwrap_err());
        assert!(
            e.contains("connectors/a/posta.geldi") && e.contains("connectors/b/posta.geldi"),
            "{e}"
        );
        // an action and a workflow may share a name
        std::fs::remove_file(d.path().join("workflows/b/sipariş.json")).unwrap();
        std::fs::remove_file(d.path().join("actions/b/gönder")).unwrap();
        executable(d.path(), "actions/sipariş", "#!/bin/sh\n");
        assert!(ws.flows().is_ok());
        assert!(ws.action_file("sipariş", None).is_ok());
    }
}

#[test]
fn files_that_are_not_executable_beside_actions_and_connectors_are_left_alone() {
    #[cfg(unix)]
    {
        let d = tempfile::tempdir().unwrap();
        let ws = simple(d.path());
        // two projects, each with its own files: none of them an action
        executable(d.path(), "actions/web/ekran", "#!/bin/sh\n");
        write(d.path(), "actions/web/package.json", "{}");
        write(d.path(), "actions/web/README.md", "# ekran görüntüsü\n");
        executable(d.path(), "actions/çeviri/çevir", "#!/bin/sh\n");
        write(d.path(), "actions/çeviri/package.json", "{}");
        write(d.path(), "actions/çeviri/README.md", "# çeviri\n");
        let names: Vec<String> = ws.action_files().unwrap().into_keys().collect();
        assert_eq!(names, ["ekran", "çevir"]);
        // a connector's folder may hold notes too
        executable(d.path(), "connectors/posta/posta.geldi", "#!/bin/sh\n");
        write(d.path(), "connectors/posta/README.md", "# posta\n");
        let connectors: Vec<String> = ws
            .connector_files()
            .unwrap()
            .into_iter()
            .map(|(k, _)| k)
            .collect();
        assert_eq!(connectors, ["posta.geldi"]);
        // a step naming one that is not executable still says so
        let e = format!("{:#}", ws.action_file("package.json", None).unwrap_err());
        assert!(e.contains("not executable"), "{e}");
    }
}

/// The workflow `name` as the workspace reads it.
fn flow(ws: &workspace::Workspace, name: &str) -> itero::flow::Flow {
    ws.flows()
        .unwrap()
        .into_iter()
        .find(|(n, _)| n == name)
        .unwrap()
        .1
}

#[test]
fn a_workflows_entry_gives_what_it_is_and_no_settings() {
    let d = tempfile::tempdir().unwrap();
    let ws = simple(d.path());
    write(
        d.path(),
        "workflows/gözcü.json",
        r##"{ "on": [{ "event": "saat.geldi" }], "steps": ["#bak"] }"##,
    );
    // no entry: nothing said
    let f = flow(&ws, "gözcü");
    assert!(f.meta.description.is_none());
    write(
        d.path(),
        "itero.config.json",
        r#"{ "workflow": { "gözcü": { "description": "Siteler", "off": true, "until": "2026-12-31" } } }"#,
    );
    // read as it is now: the manifest is read again
    let f = flow(&ws, "gözcü");
    assert!(f.meta.off);
    assert_eq!(f.meta.description.as_deref(), Some("Siteler"));
    assert_eq!(
        f.meta.until.unwrap().to_rfc3339(),
        "2027-01-01T00:00:00+00:00"
    );
}

#[test]
fn a_workflow_files_meta_is_refused_and_built_ins_are_internal() {
    let d = tempfile::tempdir().unwrap();
    let ws = simple(d.path());
    let keep = flow(&ws, "keep");
    assert!(keep.meta.internal && keep.meta.description.is_some());
    write(
        d.path(),
        "itero.config.json",
        r#"{"workflow": {"keep": {"off": true}}}"#,
    );
    let keep = flow(&ws, "keep");
    assert!(
        keep.meta.internal && keep.meta.off,
        "an entry turns a built-in off"
    );
    write(
        d.path(),
        "workflows/eski.json",
        r##"{ "meta": { "description": "Eski" }, "steps": ["#bak"] }"##,
    );
    let e = format!("{:#}", ws.flows().unwrap_err());
    assert!(
        e.contains("(workflows/eski)") && e.contains("itero.config.json"),
        "{e}"
    );
}

#[test]
fn entry_mistakes_name_the_manifest_and_the_workflow() {
    for (manifest, place, says) in [
        (
            r#"{"workflow": {"gözcü": {"off": "evet"}}}"#,
            "workflow.gözcü.off",
            r#"true or false, not "evet""#,
        ),
        (
            r#"{"workflow": {"gözcü": {"settings": 3}}}"#,
            "workflow.gözcü",
            "settings are gone",
        ),
        (
            r#"{"workflow": ["gözcü"]}"#,
            "workflow",
            r#"an object, not ["gözcü"]"#,
        ),
    ] {
        let d = tempfile::tempdir().unwrap();
        simple(d.path());
        write(
            d.path(),
            "workflows/gözcü.json",
            r##"{ "steps": ["#bak"] }"##,
        );
        write(d.path(), "itero.config.json", manifest);
        let ps = refused(d.path());
        assert!(
            ps.iter().any(|(p, m)| p == place && m.starts_with(says)),
            "{manifest}: {ps:?}"
        );
    }
}

#[test]
fn the_daemon_watches_the_manifest_and_each_workflow_folder_and_file() {
    let d = tempfile::tempdir().unwrap();
    write(d.path(), "itero.config.json", "{}");
    write(d.path(), "workflows/sipariş.json", "{}");
    write(d.path(), "workflows/kargo/teslim.json", "{}");
    write(d.path(), "workflows/notlar.txt", "bir not");
    write(d.path(), "workflows/.git/HEAD.json", "{}");
    let ws = workspace::find(d.path()).unwrap();
    let r = |p: &str| ws.root.join(p);
    assert_eq!(
        ws.own_files().unwrap(),
        vec![
            r("itero.config.json"),
            r("workflows"),
            r("workflows/kargo"),
            r("workflows/kargo/teslim.json"),
            r("workflows/sipariş.json"),
        ]
    );
}

#[test]
fn an_actions_entry_holds_no_repeat() {
    let d = tempfile::tempdir().unwrap();
    let ws = simple(d.path());
    write(
        d.path(),
        "itero.config.json",
        r##"{ "action": {
              "posta": { "repeat": [ { "user": "ayşe@örnek.test" } ] },
              "sade": { "description": "Tekrar yok" } } }"##,
    );
    let _ = ws;
    let ps = refused(d.path());
    assert!(
        ps.iter().any(|(place, m)| place == "action.posta"
            && m == r##"repeat is gone: repeat goes on the step: { "#posta": { "repeat": ... } }"##),
        "{ps:?}"
    );
    assert!(
        !ps.iter()
            .any(|(place, m)| place == "action.sade" && m.contains("gone")),
        "{ps:?}"
    );
}
