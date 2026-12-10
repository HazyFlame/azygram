//! Pinned messages: the bar under the chat header and the list its chevron
//! opens. Only the open chat's pins are kept, and only as light rows (see
//! `chats::PinnedMessage`), so switching chats gives the memory back.

use slint::{ModelRc, VecModel};

use azygram_core::actions;
use azygram_core::chats::{self, PinnedMessage};
use azygram_core::{tr, trn};

use crate::{App, AppWindow, PinnedItem, format, run, tg, ui, with_app};

/// The bar shows the newest pin and the count; the list asks for the rest.
pub const BAR_LIMIT: usize = 20;
/// Telegram caps pinned messages per chat at 100.
const ALL_LIMIT: usize = 100;

pub fn wire(window: &AppWindow) {
    // The chevron: show what we have at once, then ask for the rest.
    window.on_pinned_open(|| {
        let Some(ui) = ui() else { return };
        ui.set_pinned_list_open(true);
        let more = with_app(|app| app.pinned_more).unwrap_or(false);
        if more {
            if let Some((peer, generation)) = with_app(|app| app.chat.map(|p| (p, app.generation))).flatten() {
                load(peer, generation, ALL_LIMIT);
            }
        }
    });
    window.on_pinned_jump(jump);
    window.on_pinned_unpin(unpin);
}

/// Forgets the previous chat's pins (called when another chat opens).
pub fn clear(ui: &AppWindow) {
    ui.set_pinned_count(0);
    ui.set_pinned_top_id(0);
    ui.set_pinned_text("".into());
    ui.set_pinned_list_open(false);
    ui.set_pinned_items(ModelRc::default());
}

/// Fetches the open chat's pins; a chat without any leaves the bar hidden.
pub fn load(peer: i64, generation: u64, limit: usize) {
    run(
        async move { chats::pinned(tg(), peer, limit).await },
        move |found| {
            with_app(|app| {
                if app.generation != generation {
                    return;
                }
                // A chat that refuses (no rights, offline) just has no bar.
                let Ok(rows) = found else { return };
                app.pinned_more = rows.len() >= limit;
                app.pinned = rows;
                if let Some(ui) = app.ui.upgrade() {
                    fill(&ui, app);
                }
            });
        },
    );
}

/// Pushes the bar and the list from `app.pinned`.
fn fill(ui: &AppWindow, app: &App) {
    let count = app.pinned.len() as i32;
    ui.set_pinned_count(count);
    ui.set_pinned_label(label(app).into());
    ui.set_pinned_top_id(app.pinned.first().map(|p| p.id).unwrap_or(0));
    ui.set_pinned_text(app.pinned.first().map(line).unwrap_or_default().into());
    // Nothing left to list: the dropdown goes with the bar.
    if count == 0 {
        ui.set_pinned_list_open(false);
    }
    let items: Vec<PinnedItem> = app
        .pinned
        .iter()
        .map(|p| PinnedItem {
            id: p.id,
            sender: sender(p).into(),
            text: line(p).into(),
            date: format::list_date(p.date).into(),
        })
        .collect();
    ui.set_pinned_items(ModelRc::new(VecModel::from(items)));
}

/// "Pinned message", "3 pinned messages", or the generic label while more
/// than the fetched page exists.
fn label(app: &App) -> String {
    let n = app.pinned.len();
    if n == 1 {
        tr!("Pinned message")
    } else if app.pinned_more {
        tr!("Pinned messages")
    } else {
        trn!("{n} pinned message", "{n} pinned messages", n as i64)
    }
}

fn sender(p: &PinnedMessage) -> String {
    if p.outgoing {
        tr!("You")
    } else {
        p.sender.clone()
    }
}

/// What the row says: the text, or what stands in for it (a photo, a file).
fn line(p: &PinnedMessage) -> String {
    if p.text.is_empty() {
        format::kind_label(&p.kind).unwrap_or_else(|| tr!("Message"))
    } else {
        p.text.clone()
    }
}

fn jump(id: i32) {
    let Some((peer, generation)) = with_app(|app| app.chat.map(|p| (p, app.generation))).flatten() else {
        return;
    };
    if id != 0 {
        crate::search::load_window(peer, id, generation);
    }
}

fn unpin(id: i32) {
    let Some((peer, generation)) = with_app(|app| app.chat.map(|p| (p, app.generation))).flatten() else {
        return;
    };
    run(
        async move { actions::pin_message(tg(), peer, id, false).await },
        move |done| match done {
            Ok(()) => {
                with_app(|app| {
                    if app.generation == generation {
                        app.pinned.retain(|p| p.id != id);
                    }
                });
                if let Some(ui) = ui() {
                    with_app(|app| fill(&ui, app));
                }
            }
            Err(err) => crate::menus::toast(&format::error(&err)),
        },
    );
}

#[cfg(test)]
mod tests {
    use super::line;
    use azygram_core::chats::PinnedMessage;

    fn pinned(kind: &str, text: &str) -> PinnedMessage {
        PinnedMessage {
            id: 1,
            sender: "Иван".into(),
            text: text.into(),
            kind: kind.into(),
            date: 0,
            outgoing: false,
        }
    }

    #[test]
    fn a_photo_without_a_caption_is_named() {
        assert_eq!(line(&pinned("photo", "")), "Photo");
        assert_eq!(line(&pinned("document", "")), "File");
    }

    #[test]
    fn a_caption_is_shown_as_it_is() {
        assert_eq!(line(&pinned("photo", "Закат")), "Закат");
    }
}
