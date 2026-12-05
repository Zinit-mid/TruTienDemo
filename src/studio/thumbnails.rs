use eframe::egui;
use game_asset_studio::{
    catalog::{Asset, Origin},
    media,
};
use std::{
    collections::{HashMap, HashSet},
    sync::mpsc,
};

const SIDE: u32 = 72;
const CACHE_CAPACITY: usize = 256;
const QUEUE_CAPACITY: usize = 16;

#[derive(Clone, Eq, Hash, PartialEq)]
struct Key {
    id: String,
    bytes: u64,
    modified_ns: Option<u64>,
    part_modified_ns: Option<u64>,
}

impl From<&Asset> for Key {
    fn from(asset: &Asset) -> Self {
        Self {
            id: asset.id.clone(),
            bytes: asset.size,
            modified_ns: asset.modified_ns,
            part_modified_ns: match &asset.origin {
                Origin::StoredArchive(entry) => {
                    entry.part.as_ref().and_then(|part| part.modified_ns)
                }
                _ => None,
            },
        }
    }
}

struct Cached {
    texture: Option<egui::TextureHandle>,
    last_used: u64,
}

pub(super) struct Thumbnails {
    requests: mpsc::SyncSender<(Key, Asset)>,
    results: mpsc::Receiver<(Key, Option<egui::ColorImage>)>,
    pending: HashSet<Key>,
    cache: HashMap<Key, Cached>,
    use_counter: u64,
}

impl Thumbnails {
    pub(super) fn new(ctx: &egui::Context) -> Self {
        let (requests, incoming) = mpsc::sync_channel::<(Key, Asset)>(QUEUE_CAPACITY);
        let (outgoing, results) = mpsc::sync_channel(QUEUE_CAPACITY);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            while let Ok((key, asset)) = incoming.recv() {
                let image = std::panic::catch_unwind(|| media::decode(&asset))
                    .ok()
                    .and_then(Result::ok)
                    .map(|image| {
                        let thumbnail = if image.width().max(image.height()) > SIDE {
                            image::DynamicImage::ImageRgba8(image)
                                .thumbnail(SIDE, SIDE)
                                .into_rgba8()
                        } else {
                            image
                        };
                        egui::ColorImage::from_rgba_unmultiplied(
                            [thumbnail.width() as usize, thumbnail.height() as usize],
                            thumbnail.as_raw(),
                        )
                    });
                if outgoing.send((key, image)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self {
            requests,
            results,
            pending: HashSet::new(),
            cache: HashMap::new(),
            use_counter: 0,
        }
    }

    pub(super) fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((key, image)) = self.results.try_recv() {
            self.pending.remove(&key);
            if self.cache.len() == CACHE_CAPACITY {
                if let Some(oldest) = self
                    .cache
                    .iter()
                    .min_by_key(|(_, cached)| cached.last_used)
                    .map(|(key, _)| key.clone())
                {
                    self.cache.remove(&oldest);
                }
            }
            let texture = image
                .map(|image| ctx.load_texture("Ảnh thu nhỏ", image, egui::TextureOptions::LINEAR));
            self.cache.insert(
                key,
                Cached {
                    texture,
                    last_used: self.use_counter,
                },
            );
        }
    }

    pub(super) fn get(&mut self, asset: &Asset) -> Option<&egui::TextureHandle> {
        if !media::is_previewable_image(asset) {
            return None;
        }
        let key = Key::from(asset);
        if let Some(cached) = self.cache.get_mut(&key) {
            self.use_counter += 1;
            cached.last_used = self.use_counter;
            return cached.texture.as_ref();
        }
        if !self.pending.contains(&key)
            && self.requests.try_send((key.clone(), asset.clone())).is_ok()
        {
            self.pending.insert(key);
        }
        None
    }
}
