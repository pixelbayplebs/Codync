//! The task board: its five columns side by side, each card a line (its title, then its bot), the picked one
//! highlighted, the keys at the bottom.

use super::{App, Buffer, Rect, centered, footer, frame_box, put, row, theme, u};
use crate::tui::l10n::tr;
use crate::tui::manage::{BOARD_COLUMNS, Board, column_cards};
use crate::tui::md::truncate;

const KEYS: [&str; 6] = ["a adds", "< > moves", "c comments", "s starts", "D deletes", "esc"];

pub fn draw(buf: &mut Buffer, area: Rect, app: &App, p: &Board) {
    let t = theme();
    let r = centered(area, 120, 34);
    let inner = frame_box(buf, r, t.text, t.panel, Some((tr("Board").as_ref(), t.text)));
    let width = inner.width / u(BOARD_COLUMNS.len());
    for (i, (_, title)) in BOARD_COLUMNS.iter().enumerate() {
        let x = inner.x + width * u(i);
        let cards = column_cards(&app.cards, i);
        let head = format!("{} {}", tr(title), cards.len());
        let style = if i == p.column { t.bold } else { t.dim };
        put(buf, x, inner.y, width.saturating_sub(1), &head, style);
        let room = usize::from(inner.height.saturating_sub(3));
        // The column scrolls to keep the picked card in sight.
        let top = if i == p.column { (p.row + 1).saturating_sub(room) } else { 0 };
        for (line, card) in cards.iter().enumerate().skip(top).take(room) {
            let y = inner.y + 1 + u(line - top);
            let cell = Rect::new(x, inner.y, width.saturating_sub(1), inner.height);
            let base = row(buf, cell, y, i == p.column && line == p.row);
            let bot = card["botId"].as_str().and_then(|id| app.bots.get(id)).map(|b| b.name.as_str());
            let text = match bot {
                Some(bot) => format!("{} · {bot}", card["title"].as_str().unwrap_or_default()),
                None => card["title"].as_str().unwrap_or_default().to_owned(),
            };
            put(buf, x, y, cell.width, &truncate(&text, usize::from(cell.width)), base);
        }
    }
    let keys: Vec<_> = KEYS.iter().map(|k| tr(k)).collect();
    footer(buf, inner, None, &keys.join(" · "));
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::tui::app::{Msg, screen, test_app};

    #[tokio::test]
    async fn the_columns_list_their_cards_with_their_bot() {
        let mut app = test_app();
        app.on_msg(Msg::Event(
            json!({"type": "bot", "bot": {"id": "mika", "name": "Mika", "position": 1, "work": []}}),
        ));
        let card = json!({"type": "card", "card": {"id": "c", "title": "Fix login", "column": "review", "order": 1, "botId": "mika"}});
        app.on_msg(Msg::Event(card));
        let area = Rect::new(0, 0, 124, 36);
        let page = screen(area, |buf| draw(buf, area, &app, &Board { column: 3, row: 0 })).join("\n");
        for text in ["Ideas 0", "To do 0", "In progress 0", "Review 1", "Done 0", "Fix login · Mika", "< > moves"] {
            assert!(page.contains(text), "{text} missing from\n{page}");
        }
    }
}
