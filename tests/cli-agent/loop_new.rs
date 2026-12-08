use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use super::{ROOT, Sandbox, dirs, fixture_cli, place};

const PROJECT: &str = "prj_syn_0001";

fn run_in(root: &Path, bin: &Path, args: &[&str]) -> Output {
    let mut cmd = Command::new(fixture_cli());
    cmd.args(args)
        .current_dir(root)
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env("HOME", root)
        .env("TMPDIR", root.join("tmp"))
        .env("OPENWIZ_STATE_DIR", root.join("state"))
        .env("OPENWIZ_FIXTURE_PROGRAM", bin.join("room-cli"))
        .stdin(Stdio::null());
    cmd.output().unwrap()
}

fn setup_fake_room(sandbox: &Sandbox, before: Value, after: Value) -> (PathBuf, PathBuf) {
    let root = sandbox.0.clone();
    let bin = root.join("bin");
    let make = |items: Value| {
        json!({
            "synthetic_assumptions": ["UL1 synthetic loop host"],
            "responses": [
                {"argv": ["loop", "list", "--json"], "exit_code": 0, "stdout": json!({"automations": items}).to_string(), "stderr": ""},
                {"any_loop_write": "create", "stdout": "Synthetic loop created\n"},
                {"any_loop_write": "update", "stdout": "Synthetic loop updated\n"}
            ]
        })
        .to_string()
    };
    fs::write(root.join("before.json"), make(before)).unwrap();
    fs::write(root.join("after.json"), make(after)).unwrap();
    fs::write(
        bin.join("fake-room-cli.scenario"),
        root.join("before.json").to_str().unwrap(),
    )
    .unwrap();
    let _ = fs::remove_file(bin.join("fake-room-cli"));
    std::os::unix::fs::symlink(
        env!("CARGO_BIN_EXE_fake-room-cli"),
        bin.join("fake-room-cli"),
    )
    .unwrap();
    fs::remove_file(bin.join("room-cli")).unwrap();
    let after_path = root.join("after.json");
    place::place_script(
        &bin.join("room-cli"),
        &format!(
            "#!/bin/sh\nset -e\nif [ -e '{}/loop-writes.log' ]; then\n  printf '%s' '{}' > '{}/fake-room-cli.scenario'\nfi\nexec '{}/fake-room-cli' \"$@\"\n",
            bin.display(),
            after_path.display(),
            bin.display(),
            bin.display()
        ),
    );
    let _ = dirs::private_dir(root.join("tmp"));
    (root, bin)
}

#[test]
fn fleet_wake_loop_file_validates_and_edited_cadence_updates_fake_host_schedule() {
    let source = Path::new(ROOT).join("loops/fleet-wake.md");
    assert!(source.is_file(), "missing loops/fleet-wake.md");
    let original = fs::read_to_string(&source).unwrap();

    let live_item = |cron: &str, body: &str| {
        json!({
            "id": "loop_syn_1",
            "project_id": PROJECT,
            "session_id": "thr_syn_0001",
            "name": "Fleet wake-up [wizloop:fleet-wake]",
            "cron": cron,
            "timezone": "UTC",
            "run_at": null,
            "webhook": false,
            "new_thread": true,
            "script": null,
            "agent": null,
            "secrets": [],
            "priority": 2,
            "prompt": body,
            "enabled": true,
            "last_error": null,
            "last_run_at": null,
            "next_run_at": null,
            "runs": 0
        })
    };
    let prompt_body = original.split("---\n").nth(2).unwrap();
    let sandbox = Sandbox::new();
    let (root, bin) = setup_fake_room(
        &sandbox,
        json!([]),
        json!([live_item("*/15 * * * *", prompt_body)]),
    );
    fs::create_dir_all(root.join("loops")).unwrap();
    let project_loop = root.join("loops/fleet-wake.md");
    fs::write(&project_loop, &original).unwrap();

    let val = run_in(
        &root,
        &bin,
        &["loop", "validate", "loops/fleet-wake.md", "--json"],
    );
    assert_eq!(
        val.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&val.stderr)
    );

    let applied = run_in(
        &root,
        &bin,
        &[
            "loop",
            "apply",
            "fleet-wake",
            "--project",
            PROJECT,
            "--from",
            "loops/fleet-wake.md",
            "--json",
        ],
    );
    assert_eq!(
        applied.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&applied.stdout)
    );
    let doc: Value = serde_json::from_slice(&applied.stdout).unwrap();
    assert_eq!(doc["outcome"], "created");
    let writes = fs::read_to_string(bin.join("loop-writes.log")).unwrap();
    assert!(writes.contains("*/15 * * * *"), "{writes}");

    let edited = original.replace("*/15 * * * *", "*/30 * * * *");
    fs::write(&project_loop, &edited).unwrap();
    let sandbox2 = Sandbox::new();
    let (root2, bin2) = setup_fake_room(
        &sandbox2,
        json!([live_item("*/15 * * * *", prompt_body)]),
        json!([live_item("*/30 * * * *", prompt_body)]),
    );
    fs::create_dir_all(root2.join("loops")).unwrap();
    fs::write(root2.join("loops/fleet-wake.md"), &edited).unwrap();
    let updated = run_in(
        &root2,
        &bin2,
        &[
            "loop",
            "apply",
            "fleet-wake",
            "--project",
            PROJECT,
            "--from",
            "loops/fleet-wake.md",
            "--json",
        ],
    );
    assert_eq!(
        updated.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&updated.stdout)
    );
    let doc2: Value = serde_json::from_slice(&updated.stdout).unwrap();
    assert_eq!(doc2["outcome"], "updated");
    let writes2 = fs::read_to_string(bin2.join("loop-writes.log")).unwrap();
    assert!(writes2.contains("*/30 * * * *"), "{writes2}");
}

#[test]
fn loop_new_plans_without_writing_and_applies_only_with_yes() {
    let sandbox = Sandbox::new();
    let root = sandbox.0.clone();
    let bin = root.join("bin");
    fs::create_dir_all(root.join("loops")).unwrap();
    fs::create_dir_all(root.join(".github/workflows")).unwrap();
    fs::write(root.join(".github/workflows/ci.yml"), "name: CI\n").unwrap();
    let harnesses = root.join("harnesses.json");
    fs::write(
        &harnesses,
        json!({
            "synthetic": {
                "command": ["syn-agent", "--prompt"],
                "login": [],
                "agent": {"provider": "syn-provider", "model": "syn-model", "reasoning": "medium"}
            }
        })
        .to_string(),
    )
    .unwrap();

    let dry = run_in(
        &root,
        &bin,
        &[
            "loop",
            "new",
            "every morning at 8, summarize what merged overnight",
            "--id",
            "morning-summary",
            "--runner",
            "github-actions",
            "--repo-dir",
            root.to_str().unwrap(),
            "--starter",
            "harness:synthetic",
            "--harnesses",
            harnesses.to_str().unwrap(),
            "--json",
        ],
    );
    assert_eq!(
        dry.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&dry.stdout),
        String::from_utf8_lossy(&dry.stderr)
    );
    let doc: Value = serde_json::from_slice(&dry.stdout).unwrap();
    assert_eq!(doc["schema"], "openwiz.loop-new.v1");
    assert_eq!(doc["id"], "morning-summary");
    assert_eq!(doc["written"], false);
    assert_eq!(doc["applied"], false);
    assert!(
        doc["loop_file"]
            .as_str()
            .unwrap()
            .contains("\"cron\":\"0 8 * * *\"")
            || doc["loop_file"]
                .as_str()
                .unwrap()
                .contains("\"cron\": \"0 8 * * *\"")
    );
    assert!(!root.join("loops/morning-summary.md").exists());
    assert!(
        !root
            .join(".github/workflows/wizloop-morning-summary.yml")
            .exists()
    );

    let yes = run_in(
        &root,
        &bin,
        &[
            "loop",
            "new",
            "every morning at 8, summarize what merged overnight",
            "--id",
            "morning-summary",
            "--runner",
            "github-actions",
            "--repo-dir",
            root.to_str().unwrap(),
            "--starter",
            "harness:synthetic",
            "--harnesses",
            harnesses.to_str().unwrap(),
            "--yes",
            "--json",
        ],
    );
    assert_eq!(
        yes.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&yes.stdout),
        String::from_utf8_lossy(&yes.stderr)
    );
    let doc2: Value = serde_json::from_slice(&yes.stdout).unwrap();
    assert_eq!(doc2["written"], true);
    assert_eq!(doc2["applied"], true);
    assert!(root.join("loops/morning-summary.md").is_file());
    assert!(
        root.join(".github/workflows/wizloop-morning-summary.yml")
            .is_file()
    );
    assert_eq!(
        fs::read_to_string(root.join(".github/workflows/ci.yml")).unwrap(),
        "name: CI\n"
    );

    let val = run_in(
        &root,
        &bin,
        &["loop", "validate", "loops/morning-summary.md", "--json"],
    );
    assert_eq!(val.status.code(), Some(0));

    let dup = run_in(
        &root,
        &bin,
        &[
            "loop",
            "new",
            "every morning at 9, different prompt",
            "--id",
            "morning-summary",
            "--yes",
            "--json",
        ],
    );
    assert_eq!(dup.status.code(), Some(5));
    assert!(
        fs::read_to_string(root.join("loops/morning-summary.md"))
            .unwrap()
            .contains("summarize what merged overnight")
    );
}

#[test]
fn loop_new_failure_paths_preserve_files_and_allow_safe_retry() {
    let sandbox = Sandbox::new();
    let root = sandbox.0.clone();
    let bin = root.join("bin");
    let loops_dir = root.join("loops");
    fs::create_dir_all(&loops_dir).unwrap();
    fs::write(loops_dir.join("keep.md"), "existing\n").unwrap();

    let bad = run_in(
        &root,
        &bin,
        &["loop", "new", "no schedule words here", "--json"],
    );
    assert_eq!(bad.status.code(), Some(2));

    fs::set_permissions(&loops_dir, fs::Permissions::from_mode(0o500)).unwrap();
    let ro = run_in(
        &root,
        &bin,
        &[
            "loop",
            "new",
            "every 15 minutes, check queue",
            "--id",
            "queue-check",
            "--yes",
            "--json",
        ],
    );
    fs::set_permissions(&loops_dir, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(ro.status.code(), Some(1));
    assert_eq!(
        fs::read_to_string(loops_dir.join("keep.md")).unwrap(),
        "existing\n"
    );
    assert!(!loops_dir.join("queue-check.md").exists());

    let retry = run_in(
        &root,
        &bin,
        &[
            "loop",
            "new",
            "every 15 minutes, check queue",
            "--id",
            "queue-check",
            "--yes",
            "--json",
        ],
    );
    assert_eq!(
        retry.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&retry.stderr)
    );
    assert!(loops_dir.join("queue-check.md").is_file());
    assert_eq!(
        fs::read_to_string(loops_dir.join("keep.md")).unwrap(),
        "existing\n"
    );
}
