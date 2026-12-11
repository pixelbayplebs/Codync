//! A profile's own settings, `<data folder>/profile.json`: its name, colour and port, and the agent logins its bots
//! may run on. Read once at start: `codync-host profile` changes it, and the profile's host restarts.

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

/// Stands for an agent's own login, the one the computer already has, in [`Profile::logins`].
pub const DEFAULT_LOGIN: &str = "default";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    pub port: u16,
    /// The login profiles its bots may run on, by id, and [`DEFAULT_LOGIN`]. An agent with none of its logins here
    /// may run on any of them.
    #[serde(default)]
    pub logins: Vec<String>,
}

pub const FILE: &str = "profile.json";

/// This host's profile, when it runs as one.
pub fn current() -> Option<&'static Profile> {
    static CURRENT: OnceLock<Option<Profile>> = OnceLock::new();
    CURRENT
        .get_or_init(|| {
            super::shared_dir()?;
            let path = crate::service::data_dir().join(FILE);
            let read =
                std::fs::read(&path).map_err(anyhow::Error::from).and_then(|raw| Ok(serde_json::from_slice(&raw)?));
            read.map_err(
                |e| tracing::warn!(path = %path.display(), error = format!("{e:#}"), "couldn't read the profile"),
            )
            .ok()
        })
        .as_ref()
}

/// The login a bot of profile `name` runs on, from the one it `wanted` (none: the agent's default) and `listed`,
/// the profile's logins of that agent: a login the profile doesn't list is refused, and with no login picked the bot
/// takes the profile's first unless the profile lists the default one.
pub fn pick(name: &str, listed: &[&str], wanted: Option<String>) -> Result<Option<String>> {
    if listed.is_empty() {
        return Ok(wanted);
    }
    match wanted {
        Some(id) if listed.contains(&id.as_str()) => Ok(Some(id)),
        Some(_) => bail!("That login isn't one of profile {name}'s: pick one of its own logins."),
        None if listed.contains(&DEFAULT_LOGIN) => Ok(None),
        None => Ok(listed.first().map(|id| (*id).to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use super::pick;

    #[test]
    fn a_bot_runs_only_on_its_profiles_logins() {
        assert_eq!(
            pick("Work", &[], Some("x".into())).unwrap(),
            Some("x".into()),
            "an agent the profile doesn't limit"
        );
        assert_eq!(pick("Work", &["w1", "w2"], Some("w2".into())).unwrap(), Some("w2".into()));
        assert!(pick("Work", &["w1"], Some("p1".into())).is_err());
        assert_eq!(pick("Work", &["w1"], None).unwrap(), Some("w1".into()), "no pick: the profile's first");
        assert_eq!(pick("Work", &["default", "w1"], None).unwrap(), None);
        assert!(pick("Work", &["default"], Some("w1".into())).is_err());
    }
}
