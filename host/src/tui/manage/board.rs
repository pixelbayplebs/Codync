//! The task board (docs/features/task-board.md), while the computer has it on: the palette's "Task board" and "Check
//! ideas in free time" switch it (`setTaskBoard`, `setTaskBoardIdeas`), its "Board" opens the page of five columns,
//! kept by the `card` events. On the page ←→ pick the column, ↑↓ the card, `<` `>` move it, `a` adds an idea, `c`
//! comments, `s` starts its bot's thread, `D` deletes it.

use crossterm::event::{KeyCode, KeyEvent};
use serde_json::{Value, json};

use super::super::app::{After, App, Overlay};
use super::{Fields, Reply, Submit, name_fields};

/// The board's columns, left to right: the host's names and their titles.
pub const COLUMNS: [(&str, &str); 5] =
    [("ideas", "Ideas"), ("todo", "To do"), ("inProgress", "In progress"), ("review", "Review"), ("done", "Done")];

/// The page: the picked column and card in it.
#[derive(Default)]
pub struct Board {
    pub column: usize,
    pub row: usize,
}

/// Column `column`'s cards of `cards`, in their order.
pub fn column_cards(cards: &std::collections::BTreeMap<String, Value>, column: usize) -> Vec<&Value> {
    let mut list: Vec<&Value> = cards.values().filter(|c| c["column"] == COLUMNS[column].0).collect();
    list.sort_by_key(|c| c["order"].as_i64().unwrap_or_default());
    list
}

fn rev(card: &Value) -> i64 {
    card["rev"].as_i64().unwrap_or_default()
}

/// A card's one field, which can't be left empty.
fn card_fields(mut fields: Fields) -> Overlay {
    for input in &mut fields.inputs {
        input.required = true;
    }
    Overlay::Fields(Box::new(fields))
}

impl App {
    /// A board switch flipped; nothing before the `hello` says where it stands (or from a host without it).
    pub(in crate::tui) fn toggle_board(&mut self, ideas: bool) {
        let (method, on) =
            if ideas { ("setTaskBoardIdeas", self.task_board_ideas) } else { ("setTaskBoard", self.task_board) };
        if let Some(on) = on {
            self.call(method, json!({"enabled": !on}), After::TaskBoard(ideas));
        }
    }

    pub(in crate::tui) fn board_set(&mut self, ideas: bool, v: &Value) {
        let on = v["enabled"].as_bool();
        if ideas {
            // The palette row shows it on or off.
            self.task_board_ideas = on;
        } else {
            self.board_switched(on);
            self.flash(if on == Some(true) { "The task board is on" } else { "The task board is off" });
        }
    }

    /// The board as the computer has it now: off, its cards and page go.
    pub(in crate::tui) fn board_switched(&mut self, on: Option<bool>) {
        self.task_board = on;
        if on != Some(true) {
            self.cards.clear();
            self.overlays.retain(|o| !matches!(o, Overlay::Board(_)));
        }
    }

    /// A `card` event: kept by id, gone when deleted; one older than the card held changes nothing.
    pub(in crate::tui) fn card_changed(&mut self, card: &Value) {
        let Some(id) = card["id"].as_str() else { return };
        if self.cards.get(id).is_some_and(|held| rev(held) > rev(card)) {
            return;
        }
        if card["deleted"] == true {
            self.cards.remove(id);
        } else {
            self.cards.insert(id.to_owned(), card.clone());
        }
    }

    /// `boardCards` answered: every card, read again, with what changed since the read (a rev past all of its) kept.
    // shortcut: a card deleted while the read was on its way comes back until the next read; tombstones if it matters.
    pub(in crate::tui) fn cards_loaded(&mut self, v: &Value) {
        let read = v["cards"].as_array().map(Vec::as_slice).unwrap_or_default();
        let newest = read.iter().map(rev).max().unwrap_or_default();
        self.cards.retain(|_, held| rev(held) > newest);
        for card in read {
            self.card_changed(card);
        }
    }

    /// The palette's "Board".
    pub(in crate::tui) fn open_board(&mut self) {
        if self.task_board == Some(true) {
            self.call("boardCards", json!({}), After::BoardCards);
            self.overlays.push(Overlay::Board(Board::default()));
        } else {
            self.flash("The task board is off");
        }
    }

    pub(in crate::tui) fn board_key(&mut self, mut p: Board, k: KeyEvent) -> Option<Overlay> {
        let picked = column_cards(&self.cards, p.column)
            .get(p.row)
            .map(|c| (c["id"].as_str().unwrap_or_default().to_owned(), (*c).clone()));
        match k.code {
            KeyCode::Esc | KeyCode::Char('q') => return None,
            KeyCode::Left | KeyCode::Char('h') => p.column = p.column.saturating_sub(1),
            KeyCode::Right | KeyCode::Char('l') => p.column = (p.column + 1).min(COLUMNS.len() - 1),
            KeyCode::Down | KeyCode::Char('j') => p.row += 1,
            KeyCode::Up | KeyCode::Char('k') => p.row = p.row.saturating_sub(1),
            KeyCode::Char(c @ ('<' | '>')) => {
                if let Some((id, _)) = &picked {
                    let to = if c == '<' {
                        p.column.checked_sub(1)
                    } else {
                        Some(p.column + 1).filter(|&n| n < COLUMNS.len())
                    };
                    if let Some(to) = to {
                        self.call("moveCard", json!({"id": id, "column": COLUMNS[to].0}), After::Nothing);
                        p.column = to;
                        p.row = usize::MAX;
                    }
                }
            }
            KeyCode::Char('a') => {
                self.overlays.push(Overlay::Board(p));
                return Some(card_fields(name_fields(
                    "New idea",
                    String::new(),
                    "Title",
                    "Title",
                    None,
                    Submit::Card(None),
                )));
            }
            KeyCode::Char('c') if picked.is_some() => {
                let (id, card) = picked.expect("matched as some");
                let title = card["title"].as_str().unwrap_or_default();
                let fields =
                    name_fields(title, String::new(), "Comment", "Add a comment", None, Submit::Card(Some(id)));
                self.overlays.push(Overlay::Board(p));
                return Some(card_fields(fields));
            }
            KeyCode::Char('s') => {
                if let Some((id, _)) = picked {
                    self.call("startCard", json!({"id": id}), After::Nothing);
                }
            }
            KeyCode::Char('D') => {
                if let Some((id, _)) = picked {
                    self.call("deleteCard", json!({"id": id}), After::Nothing);
                }
            }
            _ => {}
        }
        // The row stays on a card that exists (a moved card goes to the bottom of its new column).
        p.row = p.row.min(column_cards(&self.cards, p.column).len().saturating_sub(1));
        Some(Overlay::Board(p))
    }

    /// The Fields of `a` (a new idea, `None`) or `c` (a comment on that card) submitted.
    pub(in crate::tui) fn submit_card(&mut self, card: Option<&String>, values: &serde_json::Map<String, Value>) {
        let text = values.get("name").cloned().unwrap_or_default();
        match card {
            None => self.sheet("addCard", json!({"title": text}), Reply::FieldsSaved),
            Some(id) => self.sheet("commentCard", json!({"id": id, "text": text}), Reply::FieldsSaved),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::app::{App, Msg, Overlay, next_request, recording_host};
    use super::*;
    use crate::tui::net::Client;
    use crossterm::event::KeyModifiers;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[tokio::test]
    async fn off_nothing_opens_and_on_the_cards_fill_their_columns_and_move() {
        let (base, mut requests) = recording_host().await;
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App::new(Client::new(&base, Some("token")), tx, String::new());
        app.toggle_board(false);
        app.open_board();
        assert!(app.overlays.is_empty(), "off: no page");

        app.on_msg(Msg::Event(json!({"type": "taskBoard", "enabled": true})));
        app.open_board();
        assert!(next_request(&mut requests).await.starts_with("POST /api/boardCards "));
        let card = |id: &str, column: &str, order: i64| json!({"type": "card", "card": {"id": id, "title": id, "column": column, "order": order}});
        app.on_msg(Msg::Event(card("b", "todo", 2)));
        app.on_msg(Msg::Event(card("a", "todo", 1)));
        let ids: Vec<_> = column_cards(&app.cards, 1).iter().map(|c| c["id"].clone()).collect();
        assert_eq!(ids, [json!("a"), json!("b")]);

        let page = |o: Option<Overlay>| match o {
            Some(Overlay::Board(p)) => p,
            _ => panic!("the board page"),
        };
        let p = page(app.overlays.pop());
        let p = page(app.board_key(p, key(KeyCode::Right)));
        let p = page(app.board_key(p, key(KeyCode::Char('>'))));
        let request = next_request(&mut requests).await;
        assert!(
            request.starts_with("POST /api/moveCard ")
                && request.contains(r#""column":"inProgress""#)
                && request.contains(r#""id":"a""#),
            "{request}"
        );
        assert_eq!(p.column, 2, "the cursor follows the card");

        app.on_msg(Msg::Event(
            json!({"type": "card", "card": {"id": "a", "title": "a", "column": "todo", "deleted": true}}),
        ));
        assert!(!app.cards.contains_key("a"));
        app.on_msg(Msg::Event(json!({"type": "taskBoard", "enabled": false})));
        assert!(app.cards.is_empty());
    }

    #[tokio::test]
    async fn a_board_read_keeps_the_cards_that_changed_while_it_was_on_its_way() {
        let (base, _requests) = recording_host().await;
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App::new(Client::new(&base, Some("token")), tx, String::new());
        let card =
            |id: &str, column: &str, rev: i64| json!({"id": id, "title": id, "column": column, "order": 1, "rev": rev});
        // Since the read was taken: a moved (rev 12) and c added (rev 13); d is a card deleted before it.
        for held in [card("a", "done", 12), card("c", "todo", 13), card("d", "todo", 2)] {
            app.card_changed(&held);
        }
        app.cards_loaded(&json!({"cards": [card("a", "todo", 9), card("b", "todo", 11)]}));
        assert_eq!(app.cards.keys().collect::<Vec<_>>(), ["a", "b", "c"]);
        assert_eq!(app.cards["a"]["column"], "done", "the newer move stays");
        app.card_changed(&card("a", "ideas", 10));
        assert_eq!(app.cards["a"]["column"], "done", "an older event changes nothing");
    }
}
