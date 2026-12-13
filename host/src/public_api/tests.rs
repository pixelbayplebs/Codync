use super::*;
use crate::api::devices::{Caller, permit};
use serde_json::json;

#[test]
fn a_token_is_shown_once_kept_only_as_its_hash_and_stops_working_when_revoked() {
    let store = Store::open(std::path::Path::new(":memory:")).expect("a store");
    let (made, token) = tokens::create(&store, "Grafana", Scope::Read).expect("a token");
    assert!(token.starts_with("cdy_api_"), "{token}");
    let kept = store.kv_get("publicApi.tokens").expect("kept");
    assert!(!kept.contains(&token), "only its hash is kept");
    assert_eq!(made["scope"], "read");
    assert!(made.get("token").is_none() && made.get("hash").is_none(), "{made}");
    let id = made["id"].as_str().expect("an id").to_owned();
    assert_eq!(tokens::verify(&store, &token).map(|t| (t.id, t.scope)), Some((id.clone(), Scope::Read)));
    assert!(tokens::verify(&store, "cdy_api_guess").is_none());
    assert_eq!(tokens::list(&store)["tokens"][0]["name"], "Grafana");
    tokens::revoke(&store, &id).expect("revoked");
    assert!(tokens::verify(&store, &token).is_none(), "revoked at once");
    assert!(tokens::create(&store, " ", Scope::Read).is_err(), "a token needs a name");
}

#[test]
fn each_scope_reaches_the_methods_of_its_level_and_none_above() {
    let call = |scope, method: &str| permit(&Caller::Token { id: "t".into(), scope }, method).is_ok();
    assert!(call(Scope::Read, "hello") && call(Scope::Read, "history") && call(Scope::Read, "routines"));
    assert!(!call(Scope::Read, "updateBot") && !call(Scope::Read, "send") && !call(Scope::Read, "deleteBot"));
    assert!(
        call(Scope::BotsWrite, "updateBot") && call(Scope::BotsWrite, "saveRoutine") && call(Scope::BotsWrite, "hello")
    );
    assert!(!call(Scope::BotsWrite, "deleteBot") && !call(Scope::BotsWrite, "importBots"));
    assert!(call(Scope::Admin, "deleteBot") && call(Scope::Admin, "exportBots") && call(Scope::Admin, "setAutoResend"));
    for method in [
        "createApiToken",
        "revokeApiToken",
        "apiTokens",
        "setAccessRules",
        "mcpClientCreate",
        "respondPermission",
        "setScreenEnabled",
        "agentSetup",
    ] {
        assert!(!call(Scope::Admin, method), "{method} is never a token's");
    }
}

#[test]
fn a_token_of_any_scope_never_changes_what_a_bot_may_do_or_whom_it_reports_to() {
    for scope in [Scope::BotsWrite, Scope::Admin] {
        assert!(check(scope, "updateBot", &json!({"id": "b1", "name": "Ada", "description": "Reviews"})).is_ok());
        for field in [
            "mode",
            "model",
            "modelOptions",
            "reportsTo",
            "lead",
            "members",
            "mcpServers",
            "computer",
            "command",
            "loginProfile",
            "fallbacks",
        ] {
            let error = check(scope, "updateBot", &json!({"id": "b1", field: "x"})).expect_err(field);
            assert!(error.to_string().contains(field), "{error}");
            assert!(
                check(scope, "createBot", &json!({"name": "New", "backend": "claude", "cwd": "/tmp", field: "x"}))
                    .is_err(),
                "{field}"
            );
        }
        assert!(check(scope, "createBot", &json!({"name": "New", "backend": "claude", "cwd": "/tmp"})).is_ok());
    }
    assert!(check(Scope::BotsWrite, "updateBot", &json!(["not", "an", "object"])).is_err());
    assert!(check(Scope::BotsWrite, "startThread", &json!({"botId": "b1", "text": "Look"})).is_ok());
    let error = check(
        Scope::Admin,
        "startThread",
        &json!({"botId": "b1", "text": "Look", "setup": {"mode": "bypassPermissions"}}),
    );
    assert!(error.expect_err("a thread's own mode").to_string().contains("setup"));
}

#[test]
fn every_write_is_audited_with_its_token_and_reads_are_not() {
    let store = Store::open(std::path::Path::new(":memory:")).expect("a store");
    audit(&store, "t1", "hello", &json!({}), true);
    audit(&store, "t1", "updateBot", &json!({"id": "b1", "name": "Ada"}), true);
    audit(&store, "t2", "deleteBot", &json!({"id": "b2"}), false);
    let log = audited(&store);
    let rows = log.as_array().expect("rows");
    assert_eq!(rows.len(), 2, "{log}");
    assert_eq!(
        (rows[0]["token"].as_str(), rows[0]["method"].as_str(), rows[0]["ok"].as_bool()),
        (Some("t2"), Some("deleteBot"), Some(false)),
        "newest first"
    );
    assert_eq!(rows[1]["fields"], json!(["id", "name"]), "which fields, never their values");
    assert!(!log.to_string().contains("Ada"));
}
