//! The sticker picker above the composer: the user's installed packs as
//! tabs, and the open pack as a lazy grid.
//!
//! Memory: a preview is decoded only when its cell is created on screen,
//! straight to cell size, and kept in a small cache with a byte budget.
//! Closing the picker (or switching pack or chat) drops every preview and
//! invalidates downloads still in flight, so an unused picker costs only
//! the pack titles.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use azygram_core::stickers as core_stickers;
use azygram_core::tr;
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};

use crate::{AppWindow, StickerItem, StickerPackItem, StickerRow, format, run, tg, with_app};

/// Decoded previews kept at once (a cell is 72 px, so this is hundreds).
const PREVIEW_BUDGET: usize = 8 * 1024 * 1024;
/// Cells per grid row; panel rows are centred, so a narrow window clips
/// whole cells instead of squeezing them.
const COLS: usize = 4;
/// Drawn size of a preview, logical pixels.
const CELL_PX: f32 = 72.0;

// Cell states, mirrored in app.slint.
const WAITING: i32 = 0;
const LOADING: i32 = 1;
const READY: i32 = 2;
const FAILED: i32 = 3;

/// The picker's state. One pack's documents at a time; previews follow the
/// same byte budget as message thumbnails, only smaller.
pub struct Picker {
    /// Bumped on every open, close and pack switch, so late results for
    /// whatever was on screen before are dropped.
    token: u64,
    open: bool,
    packs: Vec<core_stickers::Pack>,
    packs_loading: bool,
    active: usize,
    docs: Vec<core_stickers::Sticker>,
    /// Pack the documents belong to; `None` while none are loaded.
    docs_for: Option<i64>,
    /// Grid rows as the panel shows them; kept so one cell can be redrawn
    /// without replacing the whole model (which would reset scrolling).
    rows: Rc<VecModel<StickerRow>>,
    images: HashMap<i64, (Image, usize)>,
    order: VecDeque<i64>,
    bytes: usize,
    loading: HashSet<i64>,
    failed: HashSet<i64>,
}

impl Default for Picker {
    fn default() -> Self {
        Self {
            token: 0,
            open: false,
            packs: Vec::new(),
            packs_loading: false,
            active: 0,
            docs: Vec::new(),
            docs_for: None,
            rows: Rc::new(VecModel::default()),
            images: HashMap::new(),
            order: VecDeque::new(),
            bytes: 0,
            loading: HashSet::new(),
            failed: HashSet::new(),
        }
    }
}

impl Picker {
    fn clear_pack(&mut self) {
        self.docs.clear();
        self.docs_for = None;
        self.images.clear();
        self.order.clear();
        self.bytes = 0;
        self.loading.clear();
        self.failed.clear();
        self.rows.clear();
    }

    /// Closes the picker and frees its previews. `focus` puts the caret
    /// back in the composer (not when a chat change is doing that itself).
    pub fn close(&mut self, ui: &AppWindow, focus: bool) {
        self.token += 1;
        self.open = false;
        self.clear_pack();
        ui.set_sticker_open(false);
        ui.set_sticker_note(SharedString::new());
        if focus {
            ui.invoke_focus_composer();
        }
    }

    /// Closes without focusing: the chat is changing underneath.
    pub fn close_chat(&mut self, ui: &AppWindow) {
        self.close(ui, false);
    }

    fn toggle(&mut self, ui: &AppWindow) {
        if self.open {
            self.close(ui, true);
        } else {
            self.open_picker(ui);
        }
    }

    fn open_picker(&mut self, ui: &AppWindow) {
        self.token += 1;
        self.open = true;
        ui.set_sticker_open(true);
        self.show_packs(ui);
        if self.packs.is_empty() {
            if self.packs_loading {
                ui.set_sticker_note(tr!("Loading stickers…").into());
            } else {
                self.load_packs(ui);
            }
        } else if self.docs_for == Some(self.packs[self.active].id) {
            self.rebuild(ui);
        } else {
            let active = self.active;
            self.load_pack(ui, active);
        }
    }

    fn load_packs(&mut self, ui: &AppWindow) {
        self.packs_loading = true;
        ui.set_sticker_note(tr!("Loading stickers…").into());
        run(
            async move { core_stickers::packs(tg()).await },
            |result| {
                with_app(|app| {
                    let picker = &mut app.stickers;
                    picker.packs_loading = false;
                    if !picker.open {
                        return;
                    }
                    let Some(ui) = app.ui.upgrade() else { return };
                    match result {
                        Ok(packs) => {
                            picker.packs = packs;
                            picker.active = 0;
                            picker.show_packs(&ui);
                            if picker.packs.is_empty() {
                                ui.set_sticker_note(tr!("No sticker packs yet").into());
                            } else {
                                picker.load_pack(&ui, 0);
                            }
                        }
                        Err(err) => {
                            ui.set_sticker_note(format::error(&err).into());
                        }
                    }
                });
            },
        );
    }

    fn select_pack(&mut self, ui: &AppWindow, index: i32) {
        let Ok(index) = usize::try_from(index) else { return };
        let Some(pack) = self.packs.get(index) else { return };
        self.active = index;
        self.show_packs(ui);
        if self.docs_for == Some(pack.id) {
            self.rebuild(ui);
        } else {
            self.load_pack(ui, index);
        }
    }

    fn load_pack(&mut self, ui: &AppWindow, index: usize) {
        self.token += 1;
        self.clear_pack();
        let token = self.token;
        let Some(pack) = self.packs.get(index).cloned() else {
            return;
        };
        let pack_id = pack.id;
        ui.set_sticker_note(tr!("Loading stickers…").into());
        run(
            async move { core_stickers::pack_stickers(tg(), &pack).await },
            move |result| {
                with_app(|app| {
                    let picker = &mut app.stickers;
                    if !picker.open || picker.token != token {
                        return;
                    }
                    let Some(ui) = app.ui.upgrade() else { return };
                    match result {
                        Ok(docs) => {
                            picker.docs_for = Some(pack_id);
                            picker.docs = docs;
                            picker.rebuild(&ui);
                        }
                        Err(err) => {
                            ui.set_sticker_note(format::error(&err).into());
                        }
                    }
                });
            },
        );
    }

    fn show_packs(&self, ui: &AppWindow) {
        let items: Vec<StickerPackItem> = self
            .packs
            .iter()
            .enumerate()
            .map(|(idx, pack)| StickerPackItem {
                title: pack.title.clone().into(),
                idx: idx as i32,
                active: idx == self.active,
            })
            .collect();
        ui.set_sticker_packs(ModelRc::new(VecModel::from(items)));
    }

    /// Rebuilds the whole grid model (pack switch, pack loaded).
    fn rebuild(&self, ui: &AppWindow) {
        self.rows.clear();
        for row in 0..self.docs.len().div_ceil(COLS) {
            self.rows.push(self.make_row(row));
        }
        if self.docs.is_empty() {
            ui.set_sticker_note(tr!("No static stickers in this pack").into());
        } else {
            ui.set_sticker_note(SharedString::new());
        }
    }

    fn make_row(&self, row: usize) -> StickerRow {
        let items: Vec<StickerItem> = self.docs[row * COLS..((row + 1) * COLS).min(self.docs.len())]
            .iter()
            .map(|doc| {
                let (image, state) = match self.images.get(&doc.id) {
                    Some((image, _)) => (image.clone(), READY),
                    None if self.failed.contains(&doc.id) => (Image::default(), FAILED),
                    None if self.loading.contains(&doc.id) => (Image::default(), LOADING),
                    None => (Image::default(), WAITING),
                };
                StickerItem {
                    id: doc.id.to_string().into(),
                    image,
                    state,
                }
            })
            .collect();
        StickerRow {
            items: ModelRc::new(VecModel::from(items)),
        }
    }

    /// Redraws the one grid row holding `id` (a preview arrived or was
    /// evicted); other rows and the scroll position stay put.
    fn refresh_row(&self, id: i64) {
        let Some(pos) = self.docs.iter().position(|doc| doc.id == id) else {
            return;
        };
        let row = pos / COLS;
        if row < self.rows.row_count() {
            self.rows.set_row_data(row, self.make_row(row));
        }
    }

    /// A cell became visible and wants its picture.
    fn want(&mut self, ui: &AppWindow, id: i64) {
        if self.images.contains_key(&id) || self.loading.contains(&id) || self.failed.contains(&id) {
            return;
        }
        let Some(doc) = self.docs.iter().find(|doc| doc.id == id).cloned() else {
            return;
        };
        self.loading.insert(id);
        self.refresh_row(id);
        let token = self.token;
        let scale = ui.window().scale_factor() as f32;
        let px = (CELL_PX * scale).ceil().clamp(1.0, 256.0) as u32;
        run(
            async move {
                let path = core_stickers::sticker_image(tg(), &doc).await.ok()?;
                tokio::task::spawn_blocking(move || decode(Path::new(&path), px))
                    .await
                    .ok()
                    .flatten()
            },
            move |pixels| {
                with_app(|app| {
                    let picker = &mut app.stickers;
                    if picker.token != token {
                        return;
                    }
                    picker.loading.remove(&id);
                    match pixels {
                        Some(pixels) => {
                            let bytes = pixels.as_raw().len();
                            let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                                pixels.as_raw(),
                                pixels.width(),
                                pixels.height(),
                            );
                            let evicted = picker.insert(id, Image::from_rgba8(buffer), bytes);
                            for old in evicted {
                                picker.refresh_row(old);
                            }
                        }
                        None => {
                            picker.failed.insert(id);
                        }
                    }
                    picker.refresh_row(id);
                });
            },
        );
    }

    /// Stores a preview and returns the IDs pushed out of the budget.
    fn insert(&mut self, id: i64, image: Image, bytes: usize) -> Vec<i64> {
        if let Some((_, old)) = self.images.insert(id, (image, bytes)) {
            self.bytes -= old;
        }
        self.order.retain(|&known| known != id);
        self.order.push_back(id);
        self.bytes += bytes;
        let mut evicted = Vec::new();
        while self.bytes > PREVIEW_BUDGET && self.order.len() > 1 {
            let Some(old) = self.order.pop_front() else { break };
            if let Some((_, size)) = self.images.remove(&old) {
                self.bytes -= size;
            }
            evicted.push(old);
        }
        evicted
    }
}

/// Decodes a sticker straight to its cell size, centred on a transparent
/// square (the file itself may be portrait or landscape).
fn decode(path: &Path, px: u32) -> Option<image::RgbaImage> {
    let picture = crate::pictures::open_image(path).ok()?;
    let small = picture
        .resize(px, px, image::imageops::FilterType::Triangle)
        .to_rgba8();
    let mut canvas = image::RgbaImage::new(px, px);
    let x = (px.saturating_sub(small.width())) / 2;
    let y = (px.saturating_sub(small.height())) / 2;
    image::imageops::overlay(&mut canvas, &small, x.into(), y.into());
    Some(canvas)
}

/// Sends the picked sticker to the open chat, as a reply when one is set
/// up. The picker closes at once, as in Telegram; an edit in progress
/// keeps the picker shut (a sticker cannot replace a text).
fn pick(id: &str) {
    let Ok(id) = id.parse::<i64>() else { return };
    let Some(Some((peer, reply_to, doc))) = with_app(|app| {
        if matches!(app.compose, crate::messages::Compose::Edit(_)) {
            return None;
        }
        let peer = app.chat?;
        let doc = app.stickers.docs.iter().find(|doc| doc.id == id)?.clone();
        let reply_to = match app.compose {
            crate::messages::Compose::Reply(msg) => Some(msg),
            _ => None,
        };
        Some((peer, reply_to, doc))
    }) else {
        return;
    };
    with_app(|app| {
        app.compose = crate::messages::Compose::None;
        if let Some(ui) = app.ui.upgrade() {
            app.stickers.close(&ui, true);
            ui.set_bar_mode(SharedString::new());
        }
    });
    run(
        async move { core_stickers::send_sticker(tg(), peer, &doc, reply_to).await },
        move |done| {
            with_app(|app| match done {
                Ok(row) => app.add_message(row),
                Err(err) => crate::menus::toast(&format::error(&err)),
            });
        },
    );
}

pub fn wire(window: &AppWindow) {
    with_app(|app| {
        window.set_sticker_rows(ModelRc::from(app.stickers.rows.clone()));
    });
    window.on_sticker_toggle(|| {
        with_app(|app| {
            let Some(ui) = app.ui.upgrade() else { return };
            if app.chat.is_none()
                || !ui.get_chat_can_post()
                || matches!(app.compose, crate::messages::Compose::Edit(_))
            {
                return;
            }
            app.stickers.toggle(&ui);
        });
    });
    window.on_sticker_close(|| {
        with_app(|app| {
            let Some(ui) = app.ui.upgrade() else { return };
            app.stickers.close(&ui, true);
        });
    });
    window.on_sticker_pack(|index| {
        with_app(|app| {
            let Some(ui) = app.ui.upgrade() else { return };
            app.stickers.select_pack(&ui, index);
        });
    });
    // Cells ask from their `init`, which may run while a model is being
    // changed: the request waits for the next turn of the event loop.
    window.on_sticker_want(move |id| {
        let id = id.to_string();
        slint::Timer::single_shot(Duration::ZERO, move || {
            let Ok(id) = id.parse::<i64>() else { return };
            with_app(|app| {
                let Some(ui) = app.ui.upgrade() else { return };
                app.stickers.want(&ui, id);
            });
        });
    });
    window.on_sticker_pick(|id| pick(&id));
}
