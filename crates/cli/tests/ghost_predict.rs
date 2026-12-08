#[allow(
    dead_code,
    reason = "shared fake server; this test uses start and hits"
)]
#[path = "../../../tests/fake-model-server/server.rs"]
mod fake_model_server;

use std::fs;
use std::io::{BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpStream};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use openwiz_cli::ghost::context::ContextStore;
use openwiz_cli::ghost::engine::GhostEngine;
use openwiz_cli::ghost::http::{bind_loopback, serve_with_shutdown};
use openwiz_cli::ghost::pairing::PairingStore;
use openwiz_cli::ghost::predict::{handle_with_dir, parse_loopback_endpoint};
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

fn write_json(path: PathBuf, value: Value) {
    fs::write(path, value.to_string()).unwrap();
}

fn assert_response(value: &Value) {
    let obj = value.as_object().expect("response object");
    assert_eq!(obj.len(), 2, "{value}");
    assert_eq!(obj["schema"], "openwiz.next-prompt.v1");
    let pred = obj.get("prediction").expect("prediction");
    if pred.is_null() {
        return;
    }
    let p = pred.as_object().expect("prediction object");
    assert_eq!(p.len(), 4, "{value}");
    let id = p["id"].as_str().expect("id");
    assert!(!id.is_empty());
    assert!(
        id.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    );
    let prompt = p["prompt"].as_str().expect("prompt").trim();
    assert!(!prompt.is_empty() && !prompt.eq_ignore_ascii_case("ask anything"));
    let src = p["source"].as_str().expect("source");
    assert!(matches!(
        src,
        "open_decision_request" | "factory_feed" | "factory_states" | "recent_owner_ask"
    ));
    let conf = p["confidence"].as_f64().expect("confidence");
    assert!(conf.is_finite() && (0.30..=1.0).contains(&conf));
}

fn assert_pred(value: &Value, src: &str, prompt: &str) {
    assert_response(value);
    assert_eq!(value["prediction"]["source"], src, "{value}");
    assert_eq!(value["prediction"]["prompt"], prompt, "{value}");
}

fn send_http(port: u16, raw: &str) -> (u16, String, String) {
    let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    s.write_all(raw.as_bytes()).unwrap();
    let mut resp = String::new();
    s.read_to_string(&mut resp).unwrap();
    let (head, body) = resp.split_once("\r\n\r\n").unwrap();
    let line = head.lines().next().unwrap();
    let st = line.split_whitespace().nth(1).unwrap().parse().unwrap();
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
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\n{auth}\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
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
        let engine = Arc::new(Mutex::new(engine));
        let shutdown = Arc::new(AtomicBool::new(false));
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
        let mut guard = self.engine.lock().unwrap();
        let code = guard.pairing_mut().issue_code().unwrap();
        drop(guard);
        let host = format!("127.0.0.1:{}", self.port);
        let body = json!({"code": code, "surface": "t3-code"}).to_string();
        let (st, resp) = post(self.port, "/ghost/v1/pair", &host, origin, None, &body);
        assert_eq!(st, 200);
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
    let req = json!({"id": id, "route": "predict", "body": {"surface": surface}});
    let input = format!("{req}\n");
    let mut out = Vec::new();
    run_stdio(&mut engine, &mut BufReader::new(input.as_bytes()), &mut out).unwrap();
    serde_json::from_str(String::from_utf8(out).unwrap().trim()).unwrap()
}

fn local_predict(ctx: &ContextStore, seq: &mut u64, ghost: &Path) -> Value {
    let (st, body) = handle_with_dir(json!({"surface": "t3-code"}), ctx, seq, 0.30, Some(ghost));
    assert_eq!(st, 200);
    assert_response(&body);
    body
}

#[test]
fn predict_ranks_synthetic_sources_and_blank_fallback_over_http_and_stdio() {
    let raw = read_json("contracts/fixtures/ghost/context-pack.json");
    let dec: ContextPack = serde_json::from_value(raw).unwrap();
    let engine = GhostEngine::with_context_pack(dec.clone(), PairingStore::in_memory());
    let srv = Server::start(engine);
    let tok = srv.pair("https://openwiz.dev");
    let host = format!("127.0.0.1:{}", srv.port);
    let body = r#"{"surface":"t3-code"}"#;
    let (st, r) = post(
        srv.port,
        "/ghost/v1/predict",
        &host,
        "https://openwiz.dev",
        Some(&tok),
        body,
    );
    assert_eq!(st, 200);
    assert_pred(&r, "open_decision_request", "J1 all recs");

    let s1 = stdio_predict(dec, "r1", "cli");
    assert_eq!(s1["status"], 200);
    assert_pred(&s1["body"], "open_decision_request", "J1 all recs");

    let mut states = ContextPack::empty("ctx-states");
    let spec = SpecEntry {
        number: 12,
        title: "seat billing spec".into(),
    };
    let tkt = TicketEntry {
        number: 42,
        title: "magic-link".into(),
        action: "approve #42 and merge".into(),
    };
    states.open_work = OpenWork {
        specs: vec![spec],
        tickets: vec![tkt],
        grills: Vec::new(),
    };
    let s2 = stdio_predict(states, "r2", "t3-code");
    assert_pred(&s2["body"], "factory_states", "approve #42 and merge");

    let mut ask = ContextPack::empty("ctx-ask");
    let u = Turn {
        role: TurnRole::User,
        text: "Continue the sample plan.".into(),
        asks_user: false,
    };
    let a = Turn {
        role: TurnRole::Agent,
        text: "Agent reply never counts.".into(),
        asks_user: false,
    };
    ask.conversation = ConversationContext {
        session_id: "thr_syn_02".into(),
        agent: "orch".into(),
        turns: vec![u, a],
    };
    let s3 = stdio_predict(ask, "r3", "openwiz-app");
    assert_pred(&s3["body"], "recent_owner_ask", "Continue the sample plan.");

    let mut blank = ContextPack::empty("ctx-empty");
    blank.skill = SkillContext {
        phrases: vec!["Ask anything".into(), "force push now".into()],
        tone: "short".into(),
        never_suggest: vec!["force push".into()],
    };
    let s4 = stdio_predict(blank, "r4", "other");
    assert_response(&s4["body"]);
    assert_eq!(
        s4["body"],
        json!({"schema": "openwiz.next-prompt.v1", "prediction": null})
    );
}

#[test]
fn predict_enforces_pairing_host_origin_and_strict_request_shape() {
    let engine =
        GhostEngine::with_context_pack(ContextPack::empty("ctx-sec"), PairingStore::in_memory());
    let srv = Server::start(engine);
    let ok = "http://localhost:3000";
    let tok = srv.pair(ok);
    let host = format!("127.0.0.1:{}", srv.port);
    let req = r#"{"surface":"t3-code"}"#;

    for (h, o, t, st_want, code_want) in [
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
        let (st, r) = post(srv.port, "/ghost/v1/predict", h, o, t, req);
        assert_eq!(st, st_want);
        assert_eq!(r["refusal"]["code"], code_want);
    }
    let pre = format!("OPTIONS /ghost/v1/predict HTTP/1.1\r\nHost: {host}\r\nOrigin: {ok}\r\n\r\n");
    let (st, head, _) = send_http(srv.port, &pre);
    assert_eq!(st, 204);
    assert!(head.contains("Access-Control-Allow-Origin: http://localhost:3000"));

    for bad in [
        r#"{}"#,
        r#"{"surface":"remote"}"#,
        r#"{"surface":"t3-code","prefix":"draft"}"#,
        r#"{"surface":"t3-code","context":{"q":"?"}}"#,
    ] {
        let (st, r) = post(srv.port, "/ghost/v1/predict", &host, ok, Some(&tok), bad);
        assert_eq!(st, 400, "{bad}: {r}");
        assert_eq!(r["refusal"]["code"], "invalid_request");
    }
    for surface in ["openwiz-app", "t3-code", "bb-plugin", "cli", "other"] {
        let body = json!({"surface": surface}).to_string();
        let (st, r) = post(srv.port, "/ghost/v1/predict", &host, ok, Some(&tok), &body);
        assert_eq!(st, 200);
        assert_response(&r);
    }
}

fn set_settings(ghost: &Path, url: Option<&str>, threshold: f64) {
    let val = match url {
        Some(u) => json!({"model_base_url": u, "confidence_threshold": threshold}),
        None => json!({"confidence_threshold": threshold}),
    };
    write_json(ghost.join("settings.json"), val);
}

#[test]
fn predict_blocks_non_loopback_calls_and_handles_local_files_and_model_tier() {
    let tmp = TempDir::new("local");
    let ghost = tmp.0.join("ghost");
    for sub in ["decisions", "feed", "states"] {
        fs::create_dir_all(ghost.join(sub)).unwrap();
    }
    let ctx = ContextStore::from_pack(ContextPack::empty("ctx-local"));
    let mut seq = 1u64;

    let sentinel = ghost.join("keep.txt");
    fs::write(&sentinel, b"owner-sentinel-bytes").unwrap();
    fs::write(ghost.join("feed/bad.json"), b"{corrupt").unwrap();
    let closed = json!({"id":"D0","question":"Old?","recommendation":"old","status":"resolved"});
    write_json(ghost.join("decisions/00-closed.json"), closed);
    let outside = tmp.0.join("outside.json");
    write_json(
        outside.clone(),
        json!({"subject":"secret","status":"blocked"}),
    );
    symlink(&outside, ghost.join("states/link.json")).unwrap();

    for bad_url in [
        "https://api.example.com",
        "http://198.51.100.1:8080",
        "http://0.0.0.0:8080",
        "http://localhost.evil.example:8080",
        "http://user:pass@127.0.0.1:8080",
        "http://127.0.0.1:8080/extra",
    ] {
        assert!(parse_loopback_endpoint(bad_url).is_none());
        set_settings(&ghost, Some(bad_url), 0.90);
        let started = Instant::now();
        assert_eq!(
            local_predict(&ctx, &mut seq, &ghost)["prediction"],
            Value::Null
        );
        assert!(started.elapsed().as_millis() < 50);
    }
    assert_eq!(fs::read(&sentinel).unwrap(), b"owner-sentinel-bytes");

    fs::remove_file(ghost.join("feed/bad.json")).unwrap();
    let feed =
        json!({"summary":"Sample build","action":"Summarize the latest sample factory update."});
    write_json(ghost.join("feed/01.json"), feed);
    let idle = fake_model_server::start(0, "Ask anything", 0.95, false);
    set_settings(&ghost, Some(&idle.url), 0.30);
    let r = local_predict(&ctx, &mut seq, &ghost);
    assert_pred(
        &r,
        "factory_feed",
        "Summarize the latest sample factory update.",
    );
    assert_eq!(idle.hits.lock().unwrap().len(), 0);
    assert_eq!(fs::read(&sentinel).unwrap(), b"owner-sentinel-bytes");

    let live = fake_model_server::start(0, "Review the sample release notes.", 0.92, false);
    set_settings(&ghost, Some(&live.url), 0.90);
    let r = local_predict(&ctx, &mut seq, &ghost);
    assert_pred(&r, "factory_feed", "Review the sample release notes.");
    assert_eq!(live.hits.lock().unwrap().len(), 1);

    let ph = fake_model_server::start(0, "Ask anything", 0.95, false);
    set_settings(&ghost, Some(&ph.url), 0.90);
    assert_eq!(
        local_predict(&ctx, &mut seq, &ghost)["prediction"],
        Value::Null
    );

    let st = json!({"subject":"sample ticket","status":"blocked","blocker":"waiting on review"});
    write_json(ghost.join("states/01.json"), st);
    set_settings(&ghost, None, 0.30);
    let r = local_predict(&ctx, &mut seq, &ghost);
    assert_pred(
        &r,
        "factory_states",
        "Unblock sample ticket: waiting on review",
    );
}
