//! `codync-host profile add|list|remove` and `--profile <name>`. The root data folder (`~/.codync`) is the first
//! profile and the folder the profiles share; every other one is `<root>/profiles/<slug>`.

use super::config::{FILE, Profile};
use anyhow::{Context, Result, bail};
use clap::Subcommand;
use std::path::{Path, PathBuf};

#[derive(Subcommand)]
pub enum Action {
    /// List the profiles: name, port and data folder.
    List,
    /// Add a profile. The first one added also names the root folder's own profile (`--root-name`).
    Add {
        name: String,
        /// Its port; default the first free one from 19230.
        #[arg(long)]
        port: Option<u16>,
        /// A colour for the apps, such as `#f97316`.
        #[arg(long)]
        color: Option<String>,
        /// A login profile id (or `default`) its bots may run on; repeat for more. None: any.
        #[arg(long = "login")]
        logins: Vec<String>,
        /// The name of the root folder's own profile, if it has none yet.
        #[arg(long, default_value = "Main")]
        root_name: String,
    },
    /// Move a profile's folder to `<root>/profiles-removed/`, kept until you delete it. The root's own can't go.
    Remove { name: String },
}

/// Where profile `name` lives, under `root`: the root itself for its own profile.
fn find(root: &Path, name: &str) -> Result<PathBuf> {
    all(root)
        .into_iter()
        .find(|(_, p)| p.name.eq_ignore_ascii_case(name))
        .map(|(dir, _)| dir)
        .with_context(|| format!("no profile named {name}: `codync-host profile list` shows them"))
}

fn read(dir: &Path) -> Option<Profile> {
    serde_json::from_slice(&std::fs::read(dir.join(FILE)).ok()?).ok()
}

fn write(dir: &Path, profile: &Profile) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join(FILE), serde_json::to_vec_pretty(profile)?)?;
    Ok(())
}

/// Every profile under `root`, the root's own first.
pub fn all(root: &Path) -> Vec<(PathBuf, Profile)> {
    let mut out: Vec<_> = read(root).map(|p| (root.to_path_buf(), p)).into_iter().collect();
    let mut others: Vec<_> = std::fs::read_dir(root.join("profiles"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| read(&e.path()).map(|p| (e.path(), p)))
        .collect();
    others.sort_by(|a, b| a.1.name.cmp(&b.1.name));
    out.extend(others);
    out
}

fn slug(name: &str) -> String {
    let s: String =
        name.trim().to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    s.trim_matches('-').to_owned()
}

pub fn run(root: &Path, action: Action) -> Result<()> {
    match action {
        Action::List => {
            for (dir, p) in all(root) {
                println!("{}\t{}\t{}", p.name, p.port, dir.display());
            }
        }
        Action::Add { name, port, color, logins, root_name } => {
            let dir = root.join("profiles").join(slug(&name));
            if slug(&name).is_empty() {
                bail!("a profile's name needs a letter or digit");
            }
            let existing = all(root);
            if existing.iter().any(|(d, p)| p.name.eq_ignore_ascii_case(&name) || *d == dir) {
                bail!("there is a profile named {name} already");
            }
            if read(root).is_none() {
                write(root, &Profile { name: root_name, port: crate::service::DEFAULT_PORT, ..Profile::default() })?;
            }
            let used: Vec<u16> = all(root).iter().map(|(_, p)| p.port).collect();
            let port = port
                .unwrap_or_else(|| (19230..=u16::MAX).find(|p| !used.contains(p)).expect("a free port above 19230"));
            if used.contains(&port) {
                bail!("port {port} is another profile's");
            }
            write(&dir, &Profile { name: name.clone(), color, port, logins })?;
            println!("added {name} on port {port}: codync-host serve --profile \"{name}\"");
        }
        Action::Remove { name } => {
            let dir = find(root, &name)?;
            if dir == root {
                bail!("the root folder's own profile can't be removed");
            }
            let to = root.join("profiles-removed").join(format!("{}-{}", slug(&name), crate::store::now_ms()));
            std::fs::create_dir_all(to.parent().expect("a folder under the root"))?;
            std::fs::rename(&dir, &to)
                .with_context(|| format!("moving {} (is its host still running?)", dir.display()))?;
            println!("moved {name} to {}", to.display());
        }
    }
    Ok(())
}

/// Called first thing, before any thread starts: `--profile <name>` makes this process that profile's (its data
/// folder, and the root as the shared folder). The port, when not given, is the profile's (`port`).
pub fn enter_from_args() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let Some(name) = args.iter().position(|a| a == "--profile").and_then(|i| args.get(i + 1)) else { return Ok(()) };
    let root = crate::service::data_dir();
    let dir = find(&root, name)?;
    // SAFETY: called from `main` before the runtime or any other thread exists, so nothing reads the environment
    // meanwhile.
    unsafe {
        std::env::set_var("CODYNC_HOME", &dir);
        std::env::set_var("CODYNC_SHARED", &root);
    }
    Ok(())
}

/// `port`, or this profile's when `port` is the default one.
pub fn port_or(port: u16) -> u16 {
    match super::config::current() {
        Some(p) if port == crate::service::DEFAULT_PORT => p.port,
        _ => port,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_are_added_listed_and_removed_under_the_root() {
        let root = std::env::temp_dir().join(format!("codync-profiles-{}", uuid::Uuid::new_v4()));
        let add = |name: &str| Action::Add {
            name: name.into(),
            port: None,
            color: None,
            logins: vec![],
            root_name: "Personal".into(),
        };
        run(&root, add("Work")).unwrap();
        run(&root, add("Client X")).unwrap();
        assert!(run(&root, add("work")).is_err(), "names are unique");
        let names: Vec<(String, u16)> = all(&root).into_iter().map(|(_, p)| (p.name, p.port)).collect();
        assert_eq!(names[0], ("Personal".into(), crate::service::DEFAULT_PORT));
        assert_eq!(names.len(), 3);
        assert!(names[1..].iter().all(|(_, port)| *port >= 19230));
        assert!(run(&root, Action::Remove { name: "Personal".into() }).is_err());
        run(&root, Action::Remove { name: "work".into() }).unwrap();
        assert_eq!(all(&root).len(), 2);
        std::fs::remove_dir_all(root).unwrap();
    }
}
