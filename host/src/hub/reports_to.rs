//! The team's structure: a bot may report to another (`BotConfig::reports_to`). The bot it names is one of the user's
//! bots, never itself, and no chain of bots reporting on leads back to where it started.

use crate::store::{BotConfig, DEFAULT_THREADS, Store, WorktreeMode};
use anyhow::{Result, bail};
use std::collections::HashSet;

/// Settles `cfg`'s `reportsTo` before it is saved over `before` (none: a new bot): a bot it names that is gone
/// since (deleted, hidden away as a group or thread can't be) is let go when the edit doesn't name it again, and a
/// bot that starts reporting gets its own worktree per thread and room for a few threads at once, unless this edit
/// sets those too.
pub(super) fn settle(store: &Store, cfg: &mut BotConfig, before: Option<&BotConfig>) -> Result<()> {
    // An empty id (the phones' "no one") is none.
    if cfg.reports_to.as_deref().is_some_and(str::is_empty) {
        cfg.reports_to = None;
    }
    let Some(boss) = cfg.reports_to.clone() else { return Ok(()) };
    if cfg.is_group() || cfg.is_thread() {
        bail!("only a bot reports to another: a group or a thread can't");
    }
    let kept = before.and_then(|b| b.reports_to.as_deref()) == Some(boss.as_str());
    if boss == cfg.id {
        bail!("a bot can't report to itself");
    }
    if member(store, &boss).is_none() {
        if kept {
            cfg.reports_to = None;
            return Ok(());
        }
        bail!("reportsTo names no bot of the team: {boss}");
    }
    // Up the chain from the bot it names: back at this one, it would report to itself.
    let mut seen = HashSet::from([cfg.id.clone()]);
    let mut at = Some(boss);
    while let Some(bot) = at {
        if !seen.insert(bot.clone()) {
            let name = store.bot(&bot).ok().flatten().map_or(bot, |row| row.config.name);
            bail!("reportsTo would make a loop: {name} already reports, through others, to {}", cfg.name);
        }
        at = member(store, &bot).and_then(|cfg| cfg.reports_to);
    }
    if before.is_none_or(|b| b.reports_to.is_none()) {
        let (threads, worktrees) =
            before.map_or((Some(DEFAULT_THREADS), WorktreeMode::default()), |b| (b.max_threads, b.worktree_mode));
        if cfg.max_threads == threads {
            cfg.max_threads = Some(DEFAULT_THREADS);
        }
        if cfg.worktree_mode == worktrees {
            cfg.worktree_mode = WorktreeMode::Always;
        }
    }
    Ok(())
}

/// Bot `id`'s settings, when it is a bot of the team.
fn member(store: &Store, id: &str) -> Option<BotConfig> {
    let row = store.bot(id).ok().flatten().filter(|row| !row.deleted)?;
    (!row.config.is_group() && !row.config.is_thread()).then_some(row.config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::calls::context::tests::bot;

    fn store(bots: &[(&str, Option<&str>)]) -> Store {
        let store = Store::open(std::path::Path::new(":memory:")).expect("a store");
        for (id, boss) in bots {
            let mut cfg = bot(id, id, "/tmp");
            cfg.reports_to = boss.map(str::to_owned);
            store.save_bot(&cfg).expect("saved");
        }
        store
    }

    fn reporting(id: &str, boss: &str) -> BotConfig {
        BotConfig { reports_to: Some(boss.to_owned()), ..bot(id, id, "/tmp") }
    }

    #[test]
    fn a_bot_reports_to_a_bot_of_the_team() {
        let store = store(&[("pm", None), ("dev", None)]);
        let mut dev = reporting("dev", "pm");
        settle(&store, &mut dev, Some(&bot("dev", "dev", "/tmp"))).expect("dev reports to pm");
        assert_eq!(dev.reports_to.as_deref(), Some("pm"));
    }

    #[test]
    fn an_unknown_bot_itself_and_a_loop_are_refused() {
        let store = store(&[("pm", Some("lead")), ("lead", None), ("dev", Some("pm"))]);
        let refusal = |cfg: &mut BotConfig| settle(&store, cfg, None).expect_err("refused").to_string();
        assert!(refusal(&mut reporting("x", "nobody")).contains("names no bot"), "an unknown bot");
        assert!(refusal(&mut reporting("lead", "lead")).contains("itself"), "itself");
        let looped = refusal(&mut reporting("lead", "dev"));
        assert!(looped.contains("loop"), "lead → dev → pm → lead: {looped}");
    }

    #[test]
    fn a_bot_it_reported_to_that_is_gone_is_let_go() {
        let store = store(&[]);
        let before = reporting("dev", "gone");
        let mut dev = before.clone();
        settle(&store, &mut dev, Some(&before)).expect("an edit of something else still saves");
        assert_eq!(dev.reports_to, None);
    }

    #[test]
    fn a_bot_that_starts_reporting_gets_a_worktree_per_thread_and_a_few_threads() {
        let store = store(&[("pm", None)]);
        let before = BotConfig { max_threads: Some(1), ..bot("dev", "dev", "/tmp") };
        let mut dev = BotConfig { reports_to: Some("pm".into()), ..before.clone() };
        settle(&store, &mut dev, Some(&before)).expect("settled");
        assert_eq!((dev.max_threads, dev.worktree_mode), (Some(DEFAULT_THREADS), WorktreeMode::Always));

        // What the same edit sets stays.
        let mut chosen = BotConfig { max_threads: Some(2), worktree_mode: WorktreeMode::Off, ..dev.clone() };
        chosen.reports_to = Some("pm".into());
        settle(&store, &mut chosen, Some(&before)).expect("settled");
        assert_eq!((chosen.max_threads, chosen.worktree_mode), (Some(2), WorktreeMode::Off));

        // Already reporting: later edits keep what the user set.
        let mut later = BotConfig { max_threads: Some(1), ..dev.clone() };
        settle(&store, &mut later, Some(&dev)).expect("settled");
        assert_eq!(later.max_threads, Some(1));
    }
}
