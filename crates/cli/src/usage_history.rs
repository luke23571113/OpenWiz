use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const RELATIVE_PATH: &str = ".openwiz/usage/history.v1.jsonl";
pub const RETENTION_DAYS: i64 = 14;
pub const RETENTION_SECS: i64 = RETENTION_DAYS * 86_400;

pub fn history_path(home_checkout: &Path) -> PathBuf {
    home_checkout.join(RELATIVE_PATH)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryError(pub String);

impl fmt::Display for HistoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for HistoryError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LaneStatus {
    #[serde(rename = "signed-in")]
    SignedIn,
    #[serde(rename = "signed-out")]
    SignedOut,
    #[serde(rename = "unavailable")]
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnavailableReason {
    #[serde(rename = "no-usage-command")]
    NoUsageCommand,
    #[serde(rename = "no-meter")]
    NoMeter,
    #[serde(rename = "probe-failed")]
    ProbeFailed,
    #[serde(rename = "driver-off")]
    DriverOff,
}

impl UnavailableReason {
    pub fn fixed_message(self) -> &'static str {
        match self {
            Self::NoUsageCommand => "the driver has no usage command",
            Self::NoMeter => "this harness has no meter command",
            Self::ProbeFailed => "probe failed",
            Self::DriverOff => "driver off",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BalanceUnit {
    Seconds,
    Credits,
    Dollars,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TargetUnit {
    Percent,
    Seconds,
    Credits,
    Dollars,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BudgetPace {
    #[serde(rename = "on pace")]
    OnPace,
    #[serde(rename = "ahead")]
    Ahead,
    #[serde(rename = "behind")]
    Behind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UsageWindow {
    pub label: String,
    pub used_percent: f64,
    pub resets_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanBalance {
    pub amount: f64,
    pub unit: BalanceUnit,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BudgetTarget {
    pub amount: f64,
    pub unit: TargetUnit,
    pub by: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaneReading {
    pub lane: String,
    pub label: String,
    pub driver: String,
    pub source: String,
    pub status: LaneStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<UnavailableReason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    pub windows: Vec<UsageWindow>,
    pub checked_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<PlanBalance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<BudgetTarget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pace: Option<BudgetPace>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub margin: Option<f64>,
}

pub fn load(_path: &Path) -> Result<Vec<LaneReading>, HistoryError> {
    Err(HistoryError("not implemented".to_owned()))
}

pub fn record(
    _path: &Path,
    _now_utc: &str,
    _readings: &[LaneReading],
) -> Result<Vec<LaneReading>, HistoryError> {
    Err(HistoryError("not implemented".to_owned()))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "openwiz-usage-history-{tag}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn signed_in(lane: &str, label: &str, used_percent: f64, checked_at: &str) -> LaneReading {
        LaneReading {
            lane: lane.to_owned(),
            label: label.to_owned(),
            driver: lane.split(':').next().unwrap_or("local").to_owned(),
            source: "claude /usage".to_owned(),
            status: LaneStatus::SignedIn,
            reason: None,
            message: None,
            windows: vec![UsageWindow {
                label: "Weekly".to_owned(),
                used_percent,
                resets_at: Some("2030-01-31T00:00:00Z".to_owned()),
            }],
            checked_at: checked_at.to_owned(),
            left: None,
            target: None,
            pace: None,
            margin: None,
        }
    }

    #[test]
    fn missing_history_returns_empty_without_writing() {
        let dir = temp_dir("missing");
        let path = history_path(&dir);

        let entries = load(&path).expect("missing history should load empty");
        assert!(entries.is_empty());
        assert!(!path.exists(), "load must not create the history file");
        assert!(
            !dir.join(".openwiz").exists(),
            "load must not create parent directories"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reading_leaves_existing_file_untouched() {
        let dir = temp_dir("readonly");
        let path = history_path(&dir);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        let line = r#"{"lane":"local:claude:demo","label":"demo","driver":"local","source":"claude /usage","status":"signed-in","windows":[{"label":"Weekly","used_percent":20,"resets_at":"2030-01-13T00:00:00Z"}],"checked_at":"2030-01-10T00:00:00Z"}"#;
        let initial = format!("{line}\n");
        fs::write(&path, &initial).expect("write fixture");

        let entries = load(&path).expect("load existing");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].lane, "local:claude:demo");
        assert_eq!(entries[0].windows[0].used_percent, 20.0);
        assert_eq!(fs::read_to_string(&path).expect("re-read"), initial);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn record_preserves_fresh_appends_new_and_trims_at_14_day_boundary() {
        let dir = temp_dir("retention");
        let path = history_path(&dir);

        let too_old = signed_in("local:claude:demo", "demo", 10.0, "2030-01-09T23:59:59Z");
        let exact_edge = signed_in("local:claude:demo", "demo", 20.0, "2030-01-10T00:00:00Z");
        let fresh = signed_in("local:codex:work", "work", 35.5, "2030-01-20T12:00:00Z");

        record(&path, "2030-01-20T12:00:00Z", &[too_old, exact_edge.clone(), fresh.clone()])
            .expect("seed history");

        let new_a = signed_in("local:claude:demo", "demo", 42.0, "2030-01-24T00:00:00Z");
        let new_b = LaneReading {
            lane: "boat:plan:demo".to_owned(),
            label: "demo".to_owned(),
            driver: "boat".to_owned(),
            source: "boat limits".to_owned(),
            status: LaneStatus::SignedIn,
            reason: None,
            message: None,
            windows: vec![UsageWindow {
                label: "Period".to_owned(),
                used_percent: 55.0,
                resets_at: Some("2030-02-01T00:00:00Z".to_owned()),
            }],
            checked_at: "2030-01-24T00:00:00Z".to_owned(),
            left: Some(PlanBalance {
                amount: 5400.0,
                unit: BalanceUnit::Seconds,
            }),
            target: None,
            pace: None,
            margin: None,
        };

        let kept = record(&path, "2030-01-24T00:00:00Z", &[new_a.clone(), new_b.clone()])
            .expect("record at retention boundary");
        assert_eq!(kept, vec![exact_edge, fresh, new_a, new_b]);

        let raw = fs::read_to_string(&path).expect("read jsonl");
        let lines: Vec<&str> = raw.lines().collect();
        assert_eq!(lines.len(), 4);
        assert!(raw.ends_with('\n'));
        assert_eq!(load(&path).expect("reload"), kept);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_update_preserves_prior_history() {
        let dir = temp_dir("failed-update");
        let path = history_path(&dir);
        let initial = signed_in("local:claude:demo", "demo", 15.0, "2030-01-20T00:00:00Z");
        record(&path, "2030-01-20T00:00:00Z", std::slice::from_ref(&initial)).expect("seed");
        let before = fs::read_to_string(&path).expect("before bytes");

        let mut invalid = signed_in("local:claude:demo", "demo", 101.0, "2030-01-21T00:00:00Z");
        assert!(record(&path, "2030-01-21T00:00:00Z", &[invalid.clone()]).is_err());
        assert_eq!(fs::read_to_string(&path).expect("after invalid"), before);
        assert_eq!(load(&path).expect("reload after invalid"), vec![initial.clone()]);

        invalid.windows[0].used_percent = 50.0;
        let parent = path.parent().expect("parent");
        fs::set_permissions(parent, fs::Permissions::from_mode(0o500)).expect("chmod 0500");
        let io_result = record(&path, "2030-01-21T00:00:00Z", &[invalid]);
        fs::set_permissions(parent, fs::Permissions::from_mode(0o700)).expect("restore 0700");
        assert!(io_result.is_err(), "read-only dir must fail recording");
        assert_eq!(fs::read_to_string(&path).expect("after io error"), before);
        assert_eq!(load(&path).expect("reload after io error"), vec![initial]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_invalid_and_duplicate_key_records() {
        let dir = temp_dir("invalid");
        let path = history_path(&dir);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");

        let bad_cases = [
            r#"{"lane":"local:claude:demo","lane":"local:claude:demo","label":"demo","driver":"local","source":"claude /usage","status":"signed-in","windows":[{"label":"Weekly","used_percent":20,"resets_at":null}],"checked_at":"2030-01-10T00:00:00Z"}"#,
            r#"{"lane":"local:claude:demo","label":"demo","driver":"local","source":"claude /usage","status":"signed-in","windows":[{"label":"Weekly","used_percent":20,"resets_at":null}],"checked_at":"2030-01-10T00:00:00Z","email":"synthetic"}"#,
            r#"{"lane":"local:claude:demo","label":"demo","driver":"boat","source":"claude /usage","status":"signed-in","windows":[{"label":"Weekly","used_percent":20,"resets_at":null}],"checked_at":"2030-01-10T00:00:00Z"}"#,
            r#"{"lane":"local:claude:demo","label":"demo","driver":"local","source":"openwiz usage","status":"unavailable","windows":[],"checked_at":"2030-01-10T00:00:00Z","reason":"no-usage-command","message":"raw text"}"#,
            r#"{"lane":"local:claude:demo","label":"demo","driver":"local","source":"openwiz usage","status":"unavailable","windows":[{"label":"Weekly","used_percent":0,"resets_at":null}],"checked_at":"2030-01-10T00:00:00Z","reason":"no-usage-command"}"#,
            r#"{"lane":"local:claude:demo","label":"demo","driver":"local","source":"claude /usage","status":"signed-in","windows":[{"label":"Weekly","used_percent":20,"resets_at":null}],"checked_at":"2030-02-30T00:00:00Z"}"#,
            r#"{"lane":"local:claude:demo","label":"demo","driver":"local","source":"claude /usage","status":"signed-in","windows":[{"label":"Weekly","used_percent":20,"resets_at":null}],"checked_at":"2030-01-10T00:00:00Z","left":{"amount":10,"unit":"seconds"}}"#,
            r#"{"lane":"local:claude:demo","label":"demo","driver":"local","source":"claude /usage","status":"signed-in","windows":[{"label":"Weekly","used_percent":20,"resets_at":null}],"checked_at":"2030-01-10T00:00:00Z","target":{"amount":60,"unit":"percent","by":"2030-01-11T00:00:00Z"}}"#,
            r#"{"lane":"local:claude:demo","label":"demo","driver":"local","source":"claude /usage","status":"signed-in","windows":[{"label":"Weekly","used_percent":20,"resets_at":null}],"checked_at":"2030-01-10T00:00:00Z","pace":"behind"}"#,
        ];

        for (idx, line) in bad_cases.iter().enumerate() {
            fs::write(&path, format!("{line}\n")).expect("write bad case");
            assert!(
                load(&path).is_err(),
                "bad case {idx} should be rejected: {line}"
            );
        }

        let _ = fs::remove_dir_all(&dir);
    }
}
