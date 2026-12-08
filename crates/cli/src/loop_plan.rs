use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::Write;
use std::path::{Component, Path};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use openwiz_adapter_cloudroom::loop_files::{
    self, LoopFile, Plan, PlanItem, PlanParam, RoomCommand,
};
use openwiz_adapter_cloudroom::source::CloudRoomSource;
use openwiz_core::loops::marker::split_marker;
use openwiz_core::loops::t3::{
    self, T3Agent, T3ApplyingThread, T3Check, T3Context, T3ExistingTask, T3LoopInput, T3ParamValue,
    T3PlanOutcome, T3Schedule, T3Secrets, T3ThreadKind, T3Trigger,
};
use serde::Deserialize;
use serde::de::{self, Deserializer, MapAccess, Visitor};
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawT3Context {
    list: RawT3List,
    #[serde(default)]
    server: Option<RawT3Server>,
    thread: RawT3Thread,
    project_root: String,
    state: String,
    #[serde(default)]
    now: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawT3List {
    tasks: Vec<RawT3Task>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawT3Server {
    #[serde(rename = "timeZone", default)]
    time_zone: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawT3Thread {
    id: String,
    provider: String,
    model: String,
    #[serde(default)]
    reasoning: Option<String>,
}

struct RawT3Task {
    scheduled_task_id: String,
    title: String,
    prompt: String,
    bound_thread_id: Option<String>,
    fresh_session: bool,
    schedule: T3Schedule,
}

impl<'de> Deserialize<'de> for RawT3Task {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct TaskVisitor;
        impl<'de> Visitor<'de> for TaskVisitor {
            type Value = RawT3Task;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a T3 scheduled task object")
            }

            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                let mut seen = BTreeSet::new();
                let mut scheduled_task_id: Option<String> = None;
                let mut title: Option<String> = None;
                let mut prompt: Option<String> = None;
                let mut bound_thread_id: Option<Option<String>> = None;
                let mut fresh_session: Option<bool> = None;
                let mut schedule: Option<T3Schedule> = None;
                while let Some(key) = map.next_key::<String>()? {
                    if !seen.insert(key.clone()) {
                        return Err(de::Error::custom(format!("duplicate task key {key}")));
                    }
                    match key.as_str() {
                        "scheduledTaskId" => scheduled_task_id = Some(map.next_value()?),
                        "title" => title = Some(map.next_value()?),
                        "prompt" => prompt = Some(map.next_value()?),
                        "boundThreadId" => bound_thread_id = Some(map.next_value()?),
                        "freshSession" => fresh_session = Some(map.next_value()?),
                        "schedule" => schedule = Some(map.next_value()?),
                        _ => {
                            let _: de::IgnoredAny = map.next_value()?;
                        }
                    }
                }
                Ok(RawT3Task {
                    scheduled_task_id: scheduled_task_id
                        .ok_or_else(|| de::Error::missing_field("scheduledTaskId"))?,
                    title: title.ok_or_else(|| de::Error::missing_field("title"))?,
                    prompt: prompt.ok_or_else(|| de::Error::missing_field("prompt"))?,
                    bound_thread_id: bound_thread_id
                        .ok_or_else(|| de::Error::missing_field("boundThreadId"))?,
                    fresh_session: fresh_session
                        .ok_or_else(|| de::Error::missing_field("freshSession"))?,
                    schedule: schedule.ok_or_else(|| de::Error::missing_field("schedule"))?,
                })
            }
        }
        deserializer.deserialize_map(TaskVisitor)
    }
}

fn validate_state_path(state: &str) -> Result<(), String> {
    if state.is_empty()
        || state.starts_with('/')
        || state.ends_with('/')
        || state.chars().any(char::is_control)
    {
        return Err("state must be a non-empty relative path".to_owned());
    }
    let path = Path::new(state);
    if path.components().any(|c| {
        matches!(
            c,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    }) {
        return Err("state must stay inside project_root".to_owned());
    }
    Ok(())
}

fn read_t3_context(path: &str) -> Result<(T3Context, std::path::PathBuf), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let raw: RawT3Context =
        serde_json::from_str(&text).map_err(|e| format!("{path}: invalid T3 context JSON: {e}"))?;
    if raw.project_root.is_empty() || raw.project_root.chars().any(char::is_control) {
        return Err(format!("{path}: project_root must be a non-empty path"));
    }
    validate_state_path(&raw.state).map_err(|why| format!("{path}: {why}"))?;
    if raw.thread.id.is_empty() || raw.thread.provider.is_empty() || raw.thread.model.is_empty() {
        return Err(format!(
            "{path}: thread.id, thread.provider and thread.model must be non-empty"
        ));
    }
    if raw.thread.reasoning.as_deref().is_some_and(str::is_empty) {
        return Err(format!("{path}: thread.reasoning must not be empty"));
    }
    let server_time_zone = raw.server.and_then(|s| s.time_zone);
    if server_time_zone.as_deref().is_some_and(str::is_empty) {
        return Err(format!("{path}: server.timeZone must not be empty"));
    }
    let root_path = std::fs::canonicalize(&raw.project_root)
        .map_err(|e| format!("{path}: project_root {}: {e}", raw.project_root))?;
    if !root_path.is_dir() {
        return Err(format!("{path}: project_root is not a directory"));
    }
    let (now_utc_secs, now_subsec_nanos) = match raw.now {
        Some(now_str) => t3::parse_rfc3339_instant(&now_str)
            .ok_or_else(|| format!("{path}: now must be a valid RFC 3339 timestamp"))?,
        None => {
            let d = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| format!("{path}: system clock precedes UNIX_EPOCH"))?;
            (
                i64::try_from(d.as_secs()).unwrap_or(i64::MAX),
                d.subsec_nanos(),
            )
        }
    };
    let mut tasks = Vec::with_capacity(raw.list.tasks.len());
    for task in raw.list.tasks {
        if task.scheduled_task_id.is_empty()
            || task.bound_thread_id.as_deref().is_some_and(str::is_empty)
        {
            return Err(format!("{path}: task id fields must be non-empty"));
        }
        if !t3::valid_schedule(&task.schedule) {
            return Err(format!(
                "{path}: task {} has an invalid schedule",
                task.scheduled_task_id
            ));
        }
        tasks.push(T3ExistingTask {
            scheduled_task_id: task.scheduled_task_id,
            title: task.title,
            prompt: task.prompt,
            bound_thread_id: task.bound_thread_id,
            fresh_session: task.fresh_session,
            schedule: task.schedule,
        });
    }
    let ctx = T3Context {
        server_time_zone,
        thread: T3ApplyingThread {
            id: raw.thread.id,
            provider: raw.thread.provider,
            model: raw.thread.model,
            reasoning: raw.thread.reasoning,
        },
        state: raw.state,
        now_utc_secs,
        now_subsec_nanos,
        tasks,
    };
    Ok((ctx, root_path))
}

fn project_relative_path(file: &str, canonical_root: &Path) -> Result<String, String> {
    let canonical_file = std::fs::canonicalize(file).map_err(|e| format!("{file}: {e}"))?;
    let rel = canonical_file
        .strip_prefix(canonical_root)
        .map_err(|_| format!("{file}: loop file is outside project_root"))?;
    let mut parts = Vec::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(s) => {
                parts.push(
                    s.to_str()
                        .ok_or_else(|| format!("{file}: path is not valid UTF-8"))?,
                );
            }
            _ => return Err(format!("{file}: invalid relative path inside project_root")),
        }
    }
    if parts.is_empty() {
        return Err(format!("{file}: loop file path cannot be project_root"));
    }
    Ok(parts.join("/"))
}

fn to_t3_input(file: &LoopFile, file_rel: String) -> Option<T3LoopInput> {
    let get = |k: &str| file.frontmatter.get(k);
    let id = get("id")?.as_str()?.to_owned();
    let name = get("name")?.as_str()?.to_owned();
    let trig = get("trigger")?;
    let trigger = if let Some(cron) = trig.get("cron").and_then(Value::as_str) {
        T3Trigger::Cron {
            expr: cron.to_owned(),
            timezone: trig.get("timezone")?.as_str()?.to_owned(),
        }
    } else if let Some(at) = trig.get("at").and_then(Value::as_str) {
        T3Trigger::At(at.to_owned())
    } else if let Some(delay) = trig.get("in").and_then(Value::as_str) {
        T3Trigger::In(delay.to_owned())
    } else {
        trig.get("webhook")?;
        T3Trigger::Webhook
    };
    let thread = match get("thread")?.as_str()? {
        "same" => T3ThreadKind::Same,
        "new" => T3ThreadKind::New,
        _ => return None,
    };
    let agent = match get("agent") {
        Some(a) => Some(T3Agent {
            provider: a.get("provider")?.as_str()?.to_owned(),
            model: a.get("model")?.as_str()?.to_owned(),
            reasoning: a.get("reasoning")?.as_str()?.to_owned(),
        }),
        None => None,
    };
    let secrets = match get("secrets") {
        Some(Value::String(s)) if s == "all" => T3Secrets::All,
        Some(Value::Array(items)) if items.is_empty() => T3Secrets::Empty,
        Some(Value::Array(_)) => T3Secrets::Named,
        None => T3Secrets::Empty,
        _ => return None,
    };
    let params = file
        .params
        .iter()
        .map(|(k, v)| {
            let val = match v {
                PlanParam::Str(s) => T3ParamValue::Str(s.clone()),
                PlanParam::Int(n) => T3ParamValue::Int(n.clone()),
            };
            (k.clone(), val)
        })
        .collect();
    let check = match (get("check"), &file.check) {
        (Some(c), Some(text)) => Some(T3Check {
            run: c.get("run")?.as_str()?.to_owned(),
            timeout: c.get("timeout")?.as_u64()?,
            text: text.clone(),
        }),
        (None, None) => None,
        _ => return None,
    };
    Some(T3LoopInput {
        id,
        name,
        file_rel,
        trigger,
        thread,
        agent,
        secrets,
        params,
        body: file.body.clone(),
        check,
    })
}

pub fn run_t3(args: &Args, stdout: &mut dyn Write, stderr: &mut dyn Write) -> i32 {
    let fail = |stdout: &mut dyn Write, stderr: &mut dyn Write, message: String| {
        let _ = writeln!(stderr, "openwiz: loop plan: {}", esc(&message));
        if args.json {
            let doc = json!({
                "schema": "openwiz.cli-error.v1",
                "command": "loop.plan",
                "exit_code": 1,
                "error": {"kind": "read_failed", "message": message},
            });
            let _ = writeln!(stdout, "{doc}");
        }
        1
    };
    let Some(context_path) = args.context.as_deref() else {
        return fail(
            stdout,
            stderr,
            "missing --context path; nothing was planned".into(),
        );
    };
    let (ctx, canonical_root) = match read_t3_context(context_path) {
        Ok(loaded) => loaded,
        Err(why) => return fail(stdout, stderr, format!("{why}; nothing was planned")),
    };
    let mut files = match loop_files::read_paths(&args.operands) {
        Ok(files) => files,
        Err(why) => return fail(stdout, stderr, format!("{why}; nothing was planned")),
    };
    let mut rel_paths = Vec::with_capacity(files.len());
    for (file_display, _) in &files {
        match project_relative_path(file_display, &canonical_root) {
            Ok(rel) => rel_paths.push(rel),
            Err(why) => return fail(stdout, stderr, format!("{why}; nothing was planned")),
        }
    }
    let mut id_counts: BTreeMap<String, usize> = BTreeMap::new();
    for (_, read) in &files {
        if let Some(id) = &read.id {
            *id_counts.entry(id.clone()).or_insert(0) += 1;
        }
    }
    for (_, read) in &mut files {
        if let Some(id) = read.id.clone()
            && id_counts.get(&id).copied().unwrap_or(0) > 1
            && !read.refusals.iter().any(|r| r.code == "duplicate-id")
        {
            read.refusals.push(loop_files::Refusal {
                code: "duplicate-id",
                field: "id".to_owned(),
                message: format!("another file in this run already has id {id}"),
            });
            read.file = None;
        }
    }

    let mut items = Vec::with_capacity(files.len());
    let mut seen_ids = BTreeSet::new();
    let mut any_refused = false;

    for ((file_display, read), file_rel) in files.into_iter().zip(rel_paths) {
        if let Some(id) = &read.id {
            seen_ids.insert(id.clone());
        }
        if !read.refusals.is_empty() || read.file.is_none() {
            any_refused = true;
            let refusals: Vec<Value> = read
                .refusals
                .iter()
                .map(|r| {
                    json!({
                        "file": file_display,
                        "code": r.code,
                        "field": r.field,
                        "message": r.message,
                    })
                })
                .collect();
            items.push(json!({
                "file": file_display,
                "id": read.id,
                "action": "refused",
                "schedule_task": Value::Null,
                "unchanged": Value::Null,
                "refusals": refusals,
                "notes": [],
            }));
            continue;
        }
        let loop_file = read.file.expect("checked above");
        let Some(input) = to_t3_input(&loop_file, file_rel) else {
            return fail(
                stdout,
                stderr,
                format!(
                    "{file_display}: valid loop file could not map to T3 inputs; nothing was planned"
                ),
            );
        };
        let planned = t3::plan(&input, &ctx);
        let item = match planned.outcome {
            T3PlanOutcome::Create(task) => json!({
                "file": file_display,
                "id": input.id,
                "action": "create",
                "schedule_task": serde_json::to_value(task).expect("serialize create"),
                "unchanged": Value::Null,
                "refusals": [],
                "notes": planned.notes,
            }),
            T3PlanOutcome::Update(task) => json!({
                "file": file_display,
                "id": input.id,
                "action": "update",
                "schedule_task": serde_json::to_value(task).expect("serialize update"),
                "unchanged": Value::Null,
                "refusals": [],
                "notes": planned.notes,
            }),
            T3PlanOutcome::Unchanged(task_id) => json!({
                "file": file_display,
                "id": input.id,
                "action": "unchanged",
                "schedule_task": Value::Null,
                "unchanged": task_id,
                "refusals": [],
                "notes": planned.notes,
            }),
            T3PlanOutcome::Refused(refusals) => {
                any_refused = true;
                let list: Vec<Value> = refusals
                    .into_iter()
                    .map(|r| {
                        json!({
                            "file": file_display,
                            "code": r.code,
                            "field": r.field,
                            "message": r.message,
                        })
                    })
                    .collect();
                json!({
                    "file": file_display,
                    "id": input.id,
                    "action": "refused",
                    "schedule_task": Value::Null,
                    "unchanged": Value::Null,
                    "refusals": list,
                    "notes": [],
                })
            }
        };
        items.push(item);
    }

    let unmanaged = t3::unmanaged_task_ids(&ctx.tasks);
    let orphans: Vec<Value> = ctx
        .tasks
        .iter()
        .filter_map(|t| {
            let (id, _) = split_marker(&t.title)?;
            (!seen_ids.contains(id)).then(|| json!({"task": t.scheduled_task_id, "id": id}))
        })
        .collect();
    let code = if any_refused { 5 } else { 0 };
    let report = json!({
        "schema": "openwiz.loop-plan-t3.v1",
        "command": "plan",
        "runner": "t3",
        "exit_code": code,
        "items": items,
        "unmanaged": unmanaged,
        "orphans": orphans,
    });
    let written = if args.json {
        writeln!(stdout, "{report}")
    } else {
        stdout.write_all(t3_text(&report).as_bytes())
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

fn t3_text(report: &Value) -> String {
    let mut out = String::new();
    for item in report["items"].as_array().into_iter().flatten() {
        let file = esc(item["file"].as_str().unwrap_or_default());
        let action = item["action"].as_str().unwrap_or_default();
        match action {
            "unchanged" => {
                let id = esc(item["unchanged"].as_str().unwrap_or_default());
                out.push_str(&format!("{file}: no change to {id}\n"));
            }
            "update" => {
                let id = esc(item["schedule_task"]["scheduledTaskId"]
                    .as_str()
                    .unwrap_or_default());
                out.push_str(&format!("{file}: update {id}\n"));
                out.push_str(&format!(
                    "  schedule_task: {}\n",
                    block(&item["schedule_task"].to_string())
                ));
            }
            "create" => {
                out.push_str(&format!("{file}: create\n"));
                out.push_str(&format!(
                    "  schedule_task: {}\n",
                    block(&item["schedule_task"].to_string())
                ));
            }
            _ => {
                out.push_str(&format!("{file}: refused\n"));
                for r in item["refusals"].as_array().into_iter().flatten() {
                    out.push_str(&format!(
                        "{file}: {}: {}\n",
                        esc(r["field"].as_str().unwrap_or_default()),
                        esc(r["message"].as_str().unwrap_or_default()),
                    ));
                }
            }
        }
        for note in item["notes"].as_array().into_iter().flatten() {
            out.push_str(&format!(
                "{file}: note: {}\n",
                esc(note.as_str().unwrap_or_default())
            ));
        }
    }
    for task_id in report["unmanaged"].as_array().into_iter().flatten() {
        out.push_str(&format!(
            "unmanaged: {}\n",
            esc(task_id.as_str().unwrap_or_default())
        ));
    }
    for orphan in report["orphans"].as_array().into_iter().flatten() {
        out.push_str(&format!(
            "no file: {}: {}\n",
            esc(orphan["task"].as_str().unwrap_or_default()),
            esc(orphan["id"].as_str().unwrap_or_default()),
        ));
    }
    out.push_str("Nothing was changed.\n");
    out
}
