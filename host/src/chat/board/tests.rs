use super::*;
use crate::remote::identity::Identity;
use std::sync::Arc;

fn hub(name: &str) -> Arc<Hub> {
    let dir = std::env::temp_dir().join(format!("codync-board-{name}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let store = Store::open(std::path::Path::new(":memory:")).expect("a store");
    Hub::new(store, name.into(), Identity::load_or_create(&dir).expect("an identity"), "test".into(), 0)
}

fn new(title: &str) -> New {
    New { title: title.into(), ..New::default() }
}

#[tokio::test]
async fn off_by_default_the_board_refuses_and_sends_nothing() {
    let hub = hub("off");
    assert!(!hub.task_board(), "off by default");
    let refused = add(&hub, new("Ship it"), By::User).expect_err("refused while off");
    assert_eq!(refused.to_string(), OFF);
    assert_eq!(since(&hub, 0), [] as [Value; 0]);
}

#[tokio::test]
async fn cards_go_out_with_a_rev_and_come_back_in_the_catch_up_while_the_board_is_on() {
    let hub = hub("on");
    let mut events = hub.events.subscribe();
    hub.set_task_board(true).expect("saved");
    let heard = std::iter::from_fn(|| events.try_recv().ok()).find(|e| e["type"] == "taskBoard");
    assert_eq!(heard, Some(json!({"type": "taskBoard", "enabled": true})), "connected apps hear the switch");
    let card = add(&hub, new("  Ship it "), By::User).expect("added");
    assert_eq!((card.title.as_str(), card.column), ("Ship it", Column::Ideas));
    let sent = std::iter::from_fn(|| events.try_recv().ok()).find(|e| e["type"] == "card").expect("it goes out");
    assert_eq!(sent["card"]["column"], "ideas");
    let rev = sent["rev"].as_i64().expect("a rev");
    let moved = move_to(&hub, &card.id, Column::InProgress, By::User).expect("moved");
    assert_eq!(moved.column, Column::InProgress);
    let caught = since(&hub, rev);
    assert_eq!(caught.len(), 1, "{caught:?}");
    assert_eq!(caught[0]["card"]["column"], "inProgress");
    delete(&hub, &card.id).expect("deleted");
    assert_eq!(since(&hub, 0)[0]["card"]["deleted"], true, "the tombstone goes out so apps drop it");
    assert_eq!(list(&hub.store), [] as [Card; 0]);
    assert!(add(&hub, new(""), By::User).is_err(), "a card needs a title");
    hub.set_task_board(false).expect("saved");
    assert!(since(&hub, 0).is_empty(), "off: nothing in the catch-up");
}

#[tokio::test]
async fn the_users_comment_on_a_card_in_review_sends_it_back_to_do_and_a_bots_does_not() {
    let hub = hub("comment");
    hub.set_task_board(true).expect("saved");
    let card = add(&hub, New { column: Some(Column::Review), ..new("Login page") }, By::User).expect("added");
    let card = comment(&hub, &card.id, "looks done", Some("dev")).expect("commented");
    assert_eq!(card.column, Column::Review, "a bot's comment leaves it");
    let card = comment(&hub, &card.id, "fix the button colour", None).expect("commented");
    assert_eq!(card.column, Column::Todo, "fix X sends it back to To do");
    assert_eq!(card.comments.len(), 2);
    assert_eq!(card.comments[0].bot.as_deref(), Some("dev"));
    let card = comment(&hub, &card.id, "and the font", None).expect("commented");
    assert_eq!(card.column, Column::Todo, "elsewhere a comment moves nothing");
}

#[tokio::test]
async fn its_tasks_status_moves_a_card_once_per_change() {
    let hub = hub("task");
    hub.set_task_board(true).expect("saved");
    let card = add(&hub, new("Fix login"), By::User).expect("added");
    change(&hub, &card.id, |card| {
        card.bot_id = Some("dev".into());
        card.task_id = Some("t1".into());
        Ok(true)
    })
    .expect("linked");
    let column = |hub: &Hub| load(&hub.store, &card.id).expect("the card").column;
    moves::apply_tasks(&hub, "dev", &[("t1".into(), TaskStatus::Working)]);
    assert_eq!(column(&hub), Column::InProgress);
    moves::apply_tasks(&hub, "dev", &[("t1".into(), TaskStatus::Done)]);
    assert_eq!(column(&hub), Column::Review, "done work waits for the user's review");
    move_to(&hub, &card.id, Column::Done, By::User).expect("moved");
    moves::apply_tasks(&hub, "dev", &[("t1".into(), TaskStatus::Done)]);
    assert_eq!(column(&hub), Column::Done, "an unchanged status leaves where the user put it");
    moves::apply_tasks(&hub, "dev", &[("t1".into(), TaskStatus::Failed)]);
    assert_eq!(column(&hub), Column::Todo, "failed work goes back to To do");
    moves::apply_tasks(&hub, "other", &[("t1".into(), TaskStatus::Working)]);
    assert_eq!(column(&hub), Column::Todo, "another bot's task of that id moves nothing");
}

#[tokio::test]
async fn a_requests_status_between_bots_moves_its_card() {
    let hub = hub("delegation");
    hub.set_task_board(true).expect("saved");
    let card = add(&hub, New { delegation_id: Some("r1".into()), ..new("Review the API") }, By::Bot).expect("added");
    let column = |hub: &Hub| load(&hub.store, &card.id).expect("the card").column;
    moves::apply_delegation(&hub, "r1", track::Status::Working);
    assert_eq!(column(&hub), Column::InProgress);
    moves::apply_delegation(&hub, "r1", track::Status::Answered);
    assert_eq!(column(&hub), Column::Review);
    hub.set_task_board(false).expect("saved");
    moves::apply_delegation(&hub, "r1", track::Status::Failed);
    assert_eq!(column(&hub), Column::Review, "off: nothing moves");
}

#[tokio::test]
async fn an_idle_bots_top_idea_is_picked_and_nothing_else() {
    let hub = hub("ideas");
    hub.set_task_board(true).expect("saved");
    let first = add(&hub, New { bot_id: Some("dev".into()), ..new("First idea") }, By::User).expect("added");
    add(&hub, New { bot_id: Some("dev".into()), ..new("Second idea") }, By::User).expect("added");
    add(&hub, new("Nobody's idea"), By::User).expect("added");
    add(&hub, New { bot_id: Some("ops".into()), column: Some(Column::Todo), ..new("Not an idea") }, By::User)
        .expect("added");
    assert!(ideas::picks(&hub, |_| true).is_empty(), "the Ideas pass is off");
    hub.set_board_ideas(true).expect("saved");
    assert_eq!(ideas::picks(&hub, |_| true), vec![first.id.clone()], "one card a bot, its top one");
    assert!(ideas::picks(&hub, |bot| bot != "dev").is_empty(), "a busy bot takes none");
}
