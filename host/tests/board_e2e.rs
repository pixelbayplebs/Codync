//! The task board against a real host (docs/features/task-board.md): off it refuses its methods and the `chat` server
//! lists no card tools; on, a card the user adds goes out as a `card` event and comes back in the catch-up, Start gives
//! its bot a thread whose status moves the card to Review, the user's "fix X" comment sends it back to To do, and a
//! bot's card tools work over the `chat` server.

use common::host::Host;
use serde_json::{Value, json};
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

async fn wait<T>(what: &str, mut check: impl AsyncFnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(found) = check().await {
            return found;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// The tool names `codync-host mcp chat --bot <bot> <flags>` lists.
async fn listed(host: &Host, bot: &str, flags: &[&str]) -> Vec<String> {
    let port = host.base.rsplit(':').next().expect("the host's port");
    let mut child = Command::new(env!("CARGO_BIN_EXE_codync-host"))
        .args(["mcp", "chat", "--bot", bot, "--port", port])
        .args(flags)
        .env("CODYNC_HOME", &host.home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .expect("codync-host mcp chat starts");
    let mut stdin = child.stdin.take().expect("its stdin");
    let mut lines = BufReader::new(child.stdout.take().expect("its stdout")).lines();
    let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "clientInfo": {"name": "e2e"}}});
    let ask = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}});
    stdin.write_all(format!("{init}\n{ask}\n").as_bytes()).await.expect("the server reads");
    let answer = loop {
        let line = tokio::time::timeout(Duration::from_secs(60), lines.next_line())
            .await
            .expect("it answers in time")
            .expect("its stdout")
            .expect("a line");
        let msg: Value = serde_json::from_str(&line).expect("JSON-RPC");
        if msg["id"] == 2 {
            break msg;
        }
    };
    let tools = answer["result"]["tools"].as_array().expect("a tool list").clone();
    tools.iter().filter_map(|t| t["name"].as_str().map(str::to_owned)).collect()
}

async fn card_tool(host: &Host, bot: &str, name: &str, arguments: Value) -> (bool, Value) {
    host.post("chatCall", &json!({"botId": bot, "name": name, "arguments": arguments})).await
}

#[tokio::test]
async fn off_the_board_is_absent_and_on_its_cards_move_with_their_work() {
    let host = Host::start().await;
    let bot = host.fixture_bot("Mika", "work_agent.py", "").await;

    // Off: refused, no card tools, nothing in the hello but the switch.
    let hello = host.call("hello", json!({})).await;
    assert_eq!((hello["taskBoard"].as_bool(), hello["taskBoardIdeas"].as_bool()), (Some(false), Some(false)));
    let refused = host.refused("addCard", json!({"title": "Ship it"})).await;
    assert!(refused.contains("task board is off"), "{refused}");
    let (ok, refused) = card_tool(&host, &bot, "add_card", json!({"title": "Ship it"})).await;
    assert!(!ok && refused["error"].as_str().unwrap_or_default().contains("task board is off"), "{refused}");
    assert!(!listed(&host, &bot, &[]).await.iter().any(|n| n == "add_card"), "off: no card tools");
    let refused = host.refused("setTaskBoardIdeas", json!({"enabled": true})).await;
    assert!(refused.contains("task board is off"), "{refused}");

    host.call("setTaskBoard", json!({"enabled": true})).await;
    let tools = listed(&host, &bot, &["--board"]).await;
    for tool in ["add_card", "move_card", "comment_card", "list_cards"] {
        assert!(tools.iter().any(|n| n == tool), "{tool} missing from {tools:?}");
    }
    let mut events = host.events().await;

    // The user's card, started: its thread does it and reports, and the card waits in Review.
    let card = host.call("addCard", json!({"title": "Check the README", "body": "typos only", "botId": bot})).await;
    let id = card["card"]["id"].as_str().expect("an id").to_owned();
    assert_eq!(card["card"]["column"], "ideas");
    wait("the card event", async || {
        let event = events.recv().await?;
        (event["type"] == "card" && event["card"]["id"] == id.as_str()).then_some(())
    })
    .await;
    // Started twice at once (a double click, two devices): one thread.
    let body = json!({"id": id});
    let (first, second) = tokio::join!(host.post("startCard", &body), host.post("startCard", &body));
    let started = [&first, &second].into_iter().filter(|(ok, _)| *ok).map(|(_, v)| v.clone()).collect::<Vec<_>>();
    assert_eq!(started.len(), 1, "{first:?} {second:?}");
    assert!(started[0]["card"]["taskId"].is_string(), "{started:?}");
    let reviewed = wait("the card in Review", async || {
        let cards = host.call("boardCards", json!({})).await;
        let card = cards["cards"].as_array()?.iter().find(|c| c["id"] == id.as_str())?.clone();
        (card["column"] == "review").then_some(card)
    })
    .await;
    assert_eq!(reviewed["taskStatus"], "done", "{reviewed}");

    // "fix X" from the user: back to To do.
    let fixed = host.call("commentCard", json!({"id": id, "text": "fix the heading too"})).await;
    assert_eq!(fixed["card"]["column"], "todo");

    // A bot's card tools.
    let (ok, added) = card_tool(&host, &bot, "add_card", json!({"title": "Idea from the bot", "column": "todo"})).await;
    assert!(ok, "{added}");
    assert_eq!((added["card"]["botId"].as_str(), added["card"]["column"].as_str()), (Some(bot.as_str()), Some("todo")));
    let bots_card = added["card"]["id"].as_str().expect("an id").to_owned();
    let (ok, _) = card_tool(&host, &bot, "move_card", json!({"card": bots_card, "column": "review"})).await;
    assert!(ok);
    let (ok, _) = card_tool(&host, &bot, "comment_card", json!({"card": bots_card, "text": "ready"})).await;
    assert!(ok);
    let cards = host.call("boardCards", json!({})).await;
    let theirs = cards["cards"].as_array().expect("cards").iter().find(|c| c["id"] == bots_card.as_str()).cloned();
    let theirs = theirs.expect("the bot's card");
    assert_eq!(
        (theirs["column"].as_str(), theirs["comments"][0]["bot"].as_str()),
        (Some("review"), Some(bot.as_str()))
    );

    host.call("deleteCard", json!({"id": bots_card})).await;
    host.call("setTaskBoard", json!({"enabled": false})).await;
    assert!(host.refused("boardCards", json!({})).await.contains("task board is off"));
}

#[tokio::test]
async fn with_ideas_in_free_time_on_an_idle_bot_starts_its_top_idea_and_reports() {
    let host = Host::start_with(&[("CODYNC_BOARD_IDEAS_SECS", std::ffi::OsStr::new("1"))]).await;
    let bot = host.fixture_bot("Mika", "work_agent.py", "").await;
    host.call("setTaskBoard", json!({"enabled": true})).await;
    let card = host.call("addCard", json!({"title": "Look at the README", "botId": bot})).await;
    let id = card["card"]["id"].as_str().expect("an id").to_owned();
    let card_now = async || {
        let cards = host.call("boardCards", json!({})).await;
        cards["cards"].as_array()?.iter().find(|c| c["id"] == id.as_str()).cloned()
    };
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(card_now().await.expect("the card")["column"], "ideas", "off: the pass leaves ideas alone");
    host.call("setTaskBoardIdeas", json!({"enabled": true})).await;
    let reviewed = wait("the idea checked and in Review", async || {
        let card = card_now().await?;
        (card["column"] == "review").then_some(card)
    })
    .await;
    assert!(reviewed["taskId"].is_string(), "{reviewed}");
}
