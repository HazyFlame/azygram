//! The "@" list above the composer: the members of the open group or channel
//! who have a public username. Picking one replaces the typed word with
//! "@username ", as in Telegram.
//!
//! Telegram is asked once per chat (the first "@"), and only for as many
//! people as the window can show; the answer stays in memory for the session,
//! so typing "@" again costs nothing.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use azygram_core::actions;
use slint::{ModelRc, VecModel};

use crate::{AppWindow, MentionItem, format, run, tg, ui, with_app};

/// Rows the window has room for (see the "@" list in app.slint).
const SHOWN: usize = 6;
/// Members asked of Telegram in one go.
const MEMBERS: usize = 200;
/// Longest "@word" still treated as a mention being typed.
const WORD: usize = 32;

#[derive(Clone)]
struct Person {
    id: i64,
    title: String,
    username: String,
}

#[derive(Default)]
struct State {
    /// Members by chat, so a second "@" does not ask Telegram again.
    people: HashMap<i64, Rc<Vec<Person>>>,
    /// Chats being asked about right now.
    asking: HashSet<i64>,
    /// Where the "@" of the word being typed starts, in bytes.
    start: Option<usize>,
    /// What the window last reported: the composer's text and cursor.
    text: String,
    cursor: usize,
    /// The people who fit the word right now, in the order shown.
    shown: Vec<Person>,
    index: usize,
    model: Option<Rc<VecModel<MentionItem>>>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

pub fn wire(window: &AppWindow) {
    // One model for the window's lifetime: later updates replace its rows.
    let model = Rc::new(VecModel::<MentionItem>::default());
    window.set_mention_items(ModelRc::from(model.clone()));
    STATE.with(|state| state.borrow_mut().model = Some(model));

    window.on_mention_update(|text, cursor| update(text.as_str(), cursor.max(0) as usize));
    window.on_mention_move(move_index);
    window.on_mention_pick(|index| pick(index.max(0) as usize));
    window.on_mention_close(|| {
        STATE.with(|state| state.borrow_mut().close());
    });
}

/// The byte offset of the "@" starting the word the cursor sits in, when that
/// word can still become a mention.
fn word_start(text: &str, cursor: usize) -> Option<usize> {
    let before = text.get(..cursor)?;
    let at = before.rfind('@')?;
    let word = &before[at + 1..];
    if word.chars().count() > WORD {
        return None;
    }
    // A username is letters, digits and underscores: a space or a comma means
    // the word is over and the list has no business being open.
    if !word.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return None;
    }
    // "a@b" is an address, not a mention.
    if let Some(prev) = before[..at].chars().next_back()
        && !prev.is_whitespace()
    {
        return None;
    }
    Some(at)
}

fn update(text: &str, cursor: usize) {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.text = text.to_owned();
        state.cursor = cursor.min(text.len());
        let Some(start) = word_start(text, state.cursor) else {
            state.close();
            return;
        };
        state.start = Some(start);
        state.refresh();
    });
}

impl State {
    /// Fills the list from what is known about this chat, asking Telegram
    /// once when nothing is.
    fn refresh(&mut self) {
        let Some(start) = self.start else { return };
        let query = self.text[start + 1..self.cursor].to_lowercase();
        let Some(peer) = with_app(|app| app.chat).flatten() else {
            self.close();
            return;
        };
        let Some(people) = self.people.get(&peer).cloned() else {
            // Nothing known yet: the list opens when the answer arrives.
            self.show(Vec::new());
            self.ask(peer);
            return;
        };
        let mut shown: Vec<Person> = people
            .iter()
            .filter(|person| {
                person.username.to_lowercase().starts_with(&query)
                    || person.title.to_lowercase().starts_with(&query)
            })
            .cloned()
            .collect();
        // Usernames that start with the word first, then by name.
        shown.sort_by(|a, b| {
            let key = |person: &Person| {
                (
                    !person.username.to_lowercase().starts_with(&query),
                    person.title.to_lowercase(),
                )
            };
            key(a).cmp(&key(b))
        });
        shown.truncate(SHOWN);
        self.show(shown);
    }

    /// Puts `people` on screen; an empty list closes the popup.
    fn show(&mut self, people: Vec<Person>) {
        let Some(model) = self.model.clone() else { return };
        let items: Vec<MentionItem> = people
            .iter()
            .map(|person| MentionItem {
                title: person.title.clone().into(),
                username: person.username.clone().into(),
                initial: format::initial(&person.title).into(),
                color: format::avatar_color(person.id),
            })
            .collect();
        let open = !items.is_empty();
        model.set_vec(items);
        self.shown = people;
        self.index = 0;
        if let Some(ui) = ui() {
            ui.set_mention_index(0);
            ui.set_mention_open(open);
        }
    }

    fn close(&mut self) {
        self.start = None;
        self.shown.clear();
        self.index = 0;
        if let Some(model) = self.model.clone() {
            model.set_vec(Vec::new());
        }
        if let Some(ui) = ui() {
            ui.set_mention_open(false);
        }
    }

    /// Asks Telegram for the members of `peer`, once.
    fn ask(&mut self, peer: i64) {
        if !self.asking.insert(peer) {
            return;
        }
        run(
            async move { actions::members(tg(), peer, MEMBERS).await },
            move |result| {
                let people: Vec<Person> = result
                    .unwrap_or_default()
                    .into_iter()
                    .map(|member| Person {
                        id: member.id,
                        title: member.title,
                        username: member.username,
                    })
                    .collect();
                STATE.with(|state| {
                    let mut state = state.borrow_mut();
                    state.asking.remove(&peer);
                    state.people.insert(peer, Rc::new(people));
                    // The word may still be on screen: show what arrived.
                    if state.start.is_some() {
                        state.refresh();
                    }
                });
            },
        );
    }
}

/// Up or down through the list, wrapping at both ends.
fn move_index(step: i32) {
    let Some(ui) = ui() else { return };
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        if state.shown.is_empty() {
            return;
        }
        let len = state.shown.len() as i32;
        let next = (state.index as i32 + step).rem_euclid(len);
        state.index = next as usize;
        ui.set_mention_index(next);
    });
}

/// Replaces the typed "@word" with the picked person's "@username " and says
/// where the caret goes (a byte offset into the new text).
fn insert(text: &str, cursor: usize, start: usize, username: &str) -> (String, usize) {
    // The word runs on to the first character a username cannot hold, so
    // picking in the middle of "@du|rov" replaces all of it.
    let mut end = cursor.min(text.len());
    while let Some(c) = text[end..].chars().next() {
        if !(c.is_alphanumeric() || c == '_') {
            break;
        }
        end += c.len_utf8();
    }
    // The word's own trailing space would double the one after the mention.
    let rest = text[end..].strip_prefix(' ').unwrap_or(&text[end..]);
    let mut out = String::with_capacity(text.len() + username.len() + 2);
    out.push_str(&text[..start]);
    out.push('@');
    out.push_str(username);
    out.push(' ');
    let at = out.len();
    out.push_str(rest);
    (out, at)
}

/// Replaces the typed "@word" with the picked person's "@username ".
fn pick(index: usize) {
    let Some(ui) = ui() else { return };
    let changed = STATE.with(|state| {
        let mut state = state.borrow_mut();
        let (Some(start), Some(person)) = (state.start, state.shown.get(index).cloned()) else {
            return None;
        };
        let picked = insert(&state.text, state.cursor, start, &person.username);
        state.close();
        Some(picked)
    });
    if let Some((text, at)) = changed {
        ui.invoke_set_composer_at(text.into(), at as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::{insert, word_start};

    #[test]
    fn finds_the_word_at_the_cursor() {
        assert_eq!(word_start("hi @du", 6), Some(3));
        assert_eq!(word_start("@du", 3), Some(0));
        assert_eq!(word_start("@", 1), Some(0));
        // Mid-word, with more text after the cursor.
        assert_eq!(word_start("@durov and more", 6), Some(0));
    }

    #[test]
    fn ignores_what_is_not_a_mention() {
        // An address, not a mention.
        assert_eq!(word_start("mail me@du", 10), None);
        // The word ended with a space.
        assert_eq!(word_start("@du hello", 9), None);
        // Too long to be a username.
        let long = format!("@{}", "a".repeat(40));
        assert_eq!(word_start(&long, long.len()), None);
        assert_eq!(word_start("no at here", 5), None);
    }

    #[test]
    fn survives_multibyte_text() {
        // "привет @du": the "@" is at byte 13.
        assert_eq!(word_start("привет @du", "привет @du".len()), Some(13));
        // A cursor inside a character is not a place to look from.
        assert_eq!(word_start("привет @du", 3), None);
    }

    #[test]
    fn picking_replaces_only_the_typed_word() {
        // Typed at the end.
        assert_eq!(insert("hi @du", 6, 3, "durov"), ("hi @durov ".to_owned(), 10));
        // In the middle: the rest of the draft stays after the mention, and
        // the word's own space is not doubled.
        assert_eq!(insert("@du hello", 3, 0, "durov"), ("@durov hello".to_owned(), 7));
        // The cursor inside the word still replaces the whole word.
        assert_eq!(insert("@durov!", 3, 0, "durov"), ("@durov !".to_owned(), 7));
        // After Cyrillic text, where byte offsets are not character counts.
        let text = "привет @du";
        let (out, at) = insert(text, text.len(), 13, "durov");
        assert_eq!(out, "привет @durov ");
        assert_eq!(at, out.len());
        assert!(out.is_char_boundary(at));
    }
}
