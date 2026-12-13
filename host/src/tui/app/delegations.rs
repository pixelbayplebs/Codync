//! The parts a lead's thread handed the bots that report to its bot (`delegation` events), for the line over its
//! composer.

use super::App;
use crate::tui::l10n::tr;
use serde_json::Value;

/// A status's words, to look up; none for one from a newer host.
fn words(status: &str) -> Option<&'static str> {
    Some(match status {
        "requested" => "Requested",
        "working" => "Working",
        "waiting" => "Waiting for its team",
        "answered" => "Answered",
        "failed" => "Failed",
        _ => return None,
    })
}

impl App {
    /// `Team · <bot>: <status> · …` for the parts thread `thread` handed down, oldest first; none when it handed none.
    pub fn team_line(&self, thread: &str) -> Option<String> {
        let mut parts: Vec<&Value> =
            self.delegations.values().filter(|d| d["thread"].as_str() == Some(thread)).collect();
        if parts.is_empty() {
            return None;
        }
        parts.sort_by_key(|d| d["at"].as_i64().unwrap_or_default());
        let line = parts
            .iter()
            .map(|d| {
                let to = d["to"].as_str().unwrap_or_default();
                let name = self.bots.get(to).map_or(to, |b| b.name.as_str());
                match d["status"].as_str().and_then(words) {
                    Some(w) => format!("{name}: {}", tr(w)),
                    None => name.to_owned(),
                }
            })
            .collect::<Vec<_>>()
            .join(" · ");
        Some(format!("{} · {line}", tr("Team")))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Bot, test_app};
    use serde_json::json;

    #[test]
    fn a_leads_thread_lists_the_parts_it_handed_down_oldest_first() {
        let mut app = test_app();
        app.bots.insert(
            "b".into(),
            Bot::parse(&json!({"id": "b", "name": "Builder", "backend": "claude"})).expect("a bot"),
        );
        for d in [
            json!({"id": "r2", "from": "a", "to": "b", "thread": "t1", "status": "answered", "at": 2}),
            json!({"id": "r1", "from": "a", "to": "c", "thread": "t1", "status": "later", "at": 1}),
            json!({"id": "r3", "from": "a", "to": "c", "status": "working", "at": 3}),
        ] {
            app.delegations.insert(d["id"].as_str().expect("an id").to_owned(), d);
        }
        assert_eq!(
            app.team_line("t1").as_deref(),
            Some("Team · c · Builder: Answered"),
            "a status from a newer host shows the bot alone"
        );
        assert_eq!(app.team_line("t2"), None);
    }
}
