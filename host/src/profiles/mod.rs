//! Profiles (fork feature, `docs/plans/profiles.md`): several hosts on one computer, each its own computer to the
//! phone, sharing bots through a common folder named by `CODYNC_SHARED`. Unset, nothing here does anything.

pub mod cli;
pub mod config;
pub mod shared_bots;
pub mod shared_kv;

use std::path::PathBuf;

/// The folder the profiles on this computer share, if this host runs as one of them.
pub fn shared_dir() -> Option<PathBuf> {
    std::env::var_os("CODYNC_SHARED").filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// Where the files the profiles share live: the shared folder, or this host's data folder when it isn't a profile.
pub fn shared_or_data_dir() -> PathBuf {
    shared_dir().unwrap_or_else(crate::service::data_dir)
}
