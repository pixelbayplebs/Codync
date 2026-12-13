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
    boxed(&hub, "dev", &[("t1", TaskStatus::Working)]);
    moves::apply_tasks(&hub, "dev");
    assert_eq!(column(&hub), Column::InProgress);
    boxed(&hub, "dev", &[("t1", TaskStatus::Done)]);
    moves::apply_tasks(&hub, "dev");
    assert_eq!(column(&hub), Column::Review, "done work waits for the user's review");
    move_to(&hub, &card.id, Column::Done, By::User).expect("moved");
    boxed(&hub, "dev", &[("t1", TaskStatus::Done)]);
    moves::apply_tasks(&hub, "dev");
    assert_eq!(column(&hub), Column::Done, "an unchanged status leaves where the user put it");
    boxed(&hub, "dev", &[("t1", TaskStatus::Failed)]);
    moves::apply_tasks(&hub, "dev");
    assert_eq!(column(&hub), Column::Todo, "failed work goes back to To do");
    boxed(&hub, "other", &[("t1", TaskStatus::Working)]);
    moves::apply_tasks(&hub, "other");
    assert_eq!(column(&hub), Column::Todo, "another bot's task of that id moves nothing");
}

#[tokio::test]
async fn a_requests_status_between_bots_moves_its_card() {
    let hub = hub("delegation");
    hub.set_task_board(true).expect("saved");
    track::requested(&hub, "r1", "lead", "dev", None);
    let card = add(&hub, New { delegation_id: Some("r1".into()), ..new("Review the API") }, By::Bot).expect("added");
    let apply = |status| {
        track::moved(&hub, "r1", status);
        moves::apply_delegation(&hub, "r1");
    };
    let column = |hub: &Hub| load(&hub.store, &card.id).expect("the card").column;
    apply(track::Status::Working);
    assert_eq!(column(&hub), Column::InProgress);
    hub.set_task_board(false).expect("saved");
    apply(track::Status::Answered);
    assert_eq!(column(&hub), Column::InProgress, "off: nothing moves");
    hub.set_task_board(true).expect("saved");
    moves::apply_delegation(&hub, "r1");
    assert_eq!(column(&hub), Column::Review, "on again, it catches up");
}

#[tokio::test]
async fn an_idle_bots_top_idea_is_picked_and_nothing_else() {
    let hub = hub("ideas");
    for bot in ["dev", "ops"] {
        hub.store.save_bot(&crate::chat::calls::context::tests::bot(bot, bot, "/tmp")).expect("saved");
    }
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

/// Writes `bot`'s box as holding `tasks` (id, status), as the work module saves it.
fn boxed(hub: &Hub, bot: &str, tasks: &[(&str, TaskStatus)]) {
    let tasks: Vec<Value> = tasks
        .iter()
        .map(|(id, status)| json!({"id": id, "title": id, "brief": id, "status": status, "order": 0, "createdAt": 0}))
        .collect();
    hub.store.kv_set(&format!("work.{bot}"), &Value::from(tasks).to_string()).expect("saved");
}

/// A card of `bot`'s linked to its task `task`.
fn linked(hub: &Hub, bot: &str, task: &str) -> Card {
    let card = add(hub, new("Fix login"), By::User).expect("added");
    change(hub, &card.id, |card| {
        card.bot_id = Some(bot.into());
        card.task_id = Some(task.into());
        Ok(true)
    })
    .expect("linked")
}

#[tokio::test]
async fn a_late_box_change_moves_a_card_as_the_box_is_now() {
    let hub = hub("late");
    hub.set_task_board(true).expect("saved");
    let card = linked(&hub, "dev", "t1");
    boxed(&hub, "dev", &[("t1", TaskStatus::Working)]);
    boxed(&hub, "dev", &[("t1", TaskStatus::Done)]);
    // Both saves' passes run after the later save, the earlier one last.
    moves::apply_tasks(&hub, "dev");
    moves::apply_tasks(&hub, "dev");
    assert_eq!(load(&hub.store, &card.id).expect("the card").column, Column::Review, "the box says done");
}

#[tokio::test]
async fn a_second_start_while_the_first_one_starts_is_refused() {
    let hub = hub("twice");
    hub.set_task_board(true).expect("saved");
    // The first Start's thread is made: the card has its task, whose status no box save has given it yet.
    let card = linked(&hub, "dev", "t1");
    let refused = moves::start(&hub, &card.id, None, By::User).expect_err("refused");
    assert_eq!(refused.to_string(), "a thread already works on this card");
}

#[tokio::test]
async fn off_every_change_is_refused_and_no_card_goes_out() {
    let hub = hub("off-all");
    hub.set_task_board(true).expect("saved");
    let card = add(&hub, new("Ship it"), By::User).expect("added");
    hub.set_task_board(false).expect("saved");
    let mut events = hub.events.subscribe();
    let edit = Edit { title: Some("Ship it now".into()), ..Edit::default() };
    let refused = [
        update(&hub, &card.id, edit).map(drop),
        move_to(&hub, &card.id, Column::Done, By::User).map(drop),
        comment(&hub, &card.id, "fix it", None).map(drop),
        delete(&hub, &card.id),
        moves::start(&hub, &card.id, Some("dev"), By::User).map(drop),
    ];
    for (i, refused) in refused.into_iter().enumerate() {
        assert_eq!(refused.expect_err("refused while off").to_string(), OFF, "call {i}");
    }
    moves::apply_delegation(&hub, "r1");
    let sent: Vec<Value> = std::iter::from_fn(|| events.try_recv().ok()).filter(|e| e["type"] == "card").collect();
    assert_eq!(sent, [] as [Value; 0], "off: no card goes out");
}

#[tokio::test]
async fn a_card_takes_so_many_comments_of_so_much_text_and_only_a_bot_or_request_that_exists() {
    let hub = hub("caps");
    hub.set_task_board(true).expect("saved");
    let ghost = add(&hub, New { bot_id: Some("ghost".into()), ..new("x") }, By::User).expect_err("no such bot");
    assert_eq!(ghost.to_string(), "no bot ghost on this computer");
    let long = "b".repeat(200);
    assert!(add(&hub, New { bot_id: Some(long), ..new("x") }, By::User).is_err(), "an id that long is no bot's");
    let request = add(&hub, New { delegation_id: Some("r9".into()), ..new("x") }, By::Bot).expect_err("no request");
    assert_eq!(request.to_string(), "no request r9 between this computer's bots");
    let card = add(&hub, new("Chatty"), By::User).expect("added");
    let too_long = comment(&hub, &card.id, &"x".repeat(MAX_COMMENT + 1), None).expect_err("too long");
    assert_eq!(too_long.to_string(), format!("a comment is at most {MAX_COMMENT} characters"));
    for i in 0..MAX_COMMENTS {
        comment(&hub, &card.id, &format!("note {i}"), Some("dev")).expect("commented");
    }
    let full = comment(&hub, &card.id, "one more", Some("dev")).expect_err("full");
    assert_eq!(full.to_string(), format!("a card holds at most {MAX_COMMENTS} comments"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tracked_requests_save_moves_its_card_by_itself() {
    let hub = hub("tracked");
    hub.set_task_board(true).expect("saved");
    track::requested(&hub, "r2", "lead", "dev", None);
    let card = add(&hub, New { delegation_id: Some("r2".into()), ..new("Review the API") }, By::Bot).expect("added");
    track::moved(&hub, "r2", track::Status::Answered);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while load(&hub.store, &card.id).expect("the card").column != Column::Review {
        assert!(std::time::Instant::now() < deadline, "the answered request never moved its card");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}
