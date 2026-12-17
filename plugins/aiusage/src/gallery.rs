//! Fake usage for the gallery: nothing is fetched there.

use crate::report;
use crate::service::State;

/// The gallery's fake states: (id, label).
pub const STATES: [(&str, &str); 4] =
    [("normal", "Normal"), ("low", "Near a Limit"), ("failed", "Errors"), ("none", "Not Set Up")];

/// The state at start: the first one, or `$NIRIKARA_AI_USAGE_GALLERY` (one of
/// the ids above), so a screenshot can show another state.
pub fn initial() -> &'static str {
    let wanted = std::env::var("NIRIKARA_AI_USAGE_GALLERY").unwrap_or_default();
    STATES.iter().find(|s| s.0 == wanted).unwrap_or(&STATES[0]).0
}

/// An RFC 3339 time, `secs` from now.
fn later(secs: i64) -> String {
    let now = gtk::glib::DateTime::now_utc().expect("a clock");
    now.add_seconds(secs as f64).and_then(|t| t.format_iso8601()).map(|t| t.to_string()).unwrap_or_default()
}

fn metric(label: &str, used: u16, reset_in: i64) -> String {
    format!(r#"{{"label": "{label}", "percent": {used}, "reset_at": "{}"}}"#, later(reset_in))
}

fn provider(id: &str, name: &str, plan: &str, metrics: &[String]) -> String {
    format!(r#"{{"id": "{id}", "display_name": "{name}", "plan": "{plan}", "metrics": [{}]}}"#, metrics.join(","))
}

pub fn state(id: &str) -> State {
    const H: i64 = 3600;
    let session = if id == "low" { 91 } else { 38 };
    let claude = provider(
        "anthropic",
        "Claude",
        "Max 5x",
        &[metric("Session", session, 2 * H + 600), metric("Weekly", 47, 3 * 24 * H + 4 * H), metric("Weekly Opus", 12, 3 * 24 * H + 4 * H)],
    );
    let codex = provider("openai", "Codex", "Plus", &[metric("5-Hour", 9, 4 * H), metric("Weekly", 31, 5 * 24 * H)]);
    let copilot = match id {
        "low" => provider("copilot", "Copilot", "Pro", &[metric("Premium Requests", 83, 15 * 24 * H)]),
        _ => provider("copilot", "Copilot", "Pro", &[metric("Premium Requests", 24, 15 * 24 * H)]),
    };
    let cursor = r#"{"id": "cursor", "display_name": "Cursor", "error": "Sign in to Cursor first", "metrics": []}"#.to_string();
    let entries = match id {
        "none" => return State::NotSetUp,
        "failed" => vec![cursor, claude, codex],
        _ => vec![claude, codex, copilot],
    };
    let json = format!(r#"{{"entries": [{}]}}"#, entries.join(","));
    let updated = gtk::glib::real_time() / 1_000_000 - 120;
    match report::parse(&json) {
        Ok(report) => State::Ready { report, updated },
        Err(e) => State::Failed(e),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_fake_state_parses() {
        for (id, _) in super::STATES {
            assert!(!matches!(super::state(id), super::State::Failed(_)), "{id}");
        }
    }
}
