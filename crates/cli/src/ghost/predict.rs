use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::path::Path;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::context::ContextStore;
use super::protocol::{ContextPack, RefusalCode, RefusalEnvelope, Surface, TurnRole};

pub const SCHEMA_ID: &str = "openwiz.next-prompt.v1";
pub const MIN_CONFIDENCE: f64 = 0.30;
const DEFAULT_MODEL: &str = "Qwen3-0.6B-Q4_K_M";
const DEFAULT_LOGPROB_GATE: f64 = -0.35;
const PLACEHOLDER: &str = "ask anything";
const MAX_LOCAL_FILES: usize = 64;
const MAX_LOCAL_FILE_BYTES: u64 = 256 * 1024;
const MAX_PROMPT_CHARS: usize = 200;
const MODEL_MAX_TOKENS: u32 = 16;
const MODEL_BUDGET: Duration = Duration::from_millis(140);
const MODEL_READ_SLICE: Duration = Duration::from_millis(20);
const MODEL_RESPONSE_LIMIT: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PredictRequest {
    pub surface: Surface,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PredictionSource {
    OpenDecisionRequest,
    FactoryFeed,
    FactoryStates,
    RecentOwnerAsk,
}

impl PredictionSource {
    fn priority(self) -> u8 {
        match self {
            Self::OpenDecisionRequest => 3,
            Self::FactoryStates => 2,
            Self::FactoryFeed => 1,
            Self::RecentOwnerAsk => 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prediction {
    pub id: String,
    pub prompt: String,
    pub source: PredictionSource,
    pub confidence: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PredictResponse {
    pub schema: String,
    pub prediction: Option<Prediction>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DecisionRequest {
    pub id: String,
    pub question: String,
    pub recommendation: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FeedItem {
    pub summary: String,
    pub action: Option<String>,
    pub urgent: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StateItem {
    pub subject: String,
    pub status: String,
    pub blocker: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LocalContext {
    pub decisions: Vec<DecisionRequest>,
    pub feed: Vec<FeedItem>,
    pub states: Vec<StateItem>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelBackend {
    LlamaServer,
    Ollama,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SmallModelConfig {
    pub base_url: String,
    pub backend: ModelBackend,
    pub model: String,
    pub logprob_gate: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LocalSettings {
    pub model: Option<SmallModelConfig>,
    pub confidence_threshold: Option<f64>,
}

pub fn handle(
    body: Value,
    context: &ContextStore,
    next_id: &mut u64,
    threshold: f64,
) -> (u16, Value) {
    let ghost_dir = crate::state::default_state_dir(&|k| std::env::var_os(k))
        .ok()
        .map(|d| d.join("ghost"));
    handle_with_dir(body, context, next_id, threshold, ghost_dir.as_deref())
}

pub fn handle_with_dir(
    body: Value,
    context: &ContextStore,
    next_id: &mut u64,
    threshold: f64,
    ghost_dir: Option<&Path>,
) -> (u16, Value) {
    if let Err(e) = serde_json::from_value::<PredictRequest>(body) {
        return RefusalEnvelope::new(
            RefusalCode::InvalidRequest,
            format!("invalid predict request: {e}"),
        )
        .into_response();
    }
    let local = ghost_dir.map(load_local_context).unwrap_or_default();
    let settings = ghost_dir
        .map(|d| load_local_settings(&d.join("settings.json")))
        .unwrap_or_default();
    let cutoff = settings.confidence_threshold.unwrap_or(threshold);
    let candidate_id = format!("pred_{:04}", *next_id);
    let response = predict_next(
        context.pack(),
        &local,
        settings.model.as_ref(),
        cutoff,
        &candidate_id,
    );
    if response.prediction.is_some() {
        *next_id = next_id.saturating_add(1);
    }
    (200, serde_json::to_value(&response).expect("serialize"))
}

pub fn predict_next(
    pack: &ContextPack,
    local: &LocalContext,
    model: Option<&SmallModelConfig>,
    threshold: f64,
    prediction_id: &str,
) -> PredictResponse {
    let cutoff = if threshold.is_finite() {
        threshold.clamp(MIN_CONFIDENCE, 1.0)
    } else {
        MIN_CONFIDENCE
    };
    let banned: Vec<String> = pack
        .skill
        .never_suggest
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    let candidates = collect_candidates(pack, local, &banned);
    let winner = candidates
        .iter()
        .filter(|c| c.confidence >= cutoff)
        .max_by(|a, b| {
            a.confidence
                .total_cmp(&b.confidence)
                .then_with(|| a.source.priority().cmp(&b.source.priority()))
                .then_with(|| b.order.cmp(&a.order))
        })
        .map(|c| (c.prompt.clone(), c.source, c.confidence))
        .or_else(|| {
            let cfg = model?;
            let source = primary_eligible_source(pack, local)?;
            let (prompt, conf) = fetch_model_prediction(cfg, pack, local, &banned, cutoff)?;
            Some((prompt, source, conf))
        });

    PredictResponse {
        schema: SCHEMA_ID.to_owned(),
        prediction: winner.map(|(prompt, source, confidence)| Prediction {
            id: valid_prediction_id(prediction_id),
            prompt,
            source,
            confidence,
        }),
    }
}

pub fn load_local_context(ghost_dir: &Path) -> LocalContext {
    let mut ctx = LocalContext::default();
    for text in read_regular_files(&ghost_dir.join("decisions")) {
        parse_decisions(&text, &mut ctx.decisions);
    }
    for text in read_regular_files(&ghost_dir.join("feed")) {
        parse_feed(&text, &mut ctx.feed);
    }
    for text in read_regular_files(&ghost_dir.join("states")) {
        parse_states(&text, &mut ctx.states);
    }
    ctx
}

pub fn load_local_settings(path: &Path) -> LocalSettings {
    let Some(val) = read_regular_file(path).and_then(|t| serde_json::from_str::<Value>(&t).ok())
    else {
        return LocalSettings::default();
    };
    let confidence_threshold = val
        .get("confidence_threshold")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && (0.0..=1.0).contains(v));
    let base_url = val
        .get("model_base_url")
        .and_then(Value::as_str)
        .unwrap_or("");
    let model = parse_loopback_endpoint(base_url).map(|_| SmallModelConfig {
        base_url: base_url.to_owned(),
        backend: match val.get("model_backend").and_then(Value::as_str) {
            Some("ollama") => ModelBackend::Ollama,
            _ => ModelBackend::LlamaServer,
        },
        model: val
            .get("model")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_MODEL)
            .to_owned(),
        logprob_gate: val
            .get("logprob_gate")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
            .unwrap_or(DEFAULT_LOGPROB_GATE),
    });
    LocalSettings {
        model,
        confidence_threshold,
    }
}

pub fn parse_loopback_endpoint(url: &str) -> Option<(SocketAddr, String)> {
    let rest = url.strip_prefix("http://")?;
    let authority = match rest.split_once('/') {
        Some((a, "")) => a,
        Some(_) => return None,
        None => rest,
    };
    if authority.is_empty()
        || authority.contains('@')
        || authority.contains('?')
        || authority.contains('#')
    {
        return None;
    }
    if let Some(port_text) = authority.strip_prefix("[::1]:") {
        let port = parse_port(port_text)?;
        return Some((
            SocketAddr::from((Ipv6Addr::LOCALHOST, port)),
            format!("[::1]:{port}"),
        ));
    }
    let (host, port_text) = authority.rsplit_once(':')?;
    if host != "127.0.0.1" && host != "localhost" {
        return None;
    }
    let port = parse_port(port_text)?;
    Some((
        SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        format!("{host}:{port}"),
    ))
}

fn parse_port(raw: &str) -> Option<u16> {
    if raw.is_empty() || raw.starts_with('0') || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    raw.parse::<u16>().ok().filter(|&p| p > 0)
}

struct Candidate {
    prompt: String,
    source: PredictionSource,
    confidence: f64,
    order: usize,
}

fn collect_candidates(
    pack: &ContextPack,
    local: &LocalContext,
    banned: &[String],
) -> Vec<Candidate> {
    let mut out = Vec::new();
    let asks = pack
        .conversation
        .turns
        .last()
        .is_some_and(|t| t.role == TurnRole::Agent && t.asks_user);
    let mut push = |raw: String, source: PredictionSource, conf: f64| {
        if let Some(prompt) = sanitize_prompt(&raw, banned)
            && conf.is_finite()
        {
            out.push(Candidate {
                prompt,
                source,
                confidence: conf.clamp(0.0, 1.0),
                order: out.len(),
            });
        }
    };

    for d in &local.decisions {
        let (id, q) = (clean_line(&d.id), clean_line(&d.question));
        if let Some(rec) = d
            .recommendation
            .as_deref()
            .map(clean_line)
            .filter(|s| !s.is_empty())
        {
            let text = if id.is_empty() {
                rec
            } else {
                format!("{id} {rec}")
            };
            push(
                text,
                PredictionSource::OpenDecisionRequest,
                if asks { 0.96 } else { 0.94 },
            );
        } else if !q.is_empty() {
            let text = if id.is_empty() {
                q
            } else {
                format!("Decide {id}: {q}")
            };
            push(text, PredictionSource::OpenDecisionRequest, 0.82);
        }
    }
    for g in &pack.open_work.grills {
        let (code, rec, q) = (
            clean_line(&g.code),
            clean_line(&g.recommended),
            clean_line(&g.question),
        );
        if !code.is_empty() && !rec.is_empty() {
            push(
                format!("{code} {rec}"),
                PredictionSource::OpenDecisionRequest,
                if asks { 0.95 } else { 0.92 },
            );
        } else if !code.is_empty() && !q.is_empty() {
            push(
                format!("Decide {code}: {q}"),
                PredictionSource::OpenDecisionRequest,
                0.80,
            );
        }
    }
    for s in &local.states {
        let (subj, st) = (clean_line(&s.subject), clean_line(&s.status));
        if subj.is_empty() {
            continue;
        }
        if let Some(why) = s
            .blocker
            .as_deref()
            .map(clean_line)
            .filter(|b| !b.is_empty())
        {
            push(
                format!("Unblock {subj}: {why}"),
                PredictionSource::FactoryStates,
                0.86,
            );
        } else if matches!(
            st.to_ascii_lowercase().as_str(),
            "blocked" | "failing" | "red" | "needs_attention"
        ) {
            push(
                format!("Check {st} state on {subj}"),
                PredictionSource::FactoryStates,
                0.82,
            );
        } else {
            push(
                format!("Where are we on {subj}?"),
                PredictionSource::FactoryStates,
                0.68,
            );
        }
    }
    for t in &pack.open_work.tickets {
        let (act, title) = (clean_line(&t.action), clean_line(&t.title));
        if !act.is_empty() {
            push(
                act,
                PredictionSource::FactoryStates,
                if asks { 0.89 } else { 0.86 },
            );
        } else if !title.is_empty() {
            push(
                format!("Check #{} {title}", t.number),
                PredictionSource::FactoryStates,
                0.74,
            );
        }
    }
    for spec in &pack.open_work.specs {
        let title = clean_line(&spec.title);
        if !title.is_empty() {
            push(
                format!("Where are we on {title}?"),
                PredictionSource::FactoryStates,
                0.66,
            );
        }
    }
    for f in &local.feed {
        let (act, sum) = (f.action.as_deref().map(clean_line), clean_line(&f.summary));
        if let Some(a) = act.filter(|s| !s.is_empty()) {
            push(
                a,
                PredictionSource::FactoryFeed,
                if f.urgent { 0.84 } else { 0.78 },
            );
        } else if !sum.is_empty() {
            push(
                format!("Review {sum}"),
                PredictionSource::FactoryFeed,
                if f.urgent { 0.80 } else { 0.72 },
            );
        }
    }
    for (i, t) in pack
        .conversation
        .turns
        .iter()
        .rev()
        .filter(|t| t.role == TurnRole::User)
        .enumerate()
    {
        push(
            t.text.clone(),
            PredictionSource::RecentOwnerAsk,
            (0.62 - i as f64 * 0.04).max(0.34),
        );
    }
    for (i, p) in pack.skill.phrases.iter().enumerate() {
        push(
            p.clone(),
            PredictionSource::RecentOwnerAsk,
            (0.58 - i as f64 * 0.02).max(0.34),
        );
    }
    out
}

fn primary_eligible_source(pack: &ContextPack, local: &LocalContext) -> Option<PredictionSource> {
    if !local.decisions.is_empty() || !pack.open_work.grills.is_empty() {
        Some(PredictionSource::OpenDecisionRequest)
    } else if !local.states.is_empty()
        || !pack.open_work.tickets.is_empty()
        || !pack.open_work.specs.is_empty()
    {
        Some(PredictionSource::FactoryStates)
    } else if !local.feed.is_empty() {
        Some(PredictionSource::FactoryFeed)
    } else if pack
        .conversation
        .turns
        .iter()
        .any(|t| t.role == TurnRole::User && !t.text.trim().is_empty())
        || pack.skill.phrases.iter().any(|p| !p.trim().is_empty())
    {
        Some(PredictionSource::RecentOwnerAsk)
    } else {
        None
    }
}

fn clean_line(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_ws = true;
    for ch in raw.chars() {
        if ch.is_control() || ch.is_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    out.trim_end().to_owned()
}

fn sanitize_prompt(raw: &str, banned: &[String]) -> Option<String> {
    let line = clean_line(raw);
    if line.is_empty() {
        return None;
    }
    let bounded = if line.chars().count() > MAX_PROMPT_CHARS {
        let cut: String = line.chars().take(MAX_PROMPT_CHARS).collect();
        cut.rsplit_once(' ')
            .filter(|(h, _)| !h.trim().is_empty())
            .map_or_else(
                || cut.trim_end().to_owned(),
                |(h, _)| h.trim_end().to_owned(),
            )
    } else {
        line
    };
    let lower = bounded.to_ascii_lowercase();
    (!bounded.is_empty() && lower != PLACEHOLDER && !banned.iter().any(|b| lower.contains(b)))
        .then_some(bounded)
}

fn valid_prediction_id(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if clean.is_empty() {
        "pred_0001".to_owned()
    } else {
        clean
    }
}

fn read_regular_file(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    (meta.file_type().is_file()
        && !meta.file_type().is_symlink()
        && meta.len() <= MAX_LOCAL_FILE_BYTES)
        .then(|| fs::read_to_string(path).ok())
        .flatten()
}

fn read_regular_files(dir: &Path) -> Vec<String> {
    let Ok(meta) = fs::symlink_metadata(dir) else {
        return Vec::new();
    };
    if !meta.file_type().is_dir() || meta.file_type().is_symlink() {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<_> = entries.filter_map(|e| e.ok().map(|x| x.path())).collect();
    paths.sort();
    paths
        .into_iter()
        .take(MAX_LOCAL_FILES)
        .filter_map(|p| read_regular_file(&p))
        .collect()
}

fn json_rows(text: &str) -> Vec<Value> {
    if let Ok(val) = serde_json::from_str::<Value>(text) {
        return match val {
            Value::Array(items) => items,
            Value::Object(mut map) => match map.remove("items").or_else(|| map.remove("entries")) {
                Some(Value::Array(items)) => items,
                _ => vec![Value::Object(map)],
            },
            _ => Vec::new(),
        };
    }
    text.lines()
        .filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok())
        .collect()
}

fn str_field<'a>(obj: &'a serde_json::Map<String, Value>, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| obj.get(*k).and_then(Value::as_str))
}

fn parse_decisions(text: &str, out: &mut Vec<DecisionRequest>) {
    for row in json_rows(text) {
        let Some(obj) = row.as_object() else { continue };
        if str_field(obj, &["status"])
            .is_some_and(|s| !matches!(s.to_ascii_lowercase().as_str(), "open" | "pending"))
        {
            continue;
        }
        let id = str_field(obj, &["id", "code"]).unwrap_or("").to_owned();
        let question = str_field(obj, &["question"]).unwrap_or("").to_owned();
        let recommendation = str_field(obj, &["recommendation", "recommended"]).map(str::to_owned);
        if !question.trim().is_empty()
            || recommendation
                .as_deref()
                .is_some_and(|r| !r.trim().is_empty())
        {
            out.push(DecisionRequest {
                id,
                question,
                recommendation,
            });
        }
    }
}

fn parse_feed(text: &str, out: &mut Vec<FeedItem>) {
    let rows = json_rows(text);
    if rows.is_empty() {
        if let Some(line) = text
            .lines()
            .rev()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with(['#', '{']))
        {
            out.push(FeedItem {
                summary: line.to_owned(),
                action: None,
                urgent: false,
            });
        }
        return;
    }
    for row in rows {
        let Some(obj) = row.as_object() else { continue };
        if obj.get("resolved").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let summary = str_field(obj, &["summary", "message"])
            .unwrap_or("")
            .to_owned();
        let action = str_field(obj, &["action", "prompt"]).map(str::to_owned);
        let urgent = obj.get("urgent").and_then(Value::as_bool).unwrap_or(false);
        if !summary.trim().is_empty() || action.as_deref().is_some_and(|a| !a.trim().is_empty()) {
            out.push(FeedItem {
                summary,
                action,
                urgent,
            });
        }
    }
}

fn parse_states(text: &str, out: &mut Vec<StateItem>) {
    for row in json_rows(text) {
        let Some(obj) = row.as_object() else { continue };
        let status = str_field(obj, &["status"]).unwrap_or("open").to_owned();
        if matches!(
            status.to_ascii_lowercase().as_str(),
            "done" | "merged" | "closed" | "resolved"
        ) {
            continue;
        }
        let subject = str_field(obj, &["subject", "title", "name"])
            .unwrap_or("")
            .to_owned();
        let blocker = str_field(obj, &["blocker"]).map(str::to_owned);
        if !subject.trim().is_empty() {
            out.push(StateItem {
                subject,
                status,
                blocker,
            });
        }
    }
}

fn fetch_model_prediction(
    cfg: &SmallModelConfig,
    pack: &ContextPack,
    local: &LocalContext,
    banned: &[String],
    cutoff: f64,
) -> Option<(String, f64)> {
    let (addr, host) = parse_loopback_endpoint(&cfg.base_url)?;
    let prompt = format_model_prompt(pack, local);
    let (path, body) = match cfg.backend {
        ModelBackend::LlamaServer => (
            "/completion",
            json!({"prompt": prompt, "n_predict": MODEL_MAX_TOKENS, "temperature": 0,
                   "cache_prompt": true, "n_probs": 1, "post_sampling_probs": false, "stream": false}),
        ),
        ModelBackend::Ollama => (
            "/api/generate",
            json!({"model": cfg.model, "prompt": prompt, "raw": true, "logprobs": true,
                   "stream": false, "options": {"num_predict": MODEL_MAX_TOKENS, "temperature": 0}}),
        ),
    };
    let payload = loopback_post(
        &addr,
        &host,
        path,
        body.to_string().as_bytes(),
        Instant::now() + MODEL_BUDGET,
    )?;
    let value: Value = serde_json::from_slice(&payload).ok()?;
    let (raw_text, mean_lp) = decode_model_reply(&value, cfg.backend)?;
    if !mean_lp.is_finite() || mean_lp < cfg.logprob_gate {
        return None;
    }
    let confidence = mean_lp.exp().clamp(0.0, 1.0);
    if confidence < cutoff {
        return None;
    }
    let prompt = sanitize_prompt(raw_text.lines().next().unwrap_or(""), banned)?;
    Some((prompt, confidence))
}

fn format_model_prompt(pack: &ContextPack, local: &LocalContext) -> String {
    let mut out = String::from("next_prompt\n");
    for d in &local.decisions {
        out.push_str(&format!("decision: {} {}\n", d.id, d.question));
    }
    for g in &pack.open_work.grills {
        out.push_str(&format!("grill: {} {}\n", g.code, g.recommended));
    }
    for s in &local.states {
        out.push_str(&format!("state: {} ({})\n", s.subject, s.status));
    }
    for f in &local.feed {
        out.push_str(&format!("feed: {}\n", f.summary));
    }
    for t in pack
        .conversation
        .turns
        .iter()
        .filter(|t| t.role == TurnRole::User)
    {
        out.push_str(&format!("ask: {}\n", t.text));
    }
    out.push_str("prompt: ");
    out
}

fn loopback_post(
    addr: &SocketAddr,
    host: &str,
    path: &str,
    body: &[u8],
    deadline: Instant,
) -> Option<Vec<u8>> {
    if !addr.ip().is_loopback() {
        return None;
    }
    let rem = || {
        deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
    };
    let mut stream = TcpStream::connect_timeout(addr, rem()?).ok()?;
    let _ = stream.set_nodelay(true);
    let mut req = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    req.extend_from_slice(body);
    stream.set_write_timeout(Some(rem()?)).ok()?;
    stream.write_all(&req).ok()?;
    let mut acc = Vec::new();
    loop {
        stream
            .set_read_timeout(Some(rem()?.min(MODEL_READ_SLICE)))
            .ok()?;
        let mut buf = [0u8; 2048];
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                acc.extend_from_slice(&buf[..n]);
                if acc.len() > MODEL_RESPONSE_LIMIT {
                    return None;
                }
                if let Some(b) = extract_http_body(&acc) {
                    return http_status_200(&acc).then_some(b);
                }
            }
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {}
            Err(_) => return None,
        }
    }
    let body = extract_http_body(&acc)?;
    http_status_200(&acc).then_some(body)
}

fn http_status_200(bytes: &[u8]) -> bool {
    let line = bytes.split(|&b| b == b'\n').next().unwrap_or_default();
    String::from_utf8_lossy(line).split_whitespace().nth(1) == Some("200")
}

fn extract_http_body(bytes: &[u8]) -> Option<Vec<u8>> {
    let end = bytes.windows(4).position(|w| w == b"\r\n\r\n")?;
    let length: usize = std::str::from_utf8(&bytes[..end])
        .ok()?
        .lines()
        .find_map(|line| {
            let (k, v) = line.split_once(':')?;
            k.eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse().ok())
                .flatten()
        })?;
    let body = &bytes[end + 4..];
    (body.len() >= length).then(|| body[..length].to_vec())
}

fn decode_model_reply(value: &Value, backend: ModelBackend) -> Option<(String, f64)> {
    let (text_key, list_key) = match backend {
        ModelBackend::LlamaServer => ("content", "completion_probabilities"),
        ModelBackend::Ollama => ("response", "logprobs"),
    };
    let text = value.get(text_key)?.as_str()?.to_owned();
    let tokens = value.get(list_key)?.as_array()?;
    let (mut sum, mut count) = (0.0, 0.0);
    for tok in tokens {
        let lp = match backend {
            ModelBackend::LlamaServer => token_logprob(tok)
                .or_else(|| token_logprob(tok.get("top_logprobs")?.get(0)?))
                .or_else(|| token_logprob(tok.get("probs")?.get(0)?))?,
            ModelBackend::Ollama => tok.get("logprob")?.as_f64().filter(|v| v.is_finite())?,
        };
        sum += lp;
        count += 1.0;
    }
    (count > 0.0).then_some((text, sum / count))
}

fn token_logprob(token: &Value) -> Option<f64> {
    if let Some(lp) = token.get("logprob").and_then(Value::as_f64) {
        return lp.is_finite().then_some(lp);
    }
    token
        .get("prob")?
        .as_f64()
        .filter(|&p| p > 0.0 && p.is_finite())
        .map(f64::ln)
}
