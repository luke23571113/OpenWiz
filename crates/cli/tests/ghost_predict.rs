#[allow(
    dead_code,
    reason = "shared fake server; this test uses start and hits"
)]
#[path = "../../../tests/fake-model-server/server.rs"]
mod fake_model_server;
#[allow(dead_code, reason = "shared helper; this test uses only validate")]
#[path = "../../../tests/support/schema.rs"]
mod schema;

use std::fs;
use std::io::{BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpStream};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use openwiz_cli::ghost::engine::GhostEngine;
use openwiz_cli::ghost::http::{bind_loopback, serve_with_shutdown};
use openwiz_cli::ghost::pairing::PairingStore;
use openwiz_cli::ghost::protocol::{
    ContextPack, ConversationContext, OpenWork, SkillContext, SpecEntry, TicketEntry, Turn,
    TurnRole,
};
use openwiz_cli::ghost::stdio::run_stdio;
use serde_json::{Value, json};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempDir(PathBuf);
impl TempDir {
    fn new(label: &str) -> Self {
        let n = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ow-4043-{label}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn read_json(rel: &str) -> Value {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    serde_json::from_str(&fs::read_to_string(root.join(rel)).unwrap()).unwrap()
}

fn assert_valid(root: &Value, def: &str, value: &Value) {
    let mut wrapped = root.clone();
    wrapped
        .as_object_mut()
        .unwrap()
        .insert("$ref".into(), format!("#/$defs/{def}").into());
    let errs = schema::validate(&wrapped, value);
    assert!(
        errs.is_empty(),
        "{def} invalid: {}\n{value}",
        errs.join("\n")
    );
}

fn send_http(port: u16, raw: &str) -> (u16, String, String) {
    let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    s.write_all(raw.as_bytes()).unwrap();
    let mut resp = String::new();
    s.read_to_string(&mut resp).unwrap();
    let (head, body) = resp.split_once("\r\n\r\n").unwrap();
    let st = head
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    (st, head.to_owned(), body.to_owned())
}

fn post(
    port: u16,
    path: &str,
    host: &str,
    origin: &str,
    tok: Option<&str>,
    body: &str,
) -> (u16, Value) {
    let auth = tok
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let (st, _, raw) = send_http(port, &req);
    (st, serde_json::from_str(&raw).unwrap())
}

struct Server {
    port: u16,
    engine: Arc<Mutex<GhostEngine>>,
    shutdown: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}
impl Server {
    fn start(engine: GhostEngine) -> Self {
        let listener = bind_loopback(0).unwrap();
        let addr = listener.local_addr().unwrap();
        assert_eq!(addr.ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));
        let (engine, shutdown) = (
            Arc::new(Mutex::new(engine)),
            Arc::new(AtomicBool::new(false)),
        );
        let (e2, s2) = (Arc::clone(&engine), Arc::clone(&shutdown));
        let handle = thread::spawn(move || {
            let _ = serve_with_shutdown(listener, e2, s2);
        });
        Self {
            port: addr.port(),
            engine,
            shutdown,
            handle: Some(handle),
        }
    }
    fn pair(&self, origin: &str) -> String {
        let code = self
            .engine
            .lock()
            .unwrap()
            .pairing_mut()
            .issue_code()
            .unwrap();
        let host = format!("127.0.0.1:{}", self.port);
        let body = json!({"code": code, "surface": "t3-code"}).to_string();
        let (st, resp) = post(self.port, "/ghost/v1/pair", &host, origin, None, &body);
        assert_eq!(st, 200, "pair failed: {resp}");
        resp["token"].as_str().unwrap().to_owned()
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn stdio_predict(pack: ContextPack, id: &str, surface: &str) -> Value {
    let mut engine = GhostEngine::with_context_pack(pack, PairingStore::in_memory());
    let input = format!(
        "{}\n",
        json!({"id": id, "route": "predict", "body": {"surface": surface}})
    );
    let mut out = Vec::new();
    run_stdio(&mut engine, &mut BufReader::new(input.as_bytes()), &mut out).unwrap();
    serde_json::from_str(String::from_utf8(out).unwrap().trim()).unwrap()
}

fn cli_predict(state: &Path, empty_path: &Path, surface: &str) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_openwiz"))
        .args(["ghost", "--stdio"])
        .env("OPENWIZ_STATE_DIR", state)
        .env("PATH", empty_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let line = format!(
        "{}\n",
        json!({"id": "c1", "route": "predict", "body": {"surface": surface}})
    );
    child
        .stdin
        .take()
        .unwrap()
        .write_all(line.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "ghost --stdio failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_str(String::from_utf8(out.stdout).unwrap().trim()).unwrap()
}

#[test]
fn predict_ranks_synthetic_sources_and_blank_fallback_over_http_and_stdio() {
    let schema = read_json("contracts/next-prompt.v1.schema.json");
    let decision_pack: ContextPack =
        serde_json::from_value(read_json("contracts/fixtures/ghost/context-pack.json")).unwrap();
    let srv = Server::start(GhostEngine::with_context_pack(
        decision_pack.clone(),
        PairingStore::in_memory(),
    ));
    let tok = srv.pair("https://openwiz.dev");
    let host = format!("127.0.0.1:{}", srv.port);
    let (st, resp) = post(
        srv.port,
        "/ghost/v1/predict",
        &host,
        "https://openwiz.dev",
        Some(&tok),
        r#"{"surface":"t3-code"}"#,
    );
    assert_eq!(st, 200, "http predict failed: {resp}");
    assert_valid(&schema, "predict_response", &resp);
    assert_eq!(resp["prediction"]["source"], "open_decision_request");
    assert_eq!(resp["prediction"]["prompt"], "J1 all recs");

    let s1 = stdio_predict(decision_pack, "r1", "cli");
    assert_eq!(
        (
            s1["status"].as_u64(),
            s1["body"]["prediction"]["source"].as_str()
        ),
        (Some(200), Some("open_decision_request"))
    );
    assert_valid(&schema, "predict_response", &s1["body"]);

    let mut states_pack = ContextPack::empty("ctx-states");
    states_pack.open_work = OpenWork {
        specs: vec![SpecEntry {
            number: 12,
            title: "seat billing spec".into(),
        }],
        tickets: vec![TicketEntry {
            number: 42,
            title: "magic-link sign-in".into(),
            action: "approve #42 and merge".into(),
        }],
        grills: Vec::new(),
    };
    let s2 = stdio_predict(states_pack, "r2", "t3-code");
    assert_valid(&schema, "predict_response", &s2["body"]);
    assert_eq!(s2["body"]["prediction"]["source"], "factory_states");
    assert_eq!(s2["body"]["prediction"]["prompt"], "approve #42 and merge");

    let mut ask_pack = ContextPack::empty("ctx-ask");
    ask_pack.conversation = ConversationContext {
        session_id: "thr_syn_02".into(),
        agent: "orchestrator".into(),
        turns: vec![
            Turn {
                role: TurnRole::User,
                text: "Continue the sample plan.".into(),
                asks_user: false,
            },
            Turn {
                role: TurnRole::Agent,
                text: "Agent reply must never count as owner ask.".into(),
                asks_user: false,
            },
        ],
    };
    let s3 = stdio_predict(ask_pack, "r3", "openwiz-app");
    assert_valid(&schema, "predict_response", &s3["body"]);
    assert_eq!(s3["body"]["prediction"]["source"], "recent_owner_ask");
    assert_eq!(
        s3["body"]["prediction"]["prompt"],
        "Continue the sample plan."
    );

    let mut blank_pack = ContextPack::empty("ctx-empty");
    blank_pack.skill = SkillContext {
        phrases: vec!["Ask anything".into(), "force push now".into()],
        tone: "short".into(),
        never_suggest: vec!["force push".into()],
    };
    let s4 = stdio_predict(blank_pack, "r4", "other");
    assert_valid(&schema, "predict_response", &s4["body"]);
    assert_eq!(
        s4["body"],
        json!({"schema": "openwiz.next-prompt.v1", "prediction": null})
    );
}

#[test]
fn predict_enforces_pairing_host_origin_and_strict_request_shape() {
    let schema = read_json("contracts/next-prompt.v1.schema.json");
    let srv = Server::start(GhostEngine::with_context_pack(
        ContextPack::empty("ctx-sec"),
        PairingStore::in_memory(),
    ));
    let tok = srv.pair("http://localhost:3000");
    let host = format!("127.0.0.1:{}", srv.port);
    let ok = "http://localhost:3000";

    for (h, o, t, want_st, want_code) in [
        (host.as_str(), ok, None, 401, "missing_token"),
        (host.as_str(), ok, Some("bad-token"), 401, "invalid_token"),
        (
            "evil.example.com",
            ok,
            Some(tok.as_str()),
            403,
            "host_not_allowed",
        ),
        (
            host.as_str(),
            "https://evil.example.com",
            Some(tok.as_str()),
            403,
            "origin_not_allowed",
        ),
    ] {
        let (st, r) = post(
            srv.port,
            "/ghost/v1/predict",
            h,
            o,
            t,
            r#"{"surface":"t3-code"}"#,
        );
        assert_eq!(
            (st, r["refusal"]["code"].as_str()),
            (want_st, Some(want_code))
        );
    }
    let pre = format!("OPTIONS /ghost/v1/predict HTTP/1.1\r\nHost: {host}\r\nOrigin: {ok}\r\n\r\n");
    let (st, head, _) = send_http(srv.port, &pre);
    assert_eq!(st, 204);
    assert!(head.contains("Access-Control-Allow-Origin: http://localhost:3000"));

    for bad in [
        r#"{}"#,
        r#"{"surface":"remote"}"#,
        r#"{"surface":"t3-code","prefix":"draft"}"#,
        r#"{"surface":"t3-code","context":{"question":"which?"}}"#,
    ] {
        let (st, r) = post(srv.port, "/ghost/v1/predict", &host, ok, Some(&tok), bad);
        assert_eq!(
            (st, r["refusal"]["code"].as_str()),
            (400, Some("invalid_request")),
            "bad={bad} r={r}"
        );
    }
    for surface in ["openwiz-app", "t3-code", "bb-plugin", "cli", "other"] {
        let body = json!({"surface": surface}).to_string();
        let (st, r) = post(srv.port, "/ghost/v1/predict", &host, ok, Some(&tok), &body);
        assert_eq!(st, 200, "surface {surface}: {r}");
        assert_valid(&schema, "predict_response", &r);
    }
}

#[test]
fn predict_blocks_non_loopback_calls_and_handles_local_files_and_model_tier() {
    let schema = read_json("contracts/next-prompt.v1.schema.json");
    let tmp = TempDir::new("local");
    let (state, empty_bin) = (tmp.0.join("state"), tmp.0.join("empty-bin"));
    let ghost = state.join("ghost");
    for sub in ["decisions", "feed", "states"] {
        fs::create_dir_all(ghost.join(sub)).unwrap();
    }
    fs::create_dir_all(&empty_bin).unwrap();

    let sentinel = ghost.join("keep.txt");
    fs::write(&sentinel, b"owner-sentinel-bytes").unwrap();
    fs::write(ghost.join("feed/bad.json"), b"{corrupt").unwrap();
    fs::write(
        ghost.join("decisions/00-closed.json"),
        r#"{"id":"D0","question":"Old?","recommendation":"old","status":"resolved"}"#,
    )
    .unwrap();
    let outside = tmp.0.join("outside.json");
    fs::write(&outside, r#"{"subject":"secret","status":"blocked"}"#).unwrap();
    symlink(&outside, ghost.join("states/link.json")).unwrap();

    for bad_url in [
        "https://api.example.com",
        "http://198.51.100.1:8080",
        "http://0.0.0.0:8080",
        "http://localhost.evil.example:8080",
        "http://user:pass@127.0.0.1:8080",
    ] {
        fs::write(
            ghost.join("settings.json"),
            json!({"model_base_url": bad_url, "confidence_threshold": 0.90}).to_string(),
        )
        .unwrap();
        let started = Instant::now();
        let r = cli_predict(&state, &empty_bin, "t3-code");
        assert!(started.elapsed().as_secs() < 5);
        assert_eq!(
            (r["status"].as_u64(), &r["body"]["prediction"]),
            (Some(200), &Value::Null)
        );
        assert_valid(&schema, "predict_response", &r["body"]);
    }
    assert_eq!(fs::read(&sentinel).unwrap(), b"owner-sentinel-bytes");

    fs::remove_file(ghost.join("feed/bad.json")).unwrap();
    fs::write(ghost.join("feed/01.json"), json!({"summary":"Sample build","action":"Summarize the latest sample factory update.","urgent":false}).to_string()).unwrap();
    let idle = fake_model_server::start(0, "Ask anything", 0.95, false);
    fs::write(
        ghost.join("settings.json"),
        json!({"model_base_url": idle.url, "confidence_threshold": 0.30}).to_string(),
    )
    .unwrap();
    let r = cli_predict(&state, &empty_bin, "t3-code");
    assert_valid(&schema, "predict_response", &r["body"]);
    assert_eq!(r["body"]["prediction"]["source"], "factory_feed");
    assert_eq!(
        r["body"]["prediction"]["prompt"],
        "Summarize the latest sample factory update."
    );
    assert_eq!(idle.hits.lock().unwrap().len(), 0);
    assert_eq!(fs::read(&sentinel).unwrap(), b"owner-sentinel-bytes");

    let live = fake_model_server::start(0, "Review the sample release notes.", 0.92, false);
    fs::write(
        ghost.join("settings.json"),
        json!({"model_base_url": live.url, "confidence_threshold": 0.90}).to_string(),
    )
    .unwrap();
    let r = cli_predict(&state, &empty_bin, "t3-code");
    assert_valid(&schema, "predict_response", &r["body"]);
    assert_eq!(r["body"]["prediction"]["source"], "factory_feed");
    assert_eq!(
        r["body"]["prediction"]["prompt"],
        "Review the sample release notes."
    );
    assert_eq!(live.hits.lock().unwrap().len(), 1);

    let placeholder = fake_model_server::start(0, "Ask anything", 0.95, false);
    fs::write(
        ghost.join("settings.json"),
        json!({"model_base_url": placeholder.url, "confidence_threshold": 0.90}).to_string(),
    )
    .unwrap();
    let r = cli_predict(&state, &empty_bin, "t3-code");
    assert_valid(&schema, "predict_response", &r["body"]);
    assert_eq!(r["body"]["prediction"], Value::Null);
}
