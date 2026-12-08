use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use openwiz_adapter_cloudroom::loop_files::{self, Plan, PlanItem, RoomCommand};
use openwiz_adapter_cloudroom::source::CloudRoomSource;
use openwiz_core::loops::actions;
use serde_json::{Value, json};

use super::{Args, escape_untrusted as esc};

pub fn run(args: &Args, stdout: &mut dyn Write, stderr: &mut dyn Write) -> i32 {
    let fail =
        |stdout: &mut dyn Write, stderr: &mut dyn Write, code: i32, kind: &str, message: String| {
            let _ = writeln!(stderr, "openwiz: loop plan: {}", esc(&message));
            if args.json {
                let doc = json!({
                    "schema": "openwiz.cli-error.v1", "command": "loop.plan", "exit_code": code,
                    "error": {"kind": kind, "message": message},
                });
                let _ = writeln!(stdout, "{doc}");
            }
            code
        };
    let files = match loop_files::read_paths(&args.operands) {
        Ok(files) => files,
        Err(why) => {
            return fail(
                stdout,
                stderr,
                1,
                "read_failed",
                format!("{why}; nothing was planned"),
            );
        }
    };
    if let Some((id, _)) = args
        .adopt
        .iter()
        .find(|(id, _)| !files.iter().any(|(_, f)| f.id.as_deref() == Some(id)))
    {
        return fail(
            stdout,
            stderr,
            2,
            "usage",
            format!("--adopt names the id {id}, which no file given has; nothing was read"),
        );
    }
    let deadline = Instant::now() + openwiz_core::limits::READ_TIMEOUT;
    let live = match CloudRoomSource::from_path().loop_files_list(deadline) {
        Ok(live) => live,
        Err(e) => {
            return fail(
                stdout,
                stderr,
                1,
                "read_failed",
                format!("room-cli loop list {e}; nothing was planned"),
            );
        }
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
    let project = args.project.as_deref().unwrap_or_default();
    let plan = loop_files::plan(&files, &live, project, &args.adopt, now);
    let code = if plan.items.iter().any(|i| !i.refusals.is_empty()) {
        5
    } else {
        0
    };
    let written = if args.json {
        writeln!(stdout, "{}", report(&plan, project, code))
    } else {
        stdout.write_all(text(&plan).as_bytes())
    };
    if written.is_err() {
        let _ = writeln!(
            stderr,
            "openwiz: loop plan: the output could not be written"
        );
        return 1;
    }
    code
}

fn report(plan: &Plan, project: &str, code: i32) -> Value {
    let items: Vec<Value> = plan.items.iter().map(item_json).collect();
    json!({
        "schema": "openwiz.loop-plan.v1", "command": "plan", "exit_code": code,
        "project": project, "items": items,
        "unmanaged": plan.unmanaged.iter().map(|(l, name)| json!({"loop": l, "name": name})).collect::<Vec<_>>(),
        "orphans": plan.orphans.iter().map(|(l, id)| json!({"loop": l, "id": id})).collect::<Vec<_>>(),
    })
}

fn item_json(item: &PlanItem) -> Value {
    json!({
        "file": item.file, "id": item.id, "action": item.action_word(), "loop": item.loop_id,
        "paused": item.paused,
        "commands": item.commands.iter().map(RoomCommand::to_json).collect::<Vec<_>>(),
        "differences": item.differences.iter().map(|d| json!({"field": d.field, "file": d.file, "live": d.live})).collect::<Vec<_>>(),
        "refusals": item.refusals.iter().map(|r| json!({"file": item.file, "code": r.code, "field": r.field, "message": r.message})).collect::<Vec<_>>(),
        "notes": item.notes,
    })
}

pub(super) fn quoted(word: &str) -> String {
    let mut out = String::from("'");
    for c in word.chars() {
        let s = c.to_string();
        if c == '\n' || esc(&s) == s {
            out.push_str(&s.replace('\'', "'\\''"));
        } else {
            let octal: String = s.bytes().map(|b| format!("\\{b:03o}")).collect();
            out.push_str(&format!("'\"$(printf '{octal}')\"'"));
        }
    }
    out.push('\'');
    out
}

pub(super) fn block(text: &str) -> String {
    text.split('\n').map(esc).collect::<Vec<_>>().join("\n")
}

fn text(plan: &Plan) -> String {
    let mut out = String::new();
    for item in &plan.items {
        let file = esc(&item.file);
        let what = match &item.loop_id {
            Some(l) if item.action == loop_files::Action::None => {
                format!("no change to {}", esc(l))
            }
            Some(l) => format!("{} {}", item.action_word(), esc(l)),
            None => item.action_word(),
        };
        let paused = if item.paused { " (paused)" } else { "" };
        out.push_str(&format!("{file}: {what}{paused}\n"));
        for r in &item.refusals {
            out.push_str(&format!("{file}: {}: {}\n", esc(&r.field), esc(&r.message)));
        }
        for d in &item.differences {
            out.push_str(&format!(
                "{file}: {}: {} -> {}\n",
                d.field,
                esc(&d.live.to_string()),
                esc(&d.file.to_string())
            ));
        }
        for command in &item.commands {
            let argv: Vec<String> = command.argv().iter().map(|a| quoted(a)).collect();
            out.push_str(&format!("  room-cli {}\n", argv.join(" ")));
            for (name, text) in &command.files {
                out.push_str(&format!("  {name}:\n{}", block(text)));
                if !text.ends_with('\n') {
                    out.push('\n');
                }
            }
        }
        for note in &item.notes {
            out.push_str(&format!("{file}: note: {}\n", esc(note)));
        }
    }
    for (l, name) in &plan.unmanaged {
        out.push_str(&format!("unmanaged: {}: {}\n", esc(l), esc(name)));
    }
    for (l, id) in &plan.orphans {
        out.push_str(&format!("no file: {}: {}\n", esc(l), esc(id)));
    }
    out.push_str("Nothing was changed.\n");
    out
}

pub fn run_github_actions(args: &Args, stdout: &mut dyn Write, stderr: &mut dyn Write) -> i32 {
    let fail =
        |stdout: &mut dyn Write, stderr: &mut dyn Write, code: i32, kind: &str, message: String| {
            let _ = writeln!(stderr, "openwiz: loop plan: {}", esc(&message));
            if args.json {
                let doc = json!({
                    "schema": "openwiz.cli-error.v1", "command": "loop.plan", "exit_code": code,
                    "error": {"kind": kind, "message": message},
                });
                let _ = writeln!(stdout, "{doc}");
            }
            code
        };
    let repo_dir_raw = args.repo_dir.as_deref().unwrap_or_default();
    let canonical_repo = match canonical_repo_dir(repo_dir_raw) {
        Ok(dir) => dir,
        Err(why) => {
            return fail(
                stdout,
                stderr,
                1,
                "read_failed",
                format!("{why}; nothing was planned"),
            );
        }
    };
    let harnesses = match load_harnesses(&canonical_repo, args.harnesses.as_deref()) {
        Ok(h) => h,
        Err(why) => {
            return fail(
                stdout,
                stderr,
                1,
                "read_failed",
                format!("{why}; nothing was planned"),
            );
        }
    };
    let entries =
        match read_repo_loop_paths(&canonical_repo, Path::new(repo_dir_raw), &args.operands) {
            Ok(entries) => entries,
            Err(why) => {
                return fail(
                    stdout,
                    stderr,
                    1,
                    "read_failed",
                    format!("{why}; nothing was planned"),
                );
            }
        };
    let workflows = read_workflows(&canonical_repo).ok();
    let mut items = Vec::with_capacity(entries.len());
    let mut unmanaged = Vec::new();
    let mut any_refused = false;
    if let Some(ref wf_map) = workflows {
        for (name, content) in wf_map {
            let has_marker = actions::read_workflow_name(content)
                .as_deref()
                .and_then(openwiz_core::loops::marker::split_marker)
                .is_some();
            if !has_marker {
                unmanaged.push(name.clone());
            }
        }
        unmanaged.sort();
    }
    for entry in &entries {
        if let Some(loop_input) = entry.read.file.as_ref().and_then(to_actions_loop) {
            let req = actions::PlanRequest {
                file: &entry.repo_rel,
                loop_file: &loop_input,
                starter: args.starter.as_deref(),
                harnesses: &harnesses,
                accept_utc: args.utc,
                workflows: workflows.as_ref(),
            };
            match actions::plan(&req) {
                Ok(outcome) => items.push(json!({
                    "file": entry.shown,
                    "id": loop_input.id,
                    "action": outcome.action.word(),
                    "path": outcome.path,
                    "workflow": outcome.workflow,
                    "differences": outcome.differences,
                    "refusals": [],
                })),
                Err(refusal) => {
                    any_refused = true;
                    items.push(json!({
                        "file": entry.shown,
                        "id": loop_input.id,
                        "action": "refused",
                        "path": Value::Null,
                        "workflow": Value::Null,
                        "differences": [],
                        "refusals": [actions_refusal_json(&entry.shown, &refusal)],
                    }));
                }
            }
        } else {
            any_refused = true;
            let refusals: Vec<Value> = entry
                .read
                .refusals
                .iter()
                .map(|r| {
                    json!({
                        "file": entry.shown,
                        "code": r.code,
                        "field": r.field,
                        "message": r.message,
                    })
                })
                .collect();
            items.push(json!({
                "file": entry.shown,
                "id": entry.read.id,
                "action": "refused",
                "path": Value::Null,
                "workflow": Value::Null,
                "differences": [],
                "refusals": refusals,
            }));
        }
    }
    let code = if any_refused { 5 } else { 0 };
    let notes: Vec<&str> = actions::RUNNER_NOTES.to_vec();
    let written = if args.json {
        let doc = json!({
            "schema": "openwiz.loop-github-actions-plan.v1",
            "command": "plan",
            "runner": "github-actions",
            "exit_code": code,
            "repo_dir": repo_dir_raw,
            "items": items,
            "unmanaged": unmanaged,
            "notes": notes,
        });
        writeln!(stdout, "{doc}")
    } else {
        stdout.write_all(github_actions_text(&items, &unmanaged, &notes).as_bytes())
    };
    if written.is_err() {
        let _ = writeln!(
            stderr,
            "openwiz: loop plan: the output could not be written"
        );
        return 1;
    }
    code
}

fn github_actions_text(items: &[Value], unmanaged: &[String], notes: &[&str]) -> String {
    let mut out = String::new();
    for item in items {
        let file = esc(item["file"].as_str().unwrap_or_default());
        let action = item["action"].as_str().unwrap_or("refused");
        if let Some(path) = item["path"].as_str() {
            out.push_str(&format!("{file}: {action} {}\n", esc(path)));
        } else {
            out.push_str(&format!("{file}: {action}\n"));
        }
        for r in item["refusals"].as_array().into_iter().flatten() {
            let field = esc(r["field"].as_str().unwrap_or_default());
            let message = esc(r["message"].as_str().unwrap_or_default());
            out.push_str(&format!("{file}: {field}: {message}\n"));
        }
        for d in item["differences"].as_array().into_iter().flatten() {
            out.push_str(&format!(
                "{file}: difference: {}\n",
                esc(d.as_str().unwrap_or_default())
            ));
        }
        if !matches!(action, "none" | "refused")
            && let Some(wf) = item["workflow"].as_str()
        {
            out.push_str(&block(wf));
            if !wf.ends_with('\n') {
                out.push('\n');
            }
        }
    }
    for wf in unmanaged {
        out.push_str(&format!("unmanaged: {}\n", esc(wf)));
    }
    for note in notes {
        out.push_str(&format!("note: {}\n", esc(note)));
    }
    out.push_str("Nothing was changed.\n");
    out
}

pub(super) struct RepoLoopEntry {
    pub shown: String,
    pub repo_rel: String,
    pub read: loop_files::FileRead,
}

pub(super) fn canonical_repo_dir(repo_dir: &str) -> Result<PathBuf, String> {
    let path = Path::new(repo_dir);
    let meta = fs::metadata(path).map_err(|e| format!("{repo_dir}: {e}"))?;
    if !meta.is_dir() {
        return Err(format!("{repo_dir}: not a directory"));
    }
    fs::canonicalize(path).map_err(|e| format!("{repo_dir}: {e}"))
}

pub(super) fn load_harnesses(
    canonical_repo: &Path,
    explicit: Option<&str>,
) -> Result<BTreeMap<String, actions::HarnessRow>, String> {
    let (path, required) = match explicit {
        Some(p) => (PathBuf::from(p), true),
        None => (canonical_repo.join(".openwiz/harnesses.json"), false),
    };
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if !required && e.kind() == ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    serde_json::from_str(&text)
        .map_err(|e| format!("{}: invalid harness map ({e})", path.display()))
}

pub(super) fn read_workflows(canonical_repo: &Path) -> Result<BTreeMap<String, String>, String> {
    let github_dir = canonical_repo.join(".github");
    match fs::symlink_metadata(&github_dir) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(format!(".github: {e}")),
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => {
            return Err(".github is not a real directory".into());
        }
        Ok(_) => {}
    }
    let wf_dir = github_dir.join("workflows");
    match fs::symlink_metadata(&wf_dir) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(format!(".github/workflows: {e}")),
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => {
            return Err(".github/workflows is not a real directory".into());
        }
        Ok(_) => {}
    }
    let mut workflows = BTreeMap::new();
    let entries = fs::read_dir(&wf_dir).map_err(|e| format!(".github/workflows: {e}"))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!(".github/workflows: {e}"))?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| ".github/workflows contains a non-UTF-8 file name".to_owned())?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|e| format!("{name}: {e}"))?;
        if meta.file_type().is_symlink() {
            return Err(format!(".github/workflows/{name} is a symlink"));
        }
        if !meta.is_file() {
            continue;
        }
        let text =
            fs::read_to_string(&path).map_err(|e| format!(".github/workflows/{name}: {e}"))?;
        workflows.insert(name, text);
    }
    Ok(workflows)
}

pub(super) fn resolve_repo_file(
    canonical_repo: &Path,
    repo_dir: &Path,
    raw: &str,
) -> (PathBuf, String) {
    let path = Path::new(raw);
    let physical = if path.is_absolute() {
        path.to_path_buf()
    } else {
        repo_dir.join(path)
    };
    let raw_rel_ok = !path.is_absolute() && actions::normalize_repo_path(raw).is_some();
    let repo_rel = if !raw_rel_ok && !path.is_absolute() {
        raw.to_owned()
    } else if let Ok(canon) = fs::canonicalize(&physical) {
        if let Ok(stripped) = canon.strip_prefix(canonical_repo) {
            stripped
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/")
        } else {
            format!(
                "../outside/{}",
                path.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("loop.md")
            )
        }
    } else {
        raw.to_owned()
    };
    (physical, repo_rel)
}

pub(super) fn read_one_repo_loop(
    canonical_repo: &Path,
    repo_dir: &Path,
    raw: &str,
) -> Result<RepoLoopEntry, String> {
    let (physical, repo_rel) = resolve_repo_file(canonical_repo, repo_dir, raw);
    let meta = fs::metadata(&physical).map_err(|e| format!("{raw}: {e}"))?;
    if meta.is_dir() {
        return Err(format!("{raw} is a folder, not one loop file"));
    }
    let read = loop_files::read_loop_path(&physical).map_err(|e| format!("{raw}: {e}"))?;
    Ok(RepoLoopEntry {
        shown: raw.to_owned(),
        repo_rel,
        read,
    })
}

fn read_repo_loop_paths(
    canonical_repo: &Path,
    repo_dir: &Path,
    paths: &[String],
) -> Result<Vec<RepoLoopEntry>, String> {
    let mut out = Vec::new();
    for raw in paths {
        let (physical, _) = resolve_repo_file(canonical_repo, repo_dir, raw);
        let meta = fs::metadata(&physical).map_err(|e| format!("{raw}: {e}"))?;
        if !meta.is_dir() {
            out.push(read_one_repo_loop(canonical_repo, repo_dir, raw)?);
            continue;
        }
        let mut folder =
            loop_files::read_loop_folder(&physical, false).map_err(|e| format!("{raw}: {e}"))?;
        for (name, refusal) in folder.refusals {
            if let Some((_, read)) = folder.files.iter_mut().find(|(n, _)| *n == name) {
                read.refusals.push(refusal);
                read.file = None;
            }
        }
        let prefix = raw.strip_suffix('/').unwrap_or(raw);
        for (name, read) in folder.files {
            let shown = format!("{prefix}/{name}");
            let (_, repo_rel) = resolve_repo_file(canonical_repo, repo_dir, &shown);
            out.push(RepoLoopEntry {
                shown,
                repo_rel,
                read,
            });
        }
    }
    Ok(out)
}

pub(super) fn to_actions_loop(file: &loop_files::LoopFile) -> Option<actions::LoopInput> {
    let get = |key: &str| file.frontmatter.get(key);
    let text = |v: &Value| v.as_str().map(str::to_owned);
    let trigger = get("trigger")?;
    let trigger = if let Some(cron) = trigger.get("cron") {
        actions::Trigger::Cron {
            cron: text(cron)?,
            timezone: text(trigger.get("timezone")?)?,
        }
    } else if let Some(at) = trigger.get("at") {
        actions::Trigger::At(text(at)?)
    } else if let Some(delay) = trigger.get("in") {
        actions::Trigger::In(text(delay)?)
    } else {
        trigger.get("webhook")?;
        actions::Trigger::Webhook
    };
    let check = match get("check") {
        None => None,
        Some(c) => Some(actions::Check {
            run: text(c.get("run")?)?,
            timeout: c.get("timeout")?.as_i64()?,
            text: file.check.clone()?,
        }),
    };
    let agent = match get("agent") {
        None => None,
        Some(a) => Some(actions::Agent {
            provider: text(a.get("provider")?)?,
            model: text(a.get("model")?)?,
            reasoning: text(a.get("reasoning")?)?,
        }),
    };
    let secrets = match get("secrets") {
        None => actions::Secrets::List(Vec::new()),
        Some(Value::Array(items)) => {
            actions::Secrets::List(items.iter().map(text).collect::<Option<_>>()?)
        }
        Some(_) => actions::Secrets::All,
    };
    let params = file
        .params
        .iter()
        .map(|(k, v)| {
            let s = match v {
                loop_files::PlanParam::Str(s) | loop_files::PlanParam::Int(s) => s.clone(),
            };
            (k.clone(), s)
        })
        .collect();
    Some(actions::LoopInput {
        id: text(get("id")?)?,
        name: text(get("name")?)?,
        trigger,
        check,
        new_thread: get("thread")?.as_str()? == "new",
        agent,
        secrets,
        params,
        body: file.body.clone(),
    })
}

pub(super) fn actions_refusal_json(file: &str, refusal: &actions::Refusal) -> Value {
    json!({
        "file": file,
        "code": refusal.code,
        "field": refusal.field,
        "message": refusal.message,
    })
}
