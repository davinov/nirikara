//! The usage report: the JSON that `ai_usagebar::report::collect_json` returns
//! (the same as `ai-usagebar usage --json`), read into our own small types.
//! Unknown fields are ignored, so a newer ai-usagebar with more fields still parses.

use serde::Deserialize;

/// Under this share left, a limit is low: the wing turns orange.
pub const LOW: u16 = 20;
/// Under this share left, a limit is nearly used up: the wing turns red.
pub const CRITICAL: u16 = 5;

/// Claude's per-session rows (context use, not a plan limit). Not shown.
const SESSIONS_GROUP: &str = "Sessions";

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Report {
    pub entries: Vec<Provider>,
}

/// One provider, or one account of a provider ("Claude (work)").
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub display_name: String,
    pub plan: Option<String>,
    /// Why the fetch failed ("not signed in"…).
    pub error: Option<String>,
    /// The last good reading, kept because the new one failed.
    pub stale: bool,
    /// The gauge rows only.
    metrics: Vec<Metric>,
    /// Every row. Older reports have only these.
    sections: Vec<Section>,
}

/// One limit: a window ("Session", "Weekly") or a monthly quota.
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Metric {
    pub label: String,
    /// Share used, 0 to 100 (more when over the limit).
    pub percent: u16,
    /// RFC 3339.
    pub reset_at: Option<String>,
    /// A refill window: what comes back at `reset_at` ("2%").
    pub regen: Option<String>,
    group: Option<String>,
    /// One model's own quota, not the provider's shared limit.
    model_pool: bool,
}

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
struct Section {
    #[serde(rename = "type")]
    kind: String,
    #[serde(flatten)]
    metric: Metric,
}

/// How close a limit is to used up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Ok,
    Low,
    Critical,
}

impl Level {
    pub fn of(left: u16) -> Self {
        match left {
            l if l <= CRITICAL => Level::Critical,
            l if l <= LOW => Level::Low,
            _ => Level::Ok,
        }
    }

    /// libadwaita's style class for it.
    pub fn class(self) -> Option<&'static str> {
        match self {
            Level::Ok => None,
            Level::Low => Some("warning"),
            Level::Critical => Some("error"),
        }
    }
}

pub fn parse(json: &str) -> Result<Report, String> {
    serde_json::from_str(json).map_err(|e| format!("Unexpected answer from ai-usagebar: {e}"))
}

impl Provider {
    /// "Claude", or its id when the report has no name.
    pub fn title(&self) -> &str {
        [&self.display_name, &self.name, &self.id].into_iter().find(|s| !s.is_empty()).map_or("", |s| s.as_str())
    }

    /// The limits to show, in the report's order.
    pub fn limits(&self) -> Vec<&Metric> {
        let all: Vec<&Metric> = match self.metrics.is_empty() {
            false => self.metrics.iter().collect(),
            true => self.sections.iter().filter(|s| s.kind == "metric").map(|s| &s.metric).collect(),
        };
        all.into_iter().filter(|m| m.group.as_deref() != Some(SESSIONS_GROUP)).collect()
    }

    /// The limit with the least left. Model quotas only count when there is nothing else.
    pub fn tightest(&self) -> Option<&Metric> {
        if self.error.is_some() {
            return None;
        }
        let limits = self.limits();
        let shared: Vec<&Metric> = limits.iter().copied().filter(|m| !m.model_pool).collect();
        let pick = if shared.is_empty() { limits } else { shared };
        pick.into_iter().min_by_key(|m| m.left())
    }
}

impl Metric {
    /// Share left, 0 to 100.
    pub fn left(&self) -> u16 {
        100 - self.percent.min(100)
    }

    /// Seconds until it resets, from `now` (Unix time). `None` when unknown.
    pub fn resets_in(&self, now: i64) -> Option<i64> {
        let at = self.reset_at.as_deref()?;
        let at = gtk::glib::DateTime::from_iso8601(at, None).ok()?.to_unix();
        Some((at - now).max(0))
    }

    /// "Resets in 2 h 10 min", "Refills 2% in 3 d 4 h". Empty when unknown.
    pub fn reset_text(&self, now: i64) -> String {
        match (self.resets_in(now), &self.regen) {
            (None, _) => String::new(),
            (Some(s), Some(amount)) => format!("Refills {amount} in {}", duration(s)),
            (Some(s), None) => format!("Resets in {}", duration(s)),
        }
    }
}

impl Report {
    /// The limit with the least left, of all providers.
    pub fn tightest(&self) -> Option<(&Provider, &Metric)> {
        self.entries.iter().filter_map(|p| p.tightest().map(|m| (p, m))).min_by_key(|(_, m)| m.left())
    }
}

/// "3 d 4 h", "2 h 10 min", "45 min", "less than a minute".
pub fn duration(secs: i64) -> String {
    let mins = (secs + 30) / 60;
    match (mins / (24 * 60), mins / 60 % 24, mins % 60) {
        (0, 0, 0) => "less than a minute".into(),
        (0, 0, m) => format!("{m} min"),
        (0, h, 0) => format!("{h} h"),
        (0, h, m) => format!("{h} h {m} min"),
        (d, 0, _) => format!("{d} d"),
        (d, h, _) => format!("{d} d {h} h"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A report as ai-usagebar 1.59 prints it (trimmed), with fields we do not read.
    const SAMPLE: &str = r#"{
      "schema_version": 1,
      "primary": "anthropic",
      "entries": [
        {
          "id": "anthropic", "name": "claude", "display_name": "Claude", "short_name": "cld",
          "icon": "", "plan": "Max 5x", "status": "ready", "error": null, "stale": false,
          "fetched_at": "2026-12-16T10:00:00Z", "reset_credits": null,
          "metrics": [
            {"label": "Session", "percent": 82, "value": "82%", "detail": "", "headline": "percent",
             "severity": "high", "reset_at": "2026-12-16T12:10:00Z", "window_secs": 18000},
            {"label": "Weekly", "percent": 40, "value": "40%", "detail": "", "headline": "percent",
             "severity": "low", "reset_at": "2026-12-19T14:00:00Z"},
            {"label": "my-project", "percent": 99, "value": "99%", "detail": "", "headline": "percent",
             "severity": "critical", "reset_at": null, "group": "Sessions"}
          ],
          "sections": [],
          "activity": {"working": 1, "waiting": 0}
        },
        {
          "id": "cursor", "display_name": "Cursor", "status": "error",
          "error": "Sign in to Cursor first", "stale": false, "metrics": [], "sections": []
        },
        {
          "id": "antigravity", "display_name": "Antigravity", "error": null, "stale": true,
          "metrics": [
            {"label": "Gemini", "percent": 100, "reset_at": null, "model_pool": true},
            {"label": "Daily", "percent": 50, "reset_at": null}
          ]
        }
      ]
    }"#;

    #[test]
    fn reads_a_report() {
        let r = parse(SAMPLE).unwrap();
        assert_eq!(r.entries.len(), 3);
        let claude = &r.entries[0];
        assert_eq!(claude.title(), "Claude");
        assert_eq!(claude.plan.as_deref(), Some("Max 5x"));
        // The session rows are not limits.
        let labels: Vec<_> = claude.limits().iter().map(|m| m.label.as_str()).collect();
        assert_eq!(labels, ["Session", "Weekly"]);
        assert_eq!(r.entries[1].error.as_deref(), Some("Sign in to Cursor first"));
        assert!(r.entries[2].stale);
    }

    #[test]
    fn reads_older_reports_with_sections_only() {
        let json = r#"{"entries": [{"id": "cursor", "display_name": "Cursor", "sections": [
            {"type": "text", "label": "Plan", "value": "Ultra"},
            {"type": "metric", "label": "Cursor Models", "percent": 70, "reset_at": "2026-09-30T12:00:00Z"},
            {"type": "spacer"}
        ]}]}"#;
        let r = parse(json).unwrap();
        let limits = r.entries[0].limits();
        assert_eq!(limits.len(), 1);
        assert_eq!(limits[0].left(), 30);
    }

    #[test]
    fn finds_the_tightest_limit() {
        let r = parse(SAMPLE).unwrap();
        let (p, m) = r.tightest().unwrap();
        assert_eq!((p.title(), m.label.as_str(), m.left()), ("Claude", "Session", 18));
        // A used-up model quota does not hide the shared limit.
        assert_eq!(r.entries[2].tightest().unwrap().label, "Daily");
        assert!(r.entries[1].tightest().is_none());
    }

    #[test]
    fn levels() {
        assert_eq!(Level::of(50), Level::Ok);
        assert_eq!(Level::of(20), Level::Low);
        assert_eq!(Level::of(5), Level::Critical);
        assert_eq!(Metric { percent: 130, ..Default::default() }.left(), 0);
    }

    #[test]
    fn reset_texts() {
        let r = parse(SAMPLE).unwrap();
        let now = gtk::glib::DateTime::from_iso8601("2026-12-16T10:00:00Z", None).unwrap().to_unix();
        let limits = r.entries[0].limits();
        assert_eq!(limits[0].reset_text(now), "Resets in 2 h 10 min");
        assert_eq!(limits[1].reset_text(now), "Resets in 3 d 4 h");
        let refill = Metric { regen: Some("2%".into()), reset_at: Some("2026-12-16T10:45:00Z".into()), ..Default::default() };
        assert_eq!(refill.reset_text(now), "Refills 2% in 45 min");
        assert_eq!(r.entries[2].limits()[1].reset_text(now), "");
        assert_eq!(duration(10), "less than a minute");
        assert_eq!(duration(3600), "1 h");
        assert_eq!(duration(2 * 86400 + 600), "2 d");
    }

    #[test]
    fn rejects_what_is_not_a_report() {
        assert!(parse("no vendors enabled").is_err());
    }
}
