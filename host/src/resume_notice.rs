//! The note a bot gets after the host came back from a stop it didn't make itself (a crash, the watchdog's abort, a
//! kill, a power cut): [resume notice](../../docs/features/host-watchdog.md#resume-notice). Each start leaves a mark
//! that only a clean stop takes away, so the next start knows. Off until the user names a bot.

use crate::hub::Hub;
use crate::store::Store;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// Left while a host runs; a clean stop removes it.
const RUNNING: &str = "host.running";
const BOT: &str = "resumeNotice.bot";
const TEXT: &str = "resumeNotice.text";
const MAX_TEXT: usize = 2000;
/// How long the host waits after its start, so the bots' sessions are back before the note asks for them.
const DELAY: Duration = Duration::from_secs(20);
const DEFAULT: &str = "[watchdog] Host {computer} restarted at {time} after it stopped unexpectedly. Check bot_status \
                       and BOARD, resume interrupted team tasks, and report briefly what you resumed.";

/// Whether the last host went away without a clean stop; marks this one as running.
pub fn started(data: &Path) -> bool {
    let unclean = data.join(RUNNING).exists();
    if let Err(error) = std::fs::write(data.join(RUNNING), crate::store::now_ms().to_string()) {
        tracing::warn!(error = format!("{error:#}"), "couldn't leave the host's running mark");
    }
    unclean
}

/// A clean stop: the next start sends no notice.
pub fn stopped(data: &Path) {
    match std::fs::remove_file(data.join(RUNNING)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            tracing::warn!(error = format!("{error:#}"), "couldn't clear the host's running mark");
        }
        _ => {}
    }
}

/// The notice, in the user's words (`{computer}` and `{time}` filled in) or the default ones.
pub fn notice(template: Option<&str>, computer: &str, time: &str) -> String {
    template.unwrap_or(DEFAULT).replace("{computer}", computer).replace("{time}", time)
}

/// `resumeNotice`: the bot that gets the notice and its own words, each null when unset.
pub fn settings(store: &Store) -> Value {
    json!({"botId": store.kv_get(BOT), "text": store.kv_get(TEXT)})
}

/// `setResumeNotice {botId, text}`: a bot of this computer, or null for off; a notice of its own up to 2000
/// characters, or null (or blank) for the default one.
pub fn set(store: &Store, b: &Value) -> Result<Value> {
    let bot = match &b["botId"] {
        Value::Null => None,
        Value::String(id) => {
            ensure!(store.bot(id)?.is_some(), "no bot {id}");
            Some(id.as_str())
        }
        _ => anyhow::bail!("botId must be a bot's id or null"),
    };
    let text = match &b["text"] {
        Value::Null => None,
        Value::String(text) => Some(text.trim()).filter(|t| !t.is_empty()),
        _ => anyhow::bail!("text must be a string or null"),
    };
    ensure!(text.is_none_or(|t| t.chars().count() <= MAX_TEXT), "the notice is over {MAX_TEXT} characters");
    put(store, BOT, bot)?;
    put(store, TEXT, text)?;
    Ok(settings(store))
}

fn put(store: &Store, key: &str, value: Option<&str>) -> Result<()> {
    match value {
        Some(value) => store.kv_set(key, value),
        None => store.kv_delete(key),
    }
}

/// After an unclean stop, sends the named bot the notice as the user's message, once the host has settled.
pub fn start(hub: &Arc<Hub>, unclean: bool) {
    let Some(bot) = hub.store.kv_get(BOT).filter(|_| unclean) else { return };
    let delay =
        std::env::var("CODYNC_RESUME_NOTICE_SECS").ok().and_then(|s| s.parse().ok()).map_or(DELAY, Duration::from_secs);
    let hub = hub.clone();
    tokio::spawn(async move {
        tokio::time::sleep(delay).await;
        let computer = crate::remote::managed::computer_name(&hub.store);
        let time = chrono::Local::now().format("%H:%M").to_string();
        let text = notice(hub.store.kv_get(TEXT).as_deref(), &computer, &time);
        let sent = crate::api::dispatch(
            &hub,
            &crate::api::devices::Caller::Local,
            "send",
            json!({"botId": bot, "text": text}),
        )
        .await
        .context("sending the resume notice");
        crate::analytics::capture(
            &hub,
            crate::analytics::Event::ResumeNoticeSent,
            serde_json::Map::from_iter([("ok".to_owned(), sent.is_ok().into())]),
        );
        if let Err(error) = sent {
            tracing::warn!(error = format!("{error:#}"), "couldn't send the resume notice");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn folder() -> std::path::PathBuf {
        let data = std::env::temp_dir().join(format!("codync-resume-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&data).expect("a folder");
        data
    }

    #[test]
    fn only_a_host_that_never_stopped_cleanly_counts_as_restarted() {
        let data = folder();
        assert!(!started(&data), "the first start");
        assert!(started(&data), "the last host went away without stopping: a crash, a kill or a power cut");
        stopped(&data);
        assert!(!started(&data), "a clean stop");
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn the_notice_names_the_computer_and_the_time_in_its_own_words_or_the_users() {
        let default = notice(None, "Work", "09:41");
        assert!(default.starts_with("[watchdog] Host Work restarted at 09:41"), "{default}");
        assert!(default.contains("bot_status") && default.contains("BOARD"), "{default}");
        assert_eq!(
            notice(Some("{computer} back at {time}, carry on"), "Work", "09:41"),
            "Work back at 09:41, carry on"
        );
    }

    #[test]
    fn the_target_is_off_until_set_and_takes_only_a_bot_that_exists_and_a_short_notice() {
        let store = Store::open(Path::new(":memory:")).expect("a store");
        assert_eq!(settings(&store), json!({"botId": null, "text": null}), "off unless set");
        assert!(set(&store, &json!({"botId": "nobody"})).is_err(), "no such bot");
        let pm: crate::store::BotConfig =
            serde_json::from_value(json!({"id": "b1", "name": "PM", "backend": "claude", "cwd": "/tmp"}))
                .expect("a bot");
        store.save_bot(&pm).expect("saved");
        assert_eq!(
            set(&store, &json!({"botId": "b1", "text": " Resume, please "})).expect("set"),
            json!({"botId": "b1", "text": "Resume, please"})
        );
        assert!(set(&store, &json!({"botId": "b1", "text": "x".repeat(2001)})).is_err(), "over 2000 characters");
        assert!(set(&store, &json!({"botId": 7})).is_err(), "not an id");
        assert_eq!(
            set(&store, &json!({"botId": null, "text": "  "})).expect("off"),
            json!({"botId": null, "text": null})
        );
        assert_eq!(settings(&store), json!({"botId": null, "text": null}));
    }
}
