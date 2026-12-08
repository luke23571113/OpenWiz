use openwiz_core::messaging::sha256_hex;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use super::{ROOT, Sandbox, schema};

const T3_FIXTURES: &str = "contracts/fixtures/wizloops/t3";

fn load_json(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn contract(name: &str) -> Value {
    load_json(&Path::new(ROOT).join("contracts").join(name))
}

fn copy_tree(src: &Path, dst: &Path) {
    super::dirs::private_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_tree(&from, &to);
        } else {
            fs::copy(&from, &to).unwrap();
        }
    }
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_files(&path, out);
        } else {
            out.push(path);
        }
    }
}

fn write_context(sandbox: &Sandbox, name: &str, project_root: &Path, server: &Value, list: &Value) -> PathBuf {
    let ctx = json!({
        "list": list,
        "server": server["server"],
        "thread": server["thread"],
        "project_root": project_root.to_str().unwrap(),
        "state": server["state"],
        "now": server["now"],
    });
    let path = sandbox.0.join(name);
    fs::write(&path, serde_json::to_string_pretty(&ctx).unwrap()).unwrap();
    path
}

fn run_plan_json(sandbox: &Sandbox, args: &[&str]) -> (i32, Value) {
    let mut argv = vec!["loop", "plan"];
    argv.extend(args);
    argv.push("--json");
    let output = sandbox.run(&argv);
    let code = output.status.code().unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        stdout.ends_with('\n') && stdout.lines().count() == 1,
        "{args:?}: stdout={stdout:?} stderr={:?}",
        String::from_utf8_lossy(&output.stderr)
    );
    let doc: Value = serde_json::from_str(&stdout).unwrap();
    let against = contract(if doc["schema"] == "openwiz.cli-error.v1" {
        "cli.v1.schema.json"
    } else {
        "loop-cli.v1.schema.json"
    });
    assert_eq!(schema::lint(&against), Vec::<String>::new());
    assert_eq!(
        schema::validate(&against, &doc),
        Vec::<String>::new(),
        "{args:?}: {doc:#}"
    );
    assert_eq!(doc["exit_code"], code, "{args:?}: {doc:#}");
    assert!(
        !sandbox.0.join("calls").exists(),
        "{args:?} called room-cli"
    );
    (code, doc)
}

#[test]
fn pinned_t3_files_match_readme_sha256_record() {
    let root = Path::new(ROOT);
    let readme = fs::read_to_string(root.join("contracts/fixtures/wizloops/README.md")).unwrap();
    let mut recorded = BTreeMap::new();
    let mut in_sha = false;
    for line in readme.lines() {
        if line == "```sha256" {
            in_sha = true;
            continue;
        }
        if in_sha && line == "```" {
            in_sha = false;
            continue;
        }
        if in_sha {
            let (hash, rel) = line.split_once("  ").expect("sha256sum line");
            recorded.insert(rel.to_owned(), hash.to_owned());
        }
    }
    let mut required = vec![
        root.join("contracts/wizloops-runner.v1.md"),
        root.join("contracts/wizloops-t3.v1.md"),
    ];
    collect_files(&root.join(T3_FIXTURES), &mut required);
    required.sort();
    assert!(required.len() >= 40, "expected all pinned T3 files");
    for path in required {
        let rel = path.strip_prefix(root).unwrap().to_str().unwrap();
        let expected = recorded
            .get(rel)
            .unwrap_or_else(|| panic!("missing sha256 record for {rel}"));
        let actual = sha256_hex(&fs::read(&path).unwrap());
        assert_eq!(&actual, expected, "pinned bytes drifted for {rel}");
    }
}

#[test]
fn every_pinned_t3_plan_fixture_matches_json_and_schema() {
    let sandbox = Sandbox::new();
    let project_root = sandbox.0.join("project");
    let fixtures_dir = project_root.join("adapters/fixtures/t3");
    copy_tree(&Path::new(ROOT).join(T3_FIXTURES), &fixtures_dir);
    let server = load_json(&fixtures_dir.join("server.json"));

    let mut cases: Vec<String> = fs::read_dir(&fixtures_dir)
        .unwrap()
        .filter_map(|e| {
            let name = e.unwrap().file_name().into_string().ok()?;
            let stem = name.strip_suffix(".json")?;
            (stem != "server").then(|| stem.to_owned())
        })
        .collect();
    cases.sort();

    let mut checked = 0;
    for case in cases {
        let md_path = fixtures_dir.join(format!("{case}.md"));
        if !md_path.exists() {
            continue;
        }
        let expected = load_json(&fixtures_dir.join(format!("{case}.json")));
        let ctx_path = write_context(
            &sandbox,
            &format!("ctx-{case}.json"),
            &project_root,
            &server,
            &expected["list"],
        );
        let (code, doc) = run_plan_json(
            &sandbox,
            &[
                md_path.to_str().unwrap(),
                "--runner",
                "t3",
                "--context",
                ctx_path.to_str().unwrap(),
            ],
        );
        assert_eq!(doc["schema"], "openwiz.loop-plan-t3.v1", "{case}");
        assert_eq!(doc["command"], "plan", "{case}");
        assert_eq!(doc["runner"], "t3", "{case}");
        assert_eq!(doc["unmanaged"], expected["plan"]["unmanaged"], "{case}");
        let items = doc["items"].as_array().unwrap();
        assert_eq!(items.len(), 1, "{case}");
        let item = &items[0];
        assert_eq!(item["file"], md_path.to_str().unwrap(), "{case}");

        if let Some(refusals) = expected["plan"].get("refusals") {
            assert_eq!(code, 5, "{case}: {doc:#}");
            assert_eq!(item["action"], "refused", "{case}");
            assert_eq!(item["schedule_task"], Value::Null, "{case}");
            assert_eq!(item["unchanged"], Value::Null, "{case}");
            let want: Vec<Value> = refusals
                .as_array()
                .unwrap()
                .iter()
                .map(|r| {
                    json!({
                        "file": md_path.to_str().unwrap(),
                        "code": r["code"],
                        "field": r["field"],
                        "message": r["message"],
                    })
                })
                .collect();
            assert_eq!(item["refusals"], Value::Array(want), "{case}");
        } else if let Some(unchanged) = expected["plan"].get("unchanged") {
            assert_eq!(code, 0, "{case}: {doc:#}");
            assert_eq!(item["action"], "unchanged", "{case}");
            assert_eq!(item["unchanged"], *unchanged, "{case}");
            assert_eq!(item["schedule_task"], Value::Null, "{case}");
            assert_eq!(item["refusals"], json!([]), "{case}");
        } else {
            assert_eq!(code, 0, "{case}: {doc:#}");
            let want_task = &expected["plan"]["schedule_task"];
            let want_action = if want_task.get("scheduledTaskId").is_some() {
                "update"
            } else {
                "create"
            };
            assert_eq!(item["action"], want_action, "{case}");
            assert_eq!(item["schedule_task"], *want_task, "{case}");
            assert_eq!(item["unchanged"], Value::Null, "{case}");
            assert_eq!(item["refusals"], json!([]), "{case}");
        }
        checked += 1;
    }
    assert_eq!(checked, 21, "must verify all 21 pinned T3 plan fixtures");
}

#[test]
fn text_output_folder_input_and_orphans_are_reported_without_writes() {
    let sandbox = Sandbox::new();
    let project_root = sandbox.0.join("project");
    let loops_dir = project_root.join("loops");
    super::dirs::private_dir_all(&loops_dir).unwrap();
    let fixtures_src = Path::new(ROOT).join(T3_FIXTURES);
    fs::copy(fixtures_src.join("once-at.md"), loops_dir.join("once-at.md")).unwrap();
    fs::copy(
        fixtures_src.join("cron-monthly.md"),
        loops_dir.join("cron-monthly.md"),
    )
    .unwrap();
    let server = load_json(&fixtures_src.join("server.json"));
    let list = json!({
        "tasks": [
            {
                "scheduledTaskId": "task-orphan",
                "title": "Removed loop [wizloop:old-loop]",
                "prompt": "Old prompt",
                "boundThreadId": null,
                "freshSession": true,
                "schedule": {"type": "webhook"}
            },
            {
                "scheduledTaskId": "task-hand",
                "title": "Manual task",
                "prompt": "Say hello",
                "boundThreadId": null,
                "freshSession": true,
                "schedule": {"type": "webhook"}
            }
        ]
    });
    let ctx_path = write_context(&sandbox, "ctx-folder.json", &project_root, &server, &list);

    let (code, doc) = run_plan_json(
        &sandbox,
        &[
            loops_dir.to_str().unwrap(),
            "--runner",
            "t3",
            "--context",
            ctx_path.to_str().unwrap(),
        ],
    );
    assert_eq!(code, 5);
    assert_eq!(doc["unmanaged"], json!(["task-hand"]));
    assert_eq!(
        doc["orphans"],
        json!([{"task": "task-orphan", "id": "old-loop"}])
    );
    assert_eq!(doc["items"].as_array().unwrap().len(), 2);

    let text_out = sandbox.run(&[
        "loop",
        "plan",
        loops_dir.to_str().unwrap(),
        "--runner",
        "t3",
        "--context",
        ctx_path.to_str().unwrap(),
    ]);
    assert_eq!(text_out.status.code(), Some(5));
    let text = String::from_utf8(text_out.stdout).unwrap();
    assert!(text.contains("create"), "{text}");
    assert!(text.contains("trigger.cron:"), "{text}");
    assert!(text.contains("unmanaged: task-hand"), "{text}");
    assert!(text.contains("no file: task-orphan: old-loop"), "{text}");
    assert!(text.ends_with("Nothing was changed.\n"), "{text}");
}

#[test]
fn invalid_or_missing_context_fails_closed_and_retry_preserves_files() {
    let sandbox = Sandbox::new();
    let project_root = sandbox.0.join("project");
    let fixtures_dir = project_root.join("adapters/fixtures/t3");
    copy_tree(&Path::new(ROOT).join(T3_FIXTURES), &fixtures_dir);
    let sentinel = project_root.join("keep.txt");
    fs::write(&sentinel, "existing-user-data\n").unwrap();

    let md = fixtures_dir.join("once-at.md");
    let server = load_json(&fixtures_dir.join("server.json"));
    let missing = sandbox.0.join("missing.json");
    let bad_cases = [
        ("invalid-json.json", "{not-json"),
        ("dup-key.json", r#"{"list":{"tasks":[]},"list":{"tasks":[]},"thread":{"id":"t","provider":"p","model":"m"},"project_root":"/x","state":".openwiz/loops/t3"}"#),
        ("unknown-key.json", r#"{"extra":1,"list":{"tasks":[]},"thread":{"id":"t","provider":"p","model":"m"},"project_root":"/x","state":".openwiz/loops/t3"}"#),
        ("missing-list.json", r#"{"thread":{"id":"t","provider":"p","model":"m"},"project_root":"/x","state":".openwiz/loops/t3"}"#),
        ("empty-state.json", r#"{"list":{"tasks":[]},"thread":{"id":"t","provider":"p","model":"m"},"project_root":"/x","state":""}"#),
        ("bad-now.json", r#"{"list":{"tasks":[]},"thread":{"id":"t","provider":"p","model":"m"},"project_root":"/x","state":".openwiz/loops/t3","now":"not-a-time"}"#),
    ];

    for (name, body) in bad_cases {
        let path = sandbox.0.join(name);
        fs::write(&path, body).unwrap();
        let (code, doc) = run_plan_json(
            &sandbox,
            &[md.to_str().unwrap(), "--runner", "t3", "--context", path.to_str().unwrap()],
        );
        assert_eq!(code, 1, "{name}: {doc:#}");
        assert_eq!(doc["schema"], "openwiz.cli-error.v1", "{name}");
        assert_eq!(doc["command"], "loop.plan", "{name}");
        assert_eq!(doc["error"]["kind"], "read_failed", "{name}");
    }
    let (code, doc) = run_plan_json(
        &sandbox,
        &[md.to_str().unwrap(), "--runner", "t3", "--context", missing.to_str().unwrap()],
    );
    assert_eq!(code, 1);
    assert_eq!(doc["error"]["kind"], "read_failed");

    let other_root = sandbox.0.join("other-root");
    super::dirs::private_dir_all(&other_root).unwrap();
    let outside_ctx = write_context(&sandbox, "ctx-outside.json", &other_root, &server, &json!({"tasks": []}));
    let (code, doc) = run_plan_json(
        &sandbox,
        &[md.to_str().unwrap(), "--runner", "t3", "--context", outside_ctx.to_str().unwrap()],
    );
    assert_eq!(code, 1);
    assert_eq!(doc["error"]["kind"], "read_failed");
    assert_eq!(fs::read_to_string(&sentinel).unwrap(), "existing-user-data\n");

    let good_ctx = write_context(&sandbox, "ctx-good.json", &project_root, &server, &json!({"tasks": []}));
    let (code, doc) = run_plan_json(
        &sandbox,
        &[md.to_str().unwrap(), "--runner", "t3", "--context", good_ctx.to_str().unwrap()],
    );
    assert_eq!(code, 0, "{doc:#}");
    assert_eq!(fs::read_to_string(&sentinel).unwrap(), "existing-user-data\n");
}

#[test]
fn t3_cli_usage_errors_and_cloudroom_unchanged() {
    let sandbox = Sandbox::new();
    for args in [
        &["a.md", "--runner", "t3"][..],
        &["a.md", "--context", "ctx.json"],
        &["a.md", "--project", "prj_syn_0001", "--context", "ctx.json"],
        &["a.md", "--runner", "t3", "--context", "ctx.json", "--project", "prj_syn_0001"],
        &["a.md", "--runner", "t3", "--context", "ctx.json", "--adopt", "a=loop_1"],
        &["a.md", "--runner", "t3", "--context", "a.json", "--context", "b.json"],
        &["a.md", "--runner", "t3", "--context", "-bad"],
        &["a.md", "--runner", "t3", "--context=ctx.json"],
        &["a.md"],
    ] {
        let (code, doc) = run_plan_json(&sandbox, args);
        assert_eq!(code, 2, "{args:?}: {doc:#}");
        assert_eq!(doc["schema"], "openwiz.cli-error.v1", "{args:?}");
        assert_eq!(doc["command"], "loop.plan", "{args:?}");
        assert_eq!(doc["error"]["kind"], "usage", "{args:?}");
    }
    let out = sandbox.run(&["loop", "validate", "a.md", "--context", "ctx.json", "--json"]);
    assert_eq!(out.status.code(), Some(2));
}
