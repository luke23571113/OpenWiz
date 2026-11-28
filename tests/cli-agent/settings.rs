use super::{ROOT, Sandbox, discovered};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Output};

fn fixture(path: &str) -> Vec<u8> {
    fs::read(
        Path::new(ROOT)
            .join("contracts/fixtures/settings")
            .join(path),
    )
    .unwrap()
}

fn report(output: Output, exit: i32) -> Value {
    assert_eq!(output.status.code(), Some(exit));
    serde_json::from_slice(&output.stdout).expect("exactly one settings answer")
}

fn settings_home() -> Sandbox {
    let home = Sandbox::new();
    fs::create_dir_all(home.0.join(".openwiz/home")).unwrap();
    home
}

#[test]
fn settings_show_reads_every_contract_fixture_without_writing() {
    let home = settings_home();
    let file = home.0.join(".openwiz/settings.json");
    let log = home.0.join(".openwiz").join("home").join("key-use.log");
    let preferred = fixture("key-use.log");
    fs::write(&log, &preferred).unwrap();
    let last_used: Value = serde_json::from_slice(&fixture("last-used.json")).unwrap();
    let expected: Value = serde_json::from_slice(&fixture("invalid/expect.json")).unwrap();
    for directory in ["valid", "invalid"] {
        let paths = fs::read_dir(
            Path::new(ROOT)
                .join("contracts/fixtures/settings")
                .join(directory),
        )
        .unwrap();
        for entry in paths {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap();
            if name == "expect.json" {
                continue;
            }
            let bytes = fs::read(&path).unwrap();
            fs::write(&file, &bytes).unwrap();
            let output = home.run(&["settings", "show", "--json"]);
            if directory == "valid" {
                let mut settings: Value = serde_json::from_slice(&bytes).unwrap();
                for (key, row) in settings["keys"].as_object_mut().unwrap() {
                    row["last_used_at"] = last_used[key].as_str().unwrap_or("never").into();
                }
                assert_eq!(
                    report(output, 0),
                    json!({
                        "schema": "openwiz.settings-cli.v1", "kind": "show", "settings": settings
                    })
                );
            } else {
                assert!(expected.get(name).is_some(), "{name}");
                assert_eq!(output.status.code(), Some(1), "{name}");
                let text = String::from_utf8(output.stderr).unwrap();
                assert_eq!(text.lines().count(), 1, "{name}");
                let answer: Value = serde_json::from_slice(&output.stdout).unwrap();
                assert_eq!(answer["schema"], "openwiz.cli-error.v1");
                assert_eq!(answer["error"]["kind"], "read_failed");
            }
            assert_eq!(fs::read(&file).unwrap(), bytes);
            assert_eq!(fs::read(&log).unwrap(), preferred);
        }
    }
    assert!(!home.0.join("calls").exists());
}

#[test]
fn settings_show_path_missing_and_failed_log_read_retry() {
    let home = settings_home();
    let file = home.0.join(".openwiz/settings.json");
    let log = home.0.join(".openwiz").join("home").join("key-use.log");
    let run = || {
        home.run(&[
            "settings",
            "show",
            "keys.SYN_OPTIONAL_A.last_used_at",
            "--json",
        ])
    };
    assert_eq!(
        report(run(), 3),
        json!({
            "schema": "openwiz.settings-cli.v1", "kind": "missing"
        })
    );
    let bytes = fixture("valid/full.json");
    fs::write(&file, &bytes).unwrap();
    fs::create_dir(&log).unwrap();
    assert_eq!(report(run(), 1)["error"]["kind"], "read_failed");
    assert_eq!(fs::read(&file).unwrap(), bytes);
    assert!(log.is_dir());
    fs::remove_dir(&log).unwrap();
    assert_eq!(
        report(run(), 0),
        json!({
            "schema": "openwiz.settings-cli.v1", "kind": "show_path",
            "path": "keys.SYN_OPTIONAL_A.last_used_at", "value": "never"
        })
    );
    assert_eq!(fs::read(&file).unwrap(), bytes);
    let answer = report(home.run(&["settings", "show", "missing", "--json"]), 2);
    assert_eq!(answer["error"]["kind"], "usage");
    assert!(!home.0.join("calls").exists());
}

#[test]
fn settings_show_is_in_agent_help() {
    let catalogue = discovered();
    assert_eq!(
        catalogue["commands"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|command| command["argv"] == json!(["settings", "show"]))
            .count(),
        1
    );
}
