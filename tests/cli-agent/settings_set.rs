use super::{ROOT, Sandbox, discovered, fixture_cli};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn fixture(path: &str) -> Value {
    serde_json::from_slice(
        &fs::read(Path::new(ROOT).join("contracts/fixtures").join(path)).unwrap(),
    )
    .unwrap()
}

fn home(initial: &Value) -> Sandbox {
    let home = Sandbox::new();
    fs::create_dir_all(home.0.join(".openwiz")).unwrap();
    fs::write(file(&home), serde_json::to_vec(initial).unwrap()).unwrap();
    let catalogue = home.0.join("docs/agents");
    fs::create_dir_all(&catalogue).unwrap();
    fs::write(
        catalogue.join("models-offered.json"),
        serde_json::to_vec(&fixture("models/list/models-offered.json")).unwrap(),
    )
    .unwrap();
    for name in ["local", "boat", "cloudroom"] {
        let adapter = home.0.join("drivers").join(name);
        fs::create_dir_all(&adapter).unwrap();
        fs::write(adapter.join("driver"), b"fixture only\n").unwrap();
        fs::set_permissions(adapter.join("driver"), fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(adapter.join("schema.json"), b"{}").unwrap();
    }
    home
}

fn file(home: &Sandbox) -> PathBuf {
    home.0.join(".openwiz/settings.json")
}

fn command(home: &Sandbox, args: &[&str]) -> Command {
    let mut command = Command::new(fixture_cli());
    command
        .current_dir(&home.0)
        .env_clear()
        .env("HOME", home.0.join("home"))
        .env("PATH", home.0.join("bin"))
        .env("OPENWIZ_ADAPTERS", home.0.join("drivers"))
        .args(["settings", "set"])
        .args(args);
    command
}

fn set(home: &Sandbox, path: &str, value: &str, by: &str, json: bool) -> Output {
    let mut command = command(home, &[path, value, "--by", by]);
    if json {
        command.arg("--json");
    }
    command.output().unwrap()
}

fn answer(output: &Output, exit: i32) -> Value {
    assert_eq!(output.status.code(), Some(exit));
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    let name = if matches!(exit, 1 | 2) {
        "cli.v1.schema.json"
    } else {
        "settings-cli.v1.schema.json"
    };
    let schema: Value =
        serde_json::from_slice(&fs::read(Path::new(ROOT).join("contracts").join(name)).unwrap())
            .unwrap();
    assert_eq!(
        super::schema::validate(&schema, &result),
        Vec::<String>::new()
    );
    result
}

fn refused(home: &Sandbox, path: &str, value: &str) -> String {
    let before = fs::read(file(home)).unwrap();
    let output = set(home, path, value, "Wiz chat", true);
    assert_eq!(output.status.code(), Some(5), "refusal for {path}");
    let answer = answer(&output, 5);
    assert_eq!(answer["kind"], "refused");
    let reason = answer["reason"].as_str().unwrap();
    assert_eq!(reason.lines().count(), 1);
    assert_eq!(String::from_utf8_lossy(&output.stderr).lines().count(), 1);
    assert_eq!(fs::read(file(home)).unwrap(), before);
    reason.to_owned()
}

#[test]
fn settings_set_reports_one_change_and_keeps_ten_prior_versions() {
    let first = fixture("settings/valid/new-file-nothing-signed-in.json");
    let home = home(&first);
    let output = set(&home, "telemetry", "true", "Wiz chat", true);
    assert_eq!(
        answer(&output, 0),
        json!({"schema": "openwiz.settings-cli.v1", "kind": "changed", "version": 2,
               "changes": [{"path": "telemetry", "old": false, "new": true}]})
    );
    let saved = || serde_json::from_slice::<Value>(&fs::read(file(&home)).unwrap()).unwrap();
    let updated = saved();
    let mut snapshot = first.as_object().unwrap().clone();
    snapshot.remove("schema");
    snapshot.remove("history");
    assert_eq!(updated["history"], json!([snapshot]));
    assert_eq!(updated["changed_by"], "Wiz chat");
    assert!(openwiz_core::settings::utc(
        updated["changed_at"].as_str().unwrap()
    ));
    let output = set(&home, "telemetry", "false", "settings tab", false);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        output.stdout,
        b"changed telemetry: true -> false\nversion 3\n"
    );
    assert_eq!(saved()["changed_by"], "settings tab");
    for index in 3..=11 {
        let value = if index % 2 == 1 { "true" } else { "false" };
        assert_eq!(
            set(&home, "telemetry", value, "Wiz chat", true)
                .status
                .code(),
            Some(0)
        );
    }
    let saved = saved();
    assert_eq!(saved["version"], 12);
    assert_eq!(
        saved["history"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["version"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        (2..=11).collect::<Vec<_>>()
    );
}

#[test]
fn settings_set_refuses_every_invalid_fixture_without_echoing_values() {
    let cases = fixture("settings/invalid/expect.json");
    for (name, spec) in cases.as_object().unwrap() {
        let before = fixture(&format!(
            "settings/valid/{}",
            spec["from"].as_str().unwrap()
        ));
        let invalid = fixture(&format!("settings/invalid/{name}"));
        let changed: Vec<_> = invalid
            .as_object()
            .unwrap()
            .iter()
            .filter(|(key, value)| before[*key] != **value)
            .collect();
        assert_eq!(changed.len(), 1, "{name}");
        let (path, value) = changed[0];
        let reason = refused(&home(&before), path, &value.to_string());
        if let Some(expected) = spec["reason"].as_str() {
            assert_eq!(reason, expected);
        }
        if spec["rule"] == "key_shaped" {
            let secret = invalid["keys"]["devin"]["entry"].as_str().unwrap();
            assert!(!reason.contains(secret));
        }
    }
}

#[test]
fn settings_set_checks_catalogue_and_installed_drivers() {
    let home = home(&fixture("settings/valid/full.json"));
    let missing = |reason: &str, part: &str| assert!(reason.contains(part), "{reason}");
    missing(
        &refused(&home, "roles.builder.model", "syn-missing"),
        "offered",
    );
    let account = r#"{"harness":"syn-unknown","host":"local","reserved":true}"#;
    missing(
        &refused(&home, "accounts.syn-unknown", account),
        "Unknown harness",
    );
    missing(
        &refused(&home, "drivers.syn-driver", "true"),
        "not installed",
    );
    let output = set(
        &home,
        "roles.builder.model",
        "claude-sonnet-5-5",
        "settings tab",
        true,
    );
    assert_eq!(answer(&output, 0)["kind"], "changed");
}

#[test]
fn settings_set_serializes_updates_and_retries_after_a_failed_read() {
    let home = home(&fixture("settings/valid/new-file-nothing-signed-in.json"));
    let mut a = command(&home, &["telemetry", "true", "--by", "Wiz chat"])
        .spawn()
        .unwrap();
    let mut b = command(&home, &["channels.slack", "true", "--by", "settings tab"])
        .spawn()
        .unwrap();
    let first = a.wait().unwrap();
    let second = b.wait().unwrap();
    assert!(first.success() && second.success());
    let before = fs::read(file(&home)).unwrap();
    let combined: Value = serde_json::from_slice(&before).unwrap();
    assert_eq!(combined["telemetry"], true);
    assert_eq!(combined["channels"]["slack"], true);
    assert_eq!(combined["version"], 3);
    let preserved = home.0.join(".openwiz/previous.json");
    fs::rename(file(&home), &preserved).unwrap();
    fs::create_dir(file(&home)).unwrap();
    assert_eq!(
        answer(&set(&home, "telemetry", "false", "Wiz chat", true), 1)["error"]["kind"],
        "read_failed"
    );
    assert_eq!(fs::read(&preserved).unwrap(), before);
    fs::remove_dir(file(&home)).unwrap();
    fs::rename(preserved, file(&home)).unwrap();
    let retry = set(&home, "telemetry", "false", "Wiz chat", true);
    assert_eq!(answer(&retry, 0)["version"], 4);
    let after: Value = serde_json::from_slice(&fs::read(file(&home)).unwrap()).unwrap();
    assert_eq!(after["channels"]["slack"], true);
    assert_eq!(after["history"][2]["telemetry"], true);
    assert_eq!(after["history"][2]["version"], 3);
    assert!(!home.0.join("calls").exists());
}

#[test]
fn settings_set_is_discoverable_and_checks_by() {
    let catalogue = discovered();
    let command = catalogue["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|command| command["name"] == "settings.set")
        .expect("settings set catalogue row");
    assert_eq!(command["required_flags"], json!(["--by"]));
    let home = home(&fixture("settings/valid/new-file-nothing-signed-in.json"));
    let original = fs::read(file(&home)).unwrap();
    let output = set(&home, "telemetry", "true", "fill", true);
    assert_eq!(answer(&output, 2)["error"]["kind"], "usage");
    assert_eq!(fs::read(file(&home)).unwrap(), original);
}
