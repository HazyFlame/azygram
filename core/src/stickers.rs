//! The user's own sticker packs and sending a static sticker.
//!
//! Only stickers that are plain pictures (`image/webp`, no animation) are
//! listed: the picker decodes those at cell size and drops them again when
//! it closes, so a pack costs no memory while it is not on screen.

use grammers_client::message::InputMessage;
use grammers_client::tl;

use crate::chats::{self, resolve_peer, with_db};
use crate::error::UiError;
use crate::media;
use crate::store::chats::{self as cache, MessageRow};
use crate::tg::Telegram;

/// One installed sticker pack, as the picker tabs show it.
#[derive(Clone, Debug)]
pub struct Pack {
    pub id: i64,
    pub access_hash: i64,
    pub title: String,
    pub short_name: String,
    pub count: i32,
    pub hash: i32,
}

/// One static sticker of a pack: enough to draw it and to send it, without
/// holding the whole document.
#[derive(Clone, Debug)]
pub struct Sticker {
    pub id: i64,
    pub access_hash: i64,
    pub file_reference: Vec<u8>,
    pub dc_id: i32,
    pub width: i32,
    pub height: i32,
}

/// The installed packs, in the order Telegram has them (newest first).
/// Custom-emoji sets are separate (`getAllEmojiStickers`) and not listed.
pub async fn packs(tg: &Telegram) -> Result<Vec<Pack>, UiError> {
    let handles = tg.handles().await?;
    let result = handles
        .client
        .invoke(&tl::functions::messages::GetAllStickers { hash: 0 })
        .await?;
    let tl::enums::messages::AllStickers::Stickers(all) = result else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(all.sets.len());
    for set in all.sets {
        let tl::enums::StickerSet::Set(set) = set;
        if set.emojis {
            continue;
        }
        out.push(Pack {
            id: set.id,
            access_hash: set.access_hash,
            title: set.title,
            short_name: set.short_name,
            count: set.count,
            hash: set.hash,
        });
    }
    Ok(out)
}

/// The static stickers of one pack. Animated (Lottie), video and mask
/// documents are left out: the picker only draws pictures.
pub async fn pack_stickers(tg: &Telegram, pack: &Pack) -> Result<Vec<Sticker>, UiError> {
    let handles = tg.handles().await?;
    let input: tl::enums::InputStickerSet = tl::types::InputStickerSetId {
        id: pack.id,
        access_hash: pack.access_hash,
    }
    .into();
    let result = handles
        .client
        .invoke(&tl::functions::messages::GetStickerSet {
            stickerset: input,
            hash: 0,
        })
        .await?;
    let tl::enums::messages::StickerSet::Set(full) = result else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for document in full.documents {
        let tl::enums::Document::Document(document) = document else {
            continue;
        };
        if document.mime_type != "image/webp" || document.size > 4_000_000 {
            continue;
        }
        let mut sticker = false;
        let mut animated = false;
        let mut size = None;
        for attribute in &document.attributes {
            use tl::enums::DocumentAttribute as A;
            match attribute {
                A::Sticker(_) => sticker = true,
                A::Animated => animated = true,
                A::ImageSize(image) => size = Some((image.w, image.h)),
                _ => {}
            }
        }
        if !sticker || animated {
            continue;
        }
        let (width, height) = size.unwrap_or((512, 512));
        out.push(Sticker {
            id: document.id,
            access_hash: document.access_hash,
            file_reference: document.file_reference,
            dc_id: document.dc_id,
            width: width.max(1),
            height: height.max(1),
        });
    }
    Ok(out)
}

/// Path of a sticker's picture, downloading it on first use. The file is
/// the sticker itself (a small WebP), kept in the shared media cache.
pub async fn sticker_image(tg: &Telegram, sticker: &Sticker) -> Result<String, UiError> {
    let path = tg
        .cache_dir
        .join("stickers")
        .join(format!("{}.webp", sticker.id));
    if path.is_file() {
        return Ok(path.to_string_lossy().into_owned());
    }
    let handles = tg.handles().await?;
    let _permit = tg.downloads.acquire().await.map_err(UiError::internal)?;
    let source = media::sticker_source(
        sticker.id,
        sticker.access_hash,
        &sticker.file_reference,
        sticker.dc_id,
        sticker.width,
        sticker.height,
    );
    media::fetch(&handles.client, &source, &path).await?;
    Ok(path.to_string_lossy().into_owned())
}

/// Sends `sticker` to the peer, as a reply when `reply_to` is set.
pub async fn send_sticker(
    tg: &Telegram,
    peer_id: i64,
    sticker: &Sticker,
    reply_to: Option<i32>,
) -> Result<MessageRow, UiError> {
    let handles = tg.handles().await?;
    let peer = resolve_peer(&handles, peer_id).await?;
    let media: tl::enums::InputMedia = tl::types::InputMediaDocument {
        spoiler: false,
        id: tl::types::InputDocument {
            id: sticker.id,
            access_hash: sticker.access_hash,
            file_reference: sticker.file_reference.clone(),
        }
        .into(),
        video_cover: None,
        video_timestamp: None,
        ttl_seconds: None,
        query: None,
    }
    .into();
    let message = InputMessage::new()
        .text("")
        .media(media)
        .reply_to(reply_to);
    let sent = handles.client.send_message(peer, message).await?;
    let mut row = chats::message_row(&sent, peer_id);
    if row.reply_to_id.is_none() {
        row.reply_to_id = reply_to;
    }
    with_db(&handles.db, |conn| {
        cache::save_messages(conn, std::slice::from_ref(&row))
    })?;
    Ok(row)
}
