//! API tokens: made and revoked only on this computer (the desktop app's Settings, `codync-host api-token`), shown
//! once and kept as their sha256.

use crate::LockExt;
use crate::store::{Store, now_ms};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::Mutex;

const KV: &str = "publicApi.tokens";
const PREFIX: &str = "cdy_api_";
const MAX_TOKENS: usize = 50;

/// What a token reaches, each level everything below it too.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Scope {
    #[serde(rename = "read")]
    Read,
    #[serde(rename = "bots:write")]
    BotsWrite,
    #[serde(rename = "admin")]
    Admin,
}

impl Scope {
    pub fn name(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::BotsWrite => "bots:write",
            Self::Admin => "admin",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Token {
    pub id: String,
    pub name: String,
    pub scope: Scope,
    hash: String,
    created_at: i64,
    last_used_at: Option<i64>,
}

impl Token {
    fn json(&self) -> Value {
        json!({"id": self.id, "name": self.name, "scope": self.scope, "createdAt": self.created_at,
            "lastUsedAt": self.last_used_at})
    }
}

fn hash(token: &str) -> String {
    crate::chat::files::digest_hex(&Sha256::digest(token.as_bytes()))
}

fn change<T>(store: &Store, f: impl FnOnce(&mut Vec<Token>) -> Result<T>) -> Result<T> {
    static LOCK: Mutex<()> = Mutex::new(());
    let _g = LOCK.locked();
    let mut all: Vec<Token> = store.kv_get_json(KV).unwrap_or_default();
    let out = f(&mut all)?;
    store.kv_set_json(KV, &all)?;
    Ok(out)
}

/// `createApiToken {name, scope}`: a new token, returned this once beside what is kept of it.
pub fn create(store: &Store, name: &str, scope: Scope) -> Result<(Value, String)> {
    let name = name.trim();
    ensure!(!name.is_empty(), "a token needs a name");
    ensure!(name.chars().count() <= 100, "a token's name is at most 100 characters");
    let mut secret = [0u8; 32];
    getrandom::fill(&mut secret).map_err(|_| anyhow::anyhow!("couldn't make a token"))?;
    let token = format!("{PREFIX}{}", crate::chat::files::digest_hex(&secret));
    let made = Token {
        id: uuid::Uuid::new_v4().to_string(),
        name: name.to_owned(),
        scope,
        hash: hash(&token),
        created_at: now_ms(),
        last_used_at: None,
    };
    change(store, |all| {
        ensure!(all.len() < MAX_TOKENS, "at most {MAX_TOKENS} API tokens");
        all.push(made.clone());
        Ok(())
    })?;
    Ok((made.json(), token))
}

/// `revokeApiToken {id}`: the token stops working at once.
pub fn revoke(store: &Store, id: &str) -> Result<()> {
    change(store, |all| {
        let before = all.len();
        all.retain(|t| t.id != id);
        ensure!(all.len() < before, "unknown API token");
        Ok(())
    })
}

/// `apiTokens`: every token, without its secret.
pub fn list(store: &Store) -> Value {
    let all: Vec<Token> = store.kv_get_json(KV).unwrap_or_default();
    json!({"tokens": all.iter().map(Token::json).collect::<Vec<_>>(), "audit": super::audited(store)})
}

/// The token `given` stands for, noting its use; `None` for anything else.
pub fn verify(store: &Store, given: &str) -> Option<Token> {
    if !given.starts_with(PREFIX) {
        return None;
    }
    let wanted = hash(given);
    // Hashes of 256-bit random tokens: a timing difference tells nothing worth having.
    change(store, |all| {
        let token = all.iter_mut().find(|t| t.hash == wanted).context("unknown")?;
        token.last_used_at = Some(now_ms());
        Ok(token.clone())
    })
    .ok()
}
