//! The members of the open group or channel: the row in the profile column,
//! the list it opens, and adding and removing people. Rows carry an initial
//! and a tint, never a picture: the list may hold hundreds of people, and a
//! decoded avatar each would undo the point of the native build. Clicking a
//! row opens the private chat.

use std::cell::RefCell;
use std::rc::Rc;

use azygram_core::actions;
use azygram_core::tr;
use slint::{ModelRc, VecModel};

use crate::{AppWindow, MemberItem, format, menus, run, tg, ui, with_app};

/// How many people the list asks for. Telegram sends them a page at a time,
/// and a group of a hundred thousand would otherwise keep asking forever.
pub const LIMIT: usize = 200;

struct Entry {
    id: i64,
    title: String,
    username: String,
    role: String,
}

#[derive(Default)]
struct State {
    all: Vec<Entry>,
    /// Indexes into `all` of the rows on screen (the search narrows them).
    shown: Vec<usize>,
    needle: String,
    model: Rc<VecModel<MemberItem>>,
    /// What the signed-in account is here: "owner", "admin" or empty.
    me: String,
    /// "group", "channel" or empty: a group lets anybody invite.
    kind: String,
    loaded: bool,
    error: String,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn item(entry: &Entry) -> MemberItem {
    let title = if entry.title.is_empty() { tr!("No name") } else { entry.title.clone() };
    MemberItem {
        id: entry.id as i32,
        initial: format::initial(&title).into(),
        title: title.into(),
        note: note(entry).into(),
        color: format::avatar_color(entry.id),
    }
}

/// What stands under the name: the username, or what the person is there.
fn note(entry: &Entry) -> String {
    if !entry.username.is_empty() {
        return format!("@{}", entry.username);
    }
    match entry.role.as_str() {
        "owner" => tr!("Owner"),
        "admin" => tr!("Admin"),
        _ => String::new(),
    }
}

/// May the window take somebody out of this chat?
fn may_remove(me: &str) -> bool {
    me == "owner" || me == "admin"
}

/// May it put somebody in? A plain group lets every member invite; a channel
/// and a supergroup only those who run it.
fn may_add(me: &str, kind: &str) -> bool {
    may_remove(me) || kind == "group"
}

/// Fills the list from what is loaded and what the search says.
fn refresh() {
    let Some(ui) = ui() else { return };
    let (model, items, note, can_add, can_remove) = STATE.with(|state| {
        let mut state = state.borrow_mut();
        let needle = state.needle.clone();
        let shown: Vec<usize> = state
            .all
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                needle.is_empty()
                    || e.title.to_lowercase().contains(&needle)
                    || e.username.to_lowercase().contains(&needle)
            })
            .map(|(index, _)| index)
            .collect();
        let items: Vec<MemberItem> = shown.iter().map(|&i| item(&state.all[i])).collect();
        state.shown = shown;
        let note = if !state.error.is_empty() {
            state.error.clone()
        } else if !state.loaded {
            tr!("Loading…")
        } else if !needle.is_empty() {
            tr!("Nothing found")
        } else {
            tr!("No members")
        };
        let can_add = may_add(&state.me, &state.kind);
        let can_remove = may_remove(&state.me);
        (state.model.clone(), items, note, can_add, can_remove)
    });
    ui.set_members_note(note.into());
    ui.set_members_can_add(can_add);
    ui.set_members_can_remove(can_remove);
    model.set_vec(items);
}

/// The row in the profile column: show what is loaded, then ask Telegram.
fn open() {
    let Some((peer, generation, kind)) = with_app(|app| {
        let peer = app.chat?;
        Some((peer, app.generation, app.dialog(peer).map(|d| d.kind.clone()).unwrap_or_default()))
    })
    .flatten() else {
        return;
    };
    let Some(ui) = ui() else { return };
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.all.clear();
        state.shown.clear();
        state.needle.clear();
        state.me.clear();
        state.kind = kind;
        state.loaded = false;
        state.error.clear();
    });
    ui.set_members_open(true);
    refresh();
    load(peer, generation);
}

/// Fetches the roster again, keeping the panel open (after an invite).
pub fn reload() {
    if ui().is_some_and(|ui| ui.get_members_open()) {
        open();
    }
}

fn load(peer: i64, generation: u64) {
    run(
        async move { actions::participants(tg(), peer, LIMIT).await },
        move |found| {
            // Another chat was opened meanwhile: these people are not its own.
            if with_app(|app| app.generation != generation).unwrap_or(true) {
                return;
            }
            STATE.with(|state| {
                let mut state = state.borrow_mut();
                state.loaded = true;
                match found {
                    Ok(roster) => {
                        state.me = roster.me;
                        state.all = roster
                            .members
                            .into_iter()
                            .map(|m| Entry { id: m.id, title: m.title, username: m.username, role: m.role })
                            .collect();
                    }
                    Err(err) => state.error = format::error(&err),
                }
            });
            refresh();
        },
    );
}

/// The person of the row at `index`, with their ID.
fn row(index: usize) -> Option<(i64, String)> {
    STATE.with(|state| {
        let state = state.borrow();
        let entry = state.all.get(*state.shown.get(index)?)?;
        Some((entry.id, entry.title.clone()))
    })
}

/// A click on a member: their private chat, as the contacts window does it.
fn pick(index: usize) {
    let Some((id, title)) = row(index) else { return };
    if let Some(ui) = ui() {
        ui.set_members_open(false);
    }
    crate::contacts::open_private(id, title, None, None);
}

/// The ✕ of a row: asks first, then takes the person out of the chat.
fn remove(index: usize) {
    let Some((id, title)) = row(index) else { return };
    let Some(peer) = with_app(|app| app.chat).flatten() else { return };
    let who = if title.is_empty() { tr!("No name") } else { title };
    menus::confirm(&tr!("Remove member"), &tr!("Remove {} from this chat?", who), &tr!("Remove"), "", move |accepted| {
        if !accepted {
            return;
        }
        run(
            async move { actions::remove_member(tg(), peer, id).await },
            move |done| match done {
                Ok(()) => {
                    STATE.with(|state| state.borrow_mut().all.retain(|e| e.id != id));
                    refresh();
                }
                Err(err) => menus::toast(&format::error(&err)),
            },
        );
    });
}

/// The "+" of the header: the contacts window, in its invite mode.
fn add() {
    crate::contacts::open_for_invite();
}

/// Forgets the previous chat's members (called when another chat opens).
pub fn clear(ui: &AppWindow) {
    ui.set_members_open(false);
    ui.set_members_note("".into());
    ui.set_members_can_add(false);
    ui.set_members_can_remove(false);
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.all.clear();
        state.shown.clear();
        state.needle.clear();
        state.me.clear();
        state.kind.clear();
        state.loaded = false;
        state.error.clear();
        // Empty the shared model; assigning a fresh one to the property would
        // unhook it from the list, which then never sees a later `set_vec`.
        state.model.set_vec(Vec::new());
    });
}

pub fn wire(window: &AppWindow) {
    STATE.with(|state| window.set_members_items(ModelRc::from(state.borrow().model.clone())));
    window.on_open_members(open);
    window.on_close_members(|| {
        if let Some(ui) = ui() {
            ui.set_members_open(false);
        }
    });
    window.on_filter_members(|text| {
        STATE.with(|state| state.borrow_mut().needle = text.trim().to_lowercase());
        refresh();
    });
    window.on_pick_member(|index| pick(index.max(0) as usize));
    window.on_remove_member(|index| remove(index.max(0) as usize));
    window.on_add_members(add);
}

#[cfg(test)]
mod tests {
    use super::{Entry, may_add, may_remove, note};

    fn entry(username: &str, role: &str) -> Entry {
        Entry { id: 1, title: "Иван".into(), username: username.into(), role: role.into() }
    }

    #[test]
    fn the_note_prefers_the_username() {
        assert_eq!(note(&entry("ivan", "admin")), "@ivan");
    }

    #[test]
    fn without_a_username_the_role_is_shown() {
        assert_eq!(note(&entry("", "owner")), "Owner");
        assert_eq!(note(&entry("", "admin")), "Admin");
        assert_eq!(note(&entry("", "")), "");
    }

    #[test]
    fn only_the_admins_may_remove() {
        assert!(may_remove("owner"));
        assert!(may_remove("admin"));
        assert!(!may_remove(""));
    }

    #[test]
    fn a_plain_group_lets_anybody_invite() {
        assert!(may_add("", "group"));
        assert!(!may_add("", "channel"));
        assert!(may_add("admin", "channel"));
    }
}
