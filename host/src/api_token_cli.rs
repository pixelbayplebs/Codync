//! `codync-host api-token`: API tokens for the public API ([public API](../../docs/reference/public-api.md)), as
//! the desktop app's Settings makes them.

use crate::local_api::local_call;
use crate::public_api::Scope;
use anyhow::Result;
use serde_json::json;

#[derive(clap::Subcommand)]
pub enum Action {
    /// Show every token (never its secret) and the latest writes made with one (the default).
    List,
    /// Make a token: printed this once, kept only as its hash.
    Create {
        /// What the token is for, as the list shows it.
        name: String,
        /// `read`, `bots:write` (also edits bots and routines, sends messages) or `admin` (also deletes, imports,
        /// exports and changes the computer's settings).
        #[arg(long, default_value = "read", value_parser = parse_scope)]
        scope: Scope,
    },
    /// Revoke a token by its id: it stops working at once.
    Revoke { id: String },
}

fn parse_scope(s: &str) -> Result<Scope, String> {
    serde_json::from_value(json!(s)).map_err(|_| "the scope is read, bots:write or admin".to_owned())
}

pub async fn run(port: u16, action: Action) -> Result<()> {
    match action {
        Action::List => {
            let list = local_call(port, "apiTokens", json!({})).await?;
            println!("{}", serde_json::to_string_pretty(&list)?);
        }
        Action::Create { name, scope } => {
            let made = local_call(port, "createApiToken", json!({"name": name, "scope": scope})).await?;
            println!("{}", made["token"].as_str().unwrap_or_default());
            eprintln!("Shown this once. It works only from this computer, on POST /api/<method> as a bearer token.");
        }
        Action::Revoke { id } => {
            local_call(port, "revokeApiToken", json!({"id": id})).await?;
        }
    }
    Ok(())
}
