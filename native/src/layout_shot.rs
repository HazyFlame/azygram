//! Renders the main window offscreen to PNG files, to check the layout at a
//! given window size without a screen. Run by hand:
//! `AZYGRAM_SHOT_DIR=some/folder cargo test -p azygram-native layout_shot -- --ignored`

use std::rc::Rc;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType, Rgb565Pixel};
use slint::platform::{Platform, PlatformError, WindowAdapter};
use slint::{ComponentHandle, Model as _, ModelRc, VecModel};

use crate::{AppWindow, DialogItem, ProfileLine};

struct Offscreen(Rc<MinimalSoftwareWindow>);

impl Platform for Offscreen {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
}

fn save(window: &MinimalSoftwareWindow, width: u32, height: u32, path: &std::path::Path) {
    let mut buffer = vec![Rgb565Pixel(0); (width * height) as usize];
    window.request_redraw();
    window.draw_if_needed(|renderer| {
        renderer.render(&mut buffer, width as usize);
    });
    let mut image = image::RgbImage::new(width, height);
    for (pixel, px) in image.pixels_mut().zip(&buffer) {
        let v = px.0;
        let r = ((v >> 11) & 0x1f) as u8;
        let g = ((v >> 5) & 0x3f) as u8;
        let b = (v & 0x1f) as u8;
        *pixel = image::Rgb([r << 3 | r >> 2, g << 2 | g >> 4, b << 3 | b >> 2]);
    }
    image.save(path).unwrap();
}

#[test]
#[ignore]
fn layout_shot() {
    let Ok(dir) = std::env::var("AZYGRAM_SHOT_DIR") else { return };
    let dir = std::path::PathBuf::from(dir);
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(window.clone()))).unwrap();
    let ui = AppWindow::new().unwrap();
    // `AZYGRAM_SHOT_LIGHT=1` renders the same shots in the light look.
    if std::env::var("AZYGRAM_SHOT_LIGHT").is_ok() {
        ui.global::<crate::Theme>().set_light(true);
    }
    ui.set_stage("ready".into());
    let dialogs: Vec<DialogItem> = (0..14)
        .map(|i| DialogItem {
            title: format!("Чат {i} 🇩🇪🇫🇷 с длинным названием").into(),
            initial: "Ч".into(),
            preview: "Последнее сообщение в этом чате, довольно длинное, чтобы обрезаться".into(),
            time: "12:34".into(),
            unread: if i % 3 == 0 { 5 } else { 0 },
            kind: "channel".into(),
            active: i == 2,
            ..Default::default()
        })
        .collect();
    ui.set_dialogs(ModelRc::new(VecModel::from(dialogs)));
    ui.set_chat_open(true);
    ui.set_chat_title("Канал 🇷🇺🇺🇦🇰🇿🏴󠁧󠁢󠁥󠁮󠁧󠁿 с длинным названием 😀".into());
    let lines = vec![
        ProfileLine {
            value: "Описание канала: https://example.com/a/very/long/link/without/any/spaces/that/goes/on/and/on/and/on/forever".into(),
            label: "Описание".into(),
        },
        ProfileLine { value: "@channel_name".into(), label: "Ссылка".into() },
    ];
    ui.set_info_lines(ModelRc::new(VecModel::from(lines)));
    let messages: Vec<crate::MessageItem> = (0..4)
        .map(|i| crate::MessageItem {
            id: i,
            text: "Пост канала с довольно длинным текстом, чтобы он переносился на несколько строк и занимал ширину колонки целиком. https://example.com/very/long/link/without/spaces/at/all/that/goes/on/and/on".into(),
            time: "12:00".into(),
            wide: i % 2 == 0,
            outgoing: i == 3,
            multiline: true,
            tail: true,
            media: if i == 5 { "Фото".into() } else { "".into() },
            linked: i == 1,
            has_code: i == 1,
            buttons: if i == 2 {
                let key = |text: &str, link: bool, row: i32, col: i32| crate::KeyButton { text: text.into(), link, row, col };
                ModelRc::new(VecModel::from(vec![
                    crate::ButtonRow { items: ModelRc::new(VecModel::from(vec![key("Купить", false, 0, 0), key("Сайт", true, 0, 1)])) },
                    crate::ButtonRow { items: ModelRc::new(VecModel::from(vec![key("Подробнее о магазине", false, 1, 0)])) },
                ]))
            } else {
                Default::default()
            },
            reply: i >= 2,
            reply_who: if i == 3 { "Вы".into() } else { "Иван Петров".into() },
            reply_text: "Текст сообщения, на которое ответили, длинный, чтобы обрезаться в одну строку".into(),
            rich: if i == 1 {
                let text = "Ссылки: example.com/page и скрытая ссылка, @durov, #новости 😀\n\n  Вторая строка (1. не список) *не жирный*";
                let entities = [
                    azygram_core::store::chats::Entity { kind: "url".into(), offset: 8, length: 16, target: None },
                    azygram_core::store::chats::Entity {
                        kind: "textUrl".into(),
                        offset: 27,
                        length: 14,
                        target: Some("https://x.org".into()),
                    },
                    azygram_core::store::chats::Entity { kind: "mention".into(), offset: 43, length: 6, target: None },
                    azygram_core::store::chats::Entity { kind: "hashtag".into(), offset: 51, length: 8, target: None },
                ];
                slint::StyledText::from_markdown(&crate::links::markdown(text, &entities).unwrap()).unwrap()
            } else {
                Default::default()
            },
            media_w: if i == 5 { 600.0 } else { 0.0 },
            media_h: if i == 5 { 400.0 } else { 0.0 },
            files: if i >= 2 {
                ModelRc::new(VecModel::from(
                    (0..3)
                        .map(|state| crate::FileItem {
                            id: i,
                            name: format!("Отчёт за квартал номер {state} с длинным именем.pdf").into(),
                            ext: "PDF".into(),
                            size: if state == 1 { "0,4 МБ из 1,2 МБ".into() } else { "1,2 МБ".into() },
                            state,
                            progress: 0.33,
                        })
                        .collect::<Vec<_>>(),
                ))
            } else {
                Default::default()
            },
            ..Default::default()
        })
        .collect();
    ui.set_messages(ModelRc::new(VecModel::from(messages)));
    ui.set_info_title("Канал".into());
    // The burger menu, at its default width and dragged wide.
    ui.set_me_name("Иван Петров".into());
    ui.set_me_phone("+7 900 123-45-67".into());
    ui.set_me_initial("И".into());
    ui.set_version("0.3.4".into());
    ui.set_drawer_open(true);
    window.set_size(slint::PhysicalSize::new(1100, 800));
    ui.show().unwrap();
    save(&window, 1100, 800, &dir.join("shot-drawer.png"));
    ui.set_drawer_width(460.0);
    ui.show().unwrap();
    save(&window, 1100, 800, &dir.join("shot-drawer-wide.png"));
    // A narrow window: the menu must leave room for the chat.
    window.set_size(slint::PhysicalSize::new(700, 700));
    ui.show().unwrap();
    save(&window, 700, 700, &dir.join("shot-drawer-narrow.png"));
    window.set_size(slint::PhysicalSize::new(1100, 800));
    ui.set_drawer_width(300.0);
    ui.set_drawer_open(false);
    // The chat list column, at its default width and dragged wide.
    ui.set_list_width(340.0);
    ui.show().unwrap();
    save(&window, 1100, 800, &dir.join("shot-list.png"));
    ui.set_list_width(500.0);
    ui.show().unwrap();
    save(&window, 1100, 800, &dir.join("shot-list-wide.png"));
    // A narrow window with the list at a width that still leaves room.
    ui.set_list_width(300.0);
    window.set_size(slint::PhysicalSize::new(700, 700));
    ui.show().unwrap();
    save(&window, 700, 700, &dir.join("shot-list-narrow.png"));
    window.set_size(slint::PhysicalSize::new(1100, 800));
    ui.set_list_width(340.0);
    ui.show().unwrap();
    // The pinned bar under the header, and the list its chevron opens.
    let pinned: Vec<crate::PinnedItem> = [
        ("Иван Петров", "Встречаемся в 18:00 у входа, не опаздывайте пожалуйста", "12:34"),
        ("Мария", "Спасибо! Я взяла билеты на поезд, скину позже PDF-файл", "11:02"),
        ("Alex", "Ссылка на документ: https://example.com/a/very/long/link/that/never/ends", "09:15"),
    ]
    .iter()
    .enumerate()
    .map(|(i, (sender, text, date))| crate::PinnedItem {
        id: 10 + i as i32,
        sender: (*sender).into(),
        text: (*text).into(),
        date: (*date).into(),
    })
    .collect();
    ui.set_pinned_count(3);
    ui.set_pinned_label("3 закреплённых сообщения".into());
    ui.set_pinned_text("Встречаемся в 18:00 у входа, не опаздывайте пожалуйста".into());
    ui.set_pinned_top_id(10);
    ui.set_pinned_items(ModelRc::new(VecModel::from(pinned)));
    save(&window, 1100, 800, &dir.join("shot-pinned-bar.png"));
    ui.set_pinned_list_open(true);
    save(&window, 1100, 800, &dir.join("shot-pinned-list.png"));
    ui.set_pinned_list_open(false);
    ui.set_pinned_count(0);
    // The "@" list over the composer (see mentions.rs).
    let people: Vec<crate::MentionItem> = ["Durov", "Иван Петров", "Мария", "Alex", "Олег", "Настя"]
        .iter()
        .enumerate()
        .map(|(i, name)| crate::MentionItem {
            title: (*name).into(),
            username: format!("user{i}").into(),
            initial: name.chars().next().unwrap_or('?').to_string().into(),
            color: crate::format::avatar_color(i as i64),
        })
        .collect();
    ui.set_mention_items(ModelRc::new(VecModel::from(people)));
    ui.set_mention_index(1);
    ui.set_mention_open(true);
    window.set_size(slint::PhysicalSize::new(1100, 800));
    ui.show().unwrap();
    save(&window, 1100, 800, &dir.join("shot-mention.png"));
    ui.set_mention_open(false);
    // The sticker picker over the composer (see stickers.rs): pack tabs,
    // and a grid with a ready, a loading, a waiting and a failed cell.
    let solid = |r: u8, g: u8, b: u8| {
        let px: Vec<u8> = (0..72 * 72).flat_map(|_| [r, g, b, 255]).collect();
        slint::Image::from_rgba8(slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&px, 72, 72))
    };
    let cell = |id: i64, image: slint::Image, state: i32| crate::StickerItem {
        id: id.to_string().into(),
        image,
        state,
    };
    ui.set_sticker_packs(ModelRc::new(VecModel::from(vec![
        crate::StickerPackItem { title: "Мои стикеры".into(), idx: 0, active: true },
        crate::StickerPackItem { title: "Второй длинный набор".into(), idx: 1, active: false },
        crate::StickerPackItem { title: "Третий".into(), idx: 2, active: false },
    ])));
    ui.set_sticker_rows(ModelRc::new(VecModel::from(vec![
        crate::StickerRow {
            items: ModelRc::new(VecModel::from(vec![
                cell(1, solid(230, 120, 80), 2),
                cell(2, solid(80, 160, 230), 2),
                cell(3, slint::Image::default(), 1),
                cell(4, slint::Image::default(), 0),
            ])),
        },
        crate::StickerRow {
            items: ModelRc::new(VecModel::from(vec![
                cell(5, solid(120, 200, 110), 2),
                cell(6, slint::Image::default(), 3),
                cell(7, slint::Image::default(), 0),
                cell(8, solid(240, 200, 90), 2),
            ])),
        },
    ])));
    ui.set_sticker_open(true);
    window.set_size(slint::PhysicalSize::new(1100, 800));
    ui.show().unwrap();
    save(&window, 1100, 800, &dir.join("shot-stickers.png"));
    ui.set_sticker_open(false);
    // One bubble turned into selectable text ("Select Text" in its menu).
    ui.set_selecting_id(3);
    ui.show().unwrap();
    save(&window, 1100, 800, &dir.join("shot-select.png"));
    ui.set_selecting_id(-1);
    // A pointer that rests on a bubble arms its text, so a drag selects it
    // without going through "Select Text" (see MessageView.armed). The wait
    // runs on the window clock, so the timers need pumping before the check.
    let at = slint::LogicalPosition::new(700.0, 660.0);
    ui.window().dispatch_event(slint::platform::WindowEvent::PointerMoved { position: at });
    std::thread::sleep(std::time::Duration::from_millis(200));
    slint::platform::update_timers_and_animations();
    assert_eq!(ui.get_armed_id(), 3, "resting on a bubble readies its text");
    assert_eq!(ui.get_selecting_id(), -1, "resting alone selects nothing");
    save(&window, 1100, 800, &dir.join("shot-armed.png"));
    // A drag inside the armed text keeps that row a field with a picked range,
    // so the message menu copies just it.
    ui.window().dispatch_event(slint::platform::WindowEvent::PointerPressed {
        position: at,
        button: slint::platform::PointerEventButton::Left,
    });
    let end = slint::LogicalPosition::new(790.0, 660.0);
    ui.window().dispatch_event(slint::platform::WindowEvent::PointerMoved { position: end });
    ui.window().dispatch_event(slint::platform::WindowEvent::PointerReleased {
        position: end,
        button: slint::platform::PointerEventButton::Left,
    });
    assert_eq!(ui.get_selecting_id(), 3, "a drag keeps that row selectable");
    assert_ne!(ui.get_sel_anchor(), ui.get_sel_cursor(), "the drag picks a range");
    // Moving away keeps the row and its range, for the menu.
    ui.window().dispatch_event(slint::platform::WindowEvent::PointerMoved {
        position: slint::LogicalPosition::new(700.0, 10.0),
    });
    assert_eq!(ui.get_selecting_id(), 3, "moving away keeps the selected row");
    assert_ne!(ui.get_sel_anchor(), ui.get_sel_cursor(), "moving away keeps the range");
    // Leave the window as it was for the shots that follow.
    ui.window().dispatch_event(slint::platform::WindowEvent::PointerExited);
    ui.set_selecting_id(-1);
    ui.set_armed_id(-1);
    ui.set_sel_anchor(0);
    ui.set_sel_cursor(0);
    // Dragging in rich text (the bubble with links, id 1) selects just the
    // same: resting does not arm it (links stay clickable), a real drag
    // does, and Rust replays the press inside the armed field.
    crate::messages::wire(&ui);
    let opened: Rc<std::cell::RefCell<Vec<String>>> = Rc::new(std::cell::RefCell::new(Vec::new()));
    let opened_into = opened.clone();
    ui.on_open_link(move |link| opened_into.borrow_mut().push(link.to_string()));
    let copied: Rc<std::cell::RefCell<Vec<i32>>> = Rc::new(std::cell::RefCell::new(Vec::new()));
    let copied_into = copied.clone();
    ui.on_copy_code(move |id| copied_into.borrow_mut().push(id));
    let pressed = |x: f32, y: f32| slint::platform::WindowEvent::PointerPressed {
        position: slint::LogicalPosition::new(x, y),
        button: slint::platform::PointerEventButton::Left,
    };
    let moved = |x: f32, y: f32| slint::platform::WindowEvent::PointerMoved {
        position: slint::LogicalPosition::new(x, y),
    };
    let released = |x: f32, y: f32| slint::platform::WindowEvent::PointerReleased {
        position: slint::LogicalPosition::new(x, y),
        button: slint::platform::PointerEventButton::Left,
    };
    // The chat is scrolled to the bottom, so the linked bubble may sit
    // above the viewport: show it alone for this check, then put the
    // messages back.
    let saved_messages = ui.get_messages();
    let linked_row = saved_messages.row_data(1).expect("the linked fake message");
    ui.set_messages(ModelRc::new(VecModel::from(vec![linked_row])));
    let mut linked_y = None;
    let mut hits = (0, 0);
    for y in (24..760).step_by(6) {
        let y = y as f32;
        ui.window().dispatch_event(pressed(700.0, y));
        ui.window().dispatch_event(moved(790.0, y));
        slint::platform::update_timers_and_animations();
        if ui.get_armed_id() == 1 {
            hits.0 += 1;
        }
        if ui.get_selecting_id() == 1 {
            hits.1 += 1;
            // The replay waits a frame or two for the field to exist: give
            // it real time, draw one frame so the field gets its layout,
            // then move on as a dragging user would.
            std::thread::sleep(std::time::Duration::from_millis(48));
            save(&window, 1100, 800, &dir.join("shot-linked-tmp.png"));
            slint::platform::update_timers_and_animations();
            ui.window().dispatch_event(moved(820.0, y));
            slint::platform::update_timers_and_animations();
        }
        let found = ui.get_selecting_id() == 1 && ui.get_sel_anchor() != ui.get_sel_cursor();
        ui.window().dispatch_event(released(790.0, y));
        if found {
            linked_y = Some(y);
            break;
        }
        ui.set_selecting_id(-1);
        ui.set_armed_id(-1);
        ui.set_sel_anchor(0);
        ui.set_sel_cursor(0);
    }
    assert!(
        linked_y.is_some(),
        "dragging in a linked bubble selects its text (armed hits {}, selecting hits {})",
        hits.0,
        hits.1
    );
    let y = linked_y.unwrap();
    save(&window, 1100, 800, &dir.join("shot-linked-drag.png"));
    ui.set_selecting_id(-1);
    ui.set_armed_id(-1);
    ui.set_sel_anchor(0);
    ui.set_sel_cursor(0);
    ui.window().dispatch_event(slint::platform::WindowEvent::PointerExited);
    // A plain click on a link still opens it, and a click on the same
    // bubble elsewhere copies its monospace span in one click. The drag
    // row need not hold a link, so scan the whole bubble area.
    let links_before = opened.borrow().len();
    'clicks: for yy in ((y as i32 - 140).max(0)..(y as i32 + 140)).step_by(4) {
        for x in (380..980).step_by(4) {
            let x = x as f32;
            let yy = yy as f32;
            ui.window().dispatch_event(pressed(x, yy));
            ui.window().dispatch_event(released(x, yy));
            if opened.borrow().len() > links_before {
                break 'clicks;
            }
        }
    }
    assert!(
        opened.borrow().len() > links_before,
        "a click on a link still opens it ({} opens, {} code copies)",
        opened.borrow().len(),
        copied.borrow().len()
    );
    assert!(
        copied.borrow().iter().any(|&id| id == 1),
        "a click on the bubble copies its monospace span"
    );
    ui.window().dispatch_event(slint::platform::WindowEvent::PointerExited);
    ui.set_messages(saved_messages);
    // The member list the profile column's row opens.
    let members: Vec<crate::MemberItem> = [
        ("Иван Петров", "@ivan", "И"),
        ("Мария Соколова", "@maria", "М"),
        ("Alex", "@alex", "A"),
        ("Олег", "", "О"),
        ("Настя Ким", "@nastya", "Н"),
    ]
    .iter()
    .enumerate()
    .map(|(i, (title, note, initial))| crate::MemberItem {
        id: i as i32,
        title: (*title).into(),
        note: (*note).into(),
        initial: (*initial).into(),
        color: crate::format::avatar_color(i as i64),
    })
    .collect();
    // The window's own path: the model is set once and then mutated in place.
    let live: std::rc::Rc<VecModel<crate::MemberItem>> = std::rc::Rc::new(VecModel::from(Vec::new()));
    ui.set_members_items(ModelRc::from(live.clone()));
    ui.set_members_title("Участники".into());
    ui.set_info_members(1077);
    ui.set_members_can_add(true);
    ui.set_members_can_remove(true);
    ui.set_info_open(true);
    ui.set_members_open(true);
    save(&window, 1100, 800, &dir.join("shot-members-empty.png"));
    live.set_vec(members);
    save(&window, 1100, 800, &dir.join("shot-members.png"));
    ui.set_members_open(false);
    // The row in the profile column must really open the list on a click.
    ui.set_members_items(ModelRc::default());
    save(&window, 1100, 800, &dir.join("shot-members-row.png"));
    let at = slint::LogicalPosition::new(900.0, 288.0);
    ui.window().dispatch_event(slint::platform::WindowEvent::PointerMoved { position: at });
    ui.window().dispatch_event(slint::platform::WindowEvent::PointerPressed {
        position: at,
        button: slint::platform::PointerEventButton::Left,
    });
    ui.window().dispatch_event(slint::platform::WindowEvent::PointerReleased {
        position: at,
        button: slint::platform::PointerEventButton::Left,
    });
    assert!(ui.get_members_open(), "a click on the Members row opens the list");
    ui.set_members_open(false);
    // A chat switch forgets the roster; the list must stay on the window's own
    // model, or the next load writes into a model nobody shows ("No members").
    ui.set_members_items(ModelRc::from(live.clone()));
    let before = ui.get_members_items().row_count();
    crate::members::clear(&ui);
    live.push(crate::MemberItem {
        id: 99,
        title: "Новый".into(),
        note: "@new".into(),
        initial: "Н".into(),
        color: crate::format::avatar_color(99),
    });
    assert_eq!(
        ui.get_members_items().row_count(),
        before + 1,
        "clearing the roster must keep the list on the shared model",
    );
    ui.set_info_open(false);
    for (width, height) in [(1690u32, 900u32), (1352, 800), (1170, 800), (1100, 800), (900, 700)] {
        window.set_size(slint::PhysicalSize::new(width, height));
        ui.show().unwrap();
        for open in [false, true] {
            ui.set_info_open(open);
            save(&window, width, height, &dir.join(format!("shot-{width}-{}.png", if open { "info" } else { "plain" })));
        }
    }
    // The proxy window, with a server and with the WebSocket bypass.
    window.set_size(slint::PhysicalSize::new(1100, 800));
    ui.set_info_open(false);
    ui.set_proxy_open(true);
    ui.set_proxy_enabled(true);
    for kind in ["socks5", "websocket"] {
        ui.set_proxy_kind(kind.into());
        save(&window, 1100, 800, &dir.join(format!("shot-proxy-{kind}.png")));
    }
    // "Код-пароль", off and on.
    ui.set_proxy_open(false);
    ui.set_settings_open(true);
    ui.set_settings_page("passcode".into());
    ui.set_auto_lock_text("через 1 ч".into());
    for on in [false, true] {
        ui.set_passcode_on(on);
        save(&window, 1100, 800, &dir.join(format!("shot-passcode-{on}.png")));
    }
    // The lock screen.
    ui.set_settings_open(false);
    ui.set_stage("locked".into());
    ui.set_error("Неверный код-пароль".into());
    save(&window, 1100, 800, &dir.join("shot-locked.png"));

    // Sign-in: the code step, the QR step.
    ui.set_stage("code".into());
    ui.set_code_hint("The code was sent to the Telegram app on your other device (+380 67 123 45 67): look in the chat with Telegram.".into());
    ui.set_resend_text("Send the code by SMS (0:42)".into());
    save(&window, 1100, 800, &dir.join("shot-code.png"));
    let (path, size) = azygram_core::login::qr_path("tg://login?token=AQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyA").unwrap();
    ui.set_qr_path(path.into());
    ui.set_qr_size(size);
    ui.set_stage("qr".into());
    save(&window, 1100, 800, &dir.join("shot-qr.png"));

    // Each language: the chat with the profile, the general settings, the
    // phone step with the country list.
    ui.set_error("".into());
    for code in ["en", "ru", "uk"] {
        crate::i18n::set_language(code);
        ui.set_stage("ready".into());
        ui.set_info_open(true);
        save(&window, 1100, 800, &dir.join(format!("shot-lang-{code}-chat.png")));
        ui.set_info_open(false);
        ui.set_settings_page("general".into());
        ui.set_settings_open(true);
        save(&window, 1100, 800, &dir.join(format!("shot-lang-{code}-settings.png")));
        ui.set_settings_page("main".into());
        save(&window, 1100, 800, &dir.join(format!("shot-lang-{code}-settings-main.png")));
        ui.set_settings_open(false);
        ui.set_stage("phone".into());
        crate::phone::set_country(&ui, crate::countries::by_iso("UA"));
        save(&window, 1100, 800, &dir.join(format!("shot-lang-{code}-phone.png")));
        let items: Vec<crate::CountryItem> = crate::countries::all()
            .iter()
            .take(12)
            .map(|c| crate::CountryItem {
                flag: crate::countries::flag(c.iso).into(),
                name: azygram_core::i18n::tr(c.name).into(),
                dial: format!("+{}", c.dial).into(),
            })
            .collect();
        ui.set_country_items(ModelRc::new(VecModel::from(items)));
        ui.set_country_open(true);
        save(&window, 1100, 800, &dir.join(format!("shot-lang-{code}-countries.png")));
        ui.set_country_open(false);
    }
}
