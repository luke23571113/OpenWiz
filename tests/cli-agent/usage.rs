use super::{ROOT, fixture_cli, place};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

struct UsageHome {
    root: PathBuf,
    adapters: PathBuf,
}

impl UsageHome {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "openwiz-usage-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let adapters = root.join("adapters");
        fs::create_dir_all(root.join(".openwiz")).unwrap();
        fs::create_dir_all(root.join("home")).unwrap();
        fs::create_dir_all(&adapters).unwrap();
        Self { root, adapters }
    }

    fn write_settings(&self, doc: &Value) {
        fs::write(
            self.root.join(".openwiz/settings.json"),
            serde_json::to_vec_pretty(doc).unwrap(),
        )
        .unwrap();
    }

    fn install_driver(&self, name: &str, script: &str) {
        let dir = self.adapters.join(name);
        fs::create_dir_all(&dir).unwrap();
        place::place_script(&dir.join("driver"), script);
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(fixture_cli())
            .args(args)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", self.root.join("home"))
            .env("OPENWIZ_ADAPTERS", &self.adapters)
            .current_dir(&self.root)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }
}

impl Drop for UsageHome {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn validate_usage_schema(doc: &Value) {
    let schema: Value = serde_json::from_str(
        &fs::read_to_string(Path::new(ROOT).join("contracts/usage.v1.schema.json")).unwrap(),
    )
    .unwrap();
    let errors = super::schema::validate(&schema, doc);
    assert!(errors.is_empty(), "usage schema errors: {errors:?}\n{doc}");
}

fn validate_cli_error(doc: &Value, expected_code: i64, expected_kind: &str) {
    let schema: Value = serde_json::from_str(
        &fs::read_to_string(Path::new(ROOT).join("contracts/cli.v1.schema.json")).unwrap(),
    )
    .unwrap();
    let errors = super::schema::validate(&schema, doc);
    assert!(errors.is_empty(), "cli error schema: {errors:?}\n{doc}");
    assert_eq!(doc["schema"], "openwiz.cli-error.v1");
    assert_eq!(doc["command"], "usage");
    assert_eq!(doc["exit_code"], expected_code);
    assert_eq!(doc["error"]["kind"], expected_kind);
}

fn base_settings(drivers: Value, accounts: Value, budgets: Value, changed_at: &str) -> Value {
    json!({
        "schema": "openwiz.settings.v1",
        "roles": {
            "orchestrator": "not set",
            "builder": "not set",
            "fixer": "follows builder",
            "reviewer": "waits",
            "small_builder": "follows builder"
        },
        "accounts": accounts,
        "hosts": {
            "home": { "orchestrator": "local", "builder": "local", "reviewer": "local" },
            "overflow": null,
            "max_agents": null,
            "projects": {}
        },
        "drivers": drivers,
        "budgets": budgets,
        "keys": {},
        "channels": { "t3": true },
        "telemetry": false,
        "updates": "ask",
        "version": 1,
        "changed_at": changed_at,
        "changed_by": "fill",
        "history": []
    })
}

fn json_driver(body: &str) -> String {
    format!("#!/bin/sh\ncat >/dev/null\nprintf '%s\\n' '{body}'\n")
}

#[test]
fn usage_merges_turned_on_drivers_skips_off_drivers_and_formats_text() {
    let home = UsageHome::new();
    let settings = base_settings(
        json!({"local": true, "boat": true, "cloudroom": false}),
        json!({
            "demo": {"harness": "claude", "host": "local", "reserved": false},
            "off-acct": {"harness": "claude", "host": "cloudroom", "reserved": false}
        }),
        json!({}),
        "2030-01-10T00:00:00Z",
    );
    home.write_settings(&settings);
    let local_stdin = home.root.join("local-stdin.json");
    home.install_driver(
        "local",
        &format!(
            "#!/bin/sh\ncat > \"{}\"\nprintf '%s\\n' '{{\"schema\":\"openwiz.usage.v1\",\"lanes\":[{{\"lane\":\"local:claude:demo\",\"label\":\"demo\",\"driver\":\"local\",\"source\":\"claude /usage\",\"status\":\"signed-in\",\"windows\":[{{\"label\":\"Session\",\"used_percent\":0,\"resets_at\":\"2030-01-10T15:00:00Z\"}},{{\"label\":\"Weekly\",\"used_percent\":38.5,\"resets_at\":\"2030-01-13T00:00:00Z\"}}],\"checked_at\":\"2030-01-10T12:00:00Z\"}}]}}'\n",
            local_stdin.display()
        ),
    );
    home.install_driver(
        "boat",
        &json_driver(
            r#"{"schema":"openwiz.usage.v1","lanes":[{"lane":"boat:plan:demo","label":"demo","driver":"boat","source":"boat limits","status":"signed-in","windows":[{"label":"Plan period","used_percent":25,"resets_at":"2030-02-01T00:00:00Z"}],"checked_at":"2030-01-10T12:00:00Z","left":{"amount":5400,"unit":"seconds"}}]}"#,
        ),
    );
    let off_trap = home.root.join("cloudroom-ran");
    home.install_driver(
        "cloudroom",
        &format!("#!/bin/sh\nprintf 'ran\\n' > \"{}\"\nexit 99\n", off_trap.display()),
    );

    let out = home.run(&["usage", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    validate_usage_schema(&doc);
    assert!(!off_trap.exists(), "off driver must never be executed");
    assert!(!home.root.join(".openwiz/usage").exists(), "without --record writes nothing");

    let sent: Value = serde_json::from_str(&fs::read_to_string(&local_stdin).unwrap()).unwrap();
    assert_eq!(sent, json!({"accounts": [{"label": "demo", "harness": "claude"}]}));

    let lanes = doc["lanes"].as_array().unwrap();
    assert_eq!(lanes.len(), 3);
    assert_eq!(lanes[0]["lane"], "boat:plan:demo");
    assert_eq!(lanes[1]["lane"], "local:claude:demo");
    assert_eq!(lanes[2]["lane"], "cloudroom:claude:off-acct");
    assert_eq!(lanes[2]["status"], "unavailable");
    assert_eq!(lanes[2]["reason"], "driver-off");
    assert_eq!(lanes[2]["message"], "driver off");

    let text = home.run(&["usage"]);
    assert_eq!(text.status.code(), Some(0));
    let stdout = String::from_utf8(text.stdout).unwrap();
    assert!(stdout.contains("demo · 0% of Session · resets 2030-01-10T15:00:00Z"), "{stdout}");
    assert!(stdout.contains("38.5% of Weekly · resets 2030-01-13T00:00:00Z"), "{stdout}");
    assert!(stdout.contains("demo · 25% of Plan period · resets 2030-02-01T00:00:00Z"), "{stdout}");
    assert!(stdout.contains("off-acct · unavailable: driver off"), "{stdout}");
}

#[test]
fn usage_classifies_pace_at_contract_edges_and_amount_targets() {
    let home = UsageHome::new();
    let settings = base_settings(
        json!({"local": true, "boat": true}),
        json!({"demo": {"harness": "claude", "host": "local", "reserved": false}}),
        json!({
            "local:claude:demo": {"amount": 60, "unit": "percent", "by": "2030-01-11T00:00:00Z"},
            "boat:plan:demo": {"amount": 1000, "unit": "seconds", "by": "2030-01-11T00:00:00Z"}
        }),
        "2030-01-10T00:00:00Z",
    );
    home.write_settings(&settings);
    fs::create_dir_all(home.root.join(".openwiz/usage")).unwrap();
    let base_hist = concat!(
        r#"{"lane":"local:claude:demo","label":"demo","driver":"local","source":"claude /usage","status":"signed-in","windows":[{"label":"Weekly","used_percent":20,"resets_at":"2030-01-13T00:00:00Z"}],"checked_at":"2030-01-10T00:00:00Z"}"#, "\n",
        r#"{"lane":"boat:plan:demo","label":"demo","driver":"boat","source":"boat limits","status":"signed-in","windows":[{"label":"Plan period","used_percent":25,"resets_at":"2030-02-01T00:00:00Z"}],"checked_at":"2030-01-10T00:00:00Z","left":{"amount":5400,"unit":"seconds"}}"#, "\n"
    );
    fs::write(home.root.join(".openwiz/usage/history.v1.jsonl"), base_hist).unwrap();

    for (used, expected_pace, boat_left, expected_boat_pace) in [
        (35.0, "on pace", 4900.0, Some("on pace")),
        (45.0, "on pace", 4950.0, Some("on pace")),
        (34.99, "behind", 4800.0, Some("ahead")),
        (45.01, "ahead", 6000.0, None),
    ] {
        home.install_driver(
            "local",
            &json_driver(&format!(
                r#"{{"schema":"openwiz.usage.v1","lanes":[{{"lane":"local:claude:demo","label":"demo","driver":"local","source":"claude /usage","status":"signed-in","windows":[{{"label":"Weekly","used_percent":{used},"resets_at":"2030-01-13T00:00:00Z"}}],"checked_at":"2030-01-10T12:00:00Z"}}]}}"#
            )),
        );
        home.install_driver(
            "boat",
            &json_driver(&format!(
                r#"{{"schema":"openwiz.usage.v1","lanes":[{{"lane":"boat:plan:demo","label":"demo","driver":"boat","source":"boat limits","status":"signed-in","windows":[{{"label":"Plan period","used_percent":35,"resets_at":"2030-02-01T00:00:00Z"}}],"checked_at":"2030-01-10T12:00:00Z","left":{{"amount":{boat_left},"unit":"seconds"}}}}]}}"#
            )),
        );
        let out = home.run(&["usage", "--json"]);
        assert_eq!(out.status.code(), Some(0));
        let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
        validate_usage_schema(&doc);
        let lanes = doc["lanes"].as_array().unwrap();
        let claude = lanes.iter().find(|l| l["lane"] == "local:claude:demo").unwrap();
        assert_eq!(claude["pace"], expected_pace, "used={used}");
        assert_eq!(claude["margin"], 5.0);
        let boat = lanes.iter().find(|l| l["lane"] == "boat:plan:demo").unwrap();
        assert_eq!(boat["margin"], 50.0);
        assert_eq!(boat.get("pace").and_then(Value::as_str), expected_boat_pace);
    }

    // Missing history omits pace while keeping target and margin.
    fs::remove_file(home.root.join(".openwiz/usage/history.v1.jsonl")).unwrap();
    let out = home.run(&["usage", "--json"]);
    assert_eq!(out.status.code(), Some(0));
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    validate_usage_schema(&doc);
    let claude = doc["lanes"].as_array().unwrap().iter().find(|l| l["lane"] == "local:claude:demo").unwrap();
    assert!(claude.get("target").is_some());
    assert!(claude.get("margin").is_some());
    assert!(claude.get("pace").is_none());
}

#[test]
fn usage_reports_unavailable_for_refusal_no_usage_command_and_bad_json() {
    let home = UsageHome::new();
    let settings = base_settings(
        json!({"local": true, "boat": true, "ssh": true}),
        json!({"demo": {"harness": "claude", "host": "local", "reserved": false}}),
        json!({}),
        "2030-01-10T00:00:00Z",
    );
    home.write_settings(&settings);
    home.install_driver(
        "local",
        "#!/bin/sh\nprintf 'not-json\\n'\n",
    );
    home.install_driver(
        "boat",
        "#!/bin/sh\nprintf '{\"error\":\"unknown command\",\"next\":\"run one of: version, schema, start, wake, stop\"}\\n'\nexit 1\n",
    );
    home.install_driver(
        "ssh",
        "#!/bin/sh\nprintf '{\"error\":\"refused\",\"next\":\"retry\"}\\n'\nexit 1\n",
    );

    let out = home.run(&["usage", "--json"]);
    assert_eq!(out.status.code(), Some(0));
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    validate_usage_schema(&doc);
    let lanes = doc["lanes"].as_array().unwrap();
    let find = |drv: &str| lanes.iter().find(|l| l["driver"] == drv).unwrap();
    assert_eq!(find("local")["status"], "unavailable");
    assert_eq!(find("local")["reason"], "probe-failed");
    assert_eq!(find("local")["message"], "probe failed");
    assert_eq!(find("boat")["status"], "unavailable");
    assert_eq!(find("boat")["reason"], "no-usage-command");
    assert_eq!(find("boat")["message"], "the driver has no usage command");
    assert_eq!(find("ssh")["status"], "unavailable");
    assert_eq!(find("ssh")["reason"], "probe-failed");
    assert_eq!(find("ssh")["message"], "probe failed");
}

#[test]
fn usage_record_safe_retry_and_cli_boundaries() {
    let home = UsageHome::new();
    // Missing settings file -> exit 3 with cli-error under --json.
    let missing = home.run(&["usage", "--json"]);
    assert_eq!(missing.status.code(), Some(3));
    validate_cli_error(&serde_json::from_slice(&missing.stdout).unwrap(), 3, "not_found");

    // Invalid flag combinations -> exit 2.
    for bad in [&["usage", "--unknown", "--json"][..], &["usage", "--json", "--json"][..], &["usage", "lane", "--json"][..]] {
        let res = home.run(bad);
        assert_eq!(res.status.code(), Some(2), "{bad:?}");
        validate_cli_error(&serde_json::from_slice(&res.stdout).unwrap(), 2, "usage");
    }

    let settings = base_settings(
        json!({"local": true}),
        json!({"demo": {"harness": "claude", "host": "local", "reserved": false}}),
        json!({}),
        "2030-01-10T00:00:00Z",
    );
    home.write_settings(&settings);
    home.install_driver(
        "local",
        &json_driver(
            r#"{"schema":"openwiz.usage.v1","lanes":[{"lane":"local:claude:demo","label":"demo","driver":"local","source":"claude /usage","status":"signed-in","windows":[{"label":"Weekly","used_percent":40,"resets_at":"2030-01-13T00:00:00Z"}],"checked_at":"2030-01-10T12:00:00Z"}]}"#,
        ),
    );

    let history_dir = home.root.join(".openwiz/usage");
    let history_file = history_dir.join("history.v1.jsonl");
    fs::create_dir_all(&history_dir).unwrap();
    let old_line = r#"{"lane":"local:claude:demo","label":"demo","driver":"local","source":"claude /usage","status":"signed-in","windows":[{"label":"Weekly","used_percent":10,"resets_at":"2020-01-13T00:00:00Z"}],"checked_at":"2020-01-01T00:00:00Z"}"#;
    let kept_line = r#"{"lane":"local:claude:demo","label":"demo","driver":"local","source":"claude /usage","status":"signed-in","windows":[{"label":"Weekly","used_percent":20,"resets_at":"2030-01-13T00:00:00Z"}],"checked_at":"2030-01-10T00:00:00Z"}"#;
    let initial = format!("{old_line}\n{kept_line}\n");
    fs::write(&history_file, &initial).unwrap();

    // Without --record: existing history stays byte-for-byte unchanged.
    let no_rec = home.run(&["usage", "--json"]);
    assert_eq!(no_rec.status.code(), Some(0));
    assert_eq!(fs::read_to_string(&history_file).unwrap(), initial);

    // Failed write (read-only history dir) fails cleanly and preserves existing history.
    fs::set_permissions(&history_dir, fs::Permissions::from_mode(0o500)).unwrap();
    let fail_rec = home.run(&["usage", "--record", "--json"]);
    fs::set_permissions(&history_dir, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(fail_rec.status.code(), Some(1));
    validate_cli_error(&serde_json::from_slice(&fail_rec.stdout).unwrap(), 1, "read_failed");
    assert_eq!(fs::read_to_string(&history_file).unwrap(), initial);

    // Retry after fixing permissions succeeds, trims >14d entry, keeps fresh + appends new.
    let ok_rec = home.run(&["usage", "--record", "--json"]);
    assert_eq!(ok_rec.status.code(), Some(0));
    validate_usage_schema(&serde_json::from_slice(&ok_rec.stdout).unwrap());
    let after = fs::read_to_string(&history_file).unwrap();
    let lines: Vec<&str> = after.lines().collect();
    assert_eq!(lines.len(), 2, "old 2020 entry trimmed, fresh + new kept: {after}");
    assert!(!after.contains("2020-01-01T00:00:00Z"));
    assert!(after.contains("2030-01-10T00:00:00Z"));
    assert!(after.contains("2030-01-10T12:00:00Z"));

    // Corrupted history fails read without overwriting; restoring allows clean retry.
    fs::write(&history_file, "{bad json\n").unwrap();
    let bad_hist = home.run(&["usage", "--json"]);
    assert_eq!(bad_hist.status.code(), Some(1));
    validate_cli_error(&serde_json::from_slice(&bad_hist.stdout).unwrap(), 1, "read_failed");
    assert_eq!(fs::read_to_string(&history_file).unwrap(), "{bad json\n");
    fs::write(&history_file, &after).unwrap();
    assert_eq!(home.run(&["usage", "--json"]).status.code(), Some(0));
}
