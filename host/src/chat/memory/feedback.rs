//! Feedback the bot's memory gained (a note in a `feedback/` folder, or of `type: feedback`) goes whole into the
//! session's next message, its own writes included, so a rule saved now holds from the next turn on, not only after
//! a compaction renders the opening again (docs/features/memory.md).

use super::{announced_key, base_key, files, rev_number};
use crate::store::{BotConfig, Store};
use codync_agent::acp::truncate;
use codync_mem::files as mf;

/// The most of one feedback note a message carries, in bytes; past it, the bot reads the file.
pub const FEEDBACK_FILE_MAX: usize = 4_000;
/// The most of all the feedback notes one message carries, in bytes.
pub const FEEDBACK_TOTAL_MAX: usize = 12_000;

/// The revision of memory whose feedback a session heard whole.
pub(super) fn key(bot: &str, session: &str) -> String {
    format!("memory.feedback.{bot}.{session}")
}

/// Whether a note holds how the user wants the work done.
fn is_feedback(name: &str, content: &str) -> bool {
    name.split('/').rev().skip(1).any(|folder| folder == "feedback")
        || mf::field(content, "type").is_some_and(|kind| kind == "feedback")
}

/// The feedback notes `cfg` sees that changed since `session` last heard them whole, newest first: what they are
/// named in the notice (`your feedback/language.md`), and their content.
fn changed(store: &Store, cfg: &BotConfig, session: &str) -> Vec<(String, String, i64)> {
    let heard = store
        .kv_get(&key(&cfg.id, session))
        .or_else(|| store.kv_get(&announced_key(&cfg.id, session)).filter(|heard| !heard.is_empty()))
        .or_else(|| store.kv_get(&base_key(&cfg.id)))
        .unwrap_or_default();
    let after = rev_number(&heard);
    let mut notes = Vec::new();
    for layer in files::layers(cfg) {
        let whose = if layer.is_some() { "your" } else { "shared" };
        let read = store.memory_read(|c| {
            let mut found = Vec::new();
            for file in mf::layer(c, layer.as_deref())? {
                if file.deleted || file.rev <= after || file.name == mf::MAIN {
                    continue;
                }
                if let Some(content) = mf::current(c, layer.as_deref(), &file.name)?
                    && is_feedback(&file.name, &content)
                {
                    found.push((format!("{whose} {}", file.name), content, file.rev));
                }
            }
            Ok(found)
        });
        match read {
            Ok(found) => notes.extend(found),
            Err(error) => tracing::warn!(bot = %cfg.id, error = format!("{error:#}"), "couldn't read feedback notes"),
        }
    }
    notes.sort_by_key(|(_, _, rev)| std::cmp::Reverse(*rev));
    notes
}

/// The feedback block of the session's next memory notice, and the names it carries whole (the notice's one line
/// needn't name them). None when no feedback changed.
pub(super) fn block(store: &Store, cfg: &BotConfig, session: &str) -> Option<(String, Vec<String>)> {
    let notes = changed(store, cfg, session);
    if notes.is_empty() {
        return None;
    }
    let mut left = FEEDBACK_TOTAL_MAX;
    let mut parts = vec!["Feedback saved to memory: follow it from now on.".to_owned()];
    let mut names = Vec::new();
    for (name, content, _) in notes {
        let room = left.min(FEEDBACK_FILE_MAX);
        let body = if content.len() > room {
            format!("{}\n[cut: read {name} for the rest]", truncate(&content, room))
        } else {
            content.trim_end().to_owned()
        };
        left = left.saturating_sub(body.len());
        parts.push(format!("--- {name} ---\n{body}"));
        names.push(name);
        if left == 0 {
            break;
        }
    }
    Some((parts.join("\n"), names))
}
