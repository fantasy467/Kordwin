//! Bounded LRU texture cache for page cover images (`img(path)` elements).
//!
//! GPUI's default retain-all image cache keeps every decoded RenderImage for
//! the lifetime of the window. Cover-heavy pages (home/search/library) can
//! accumulate far more offscreen covers than are visible, which inflates both
//! GPU texture memory and process working set. This cache drops the least
//! recently used decoded images after `limit` entries; covers still on screen
//! stay, and evicted offscreen covers are re-read from the local PNG when the
//! user scrolls back.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use gpui_kit::{
    hash, App, AppContext as _, ImageCache, ImageCacheError, ImageCacheItem, RenderImage, Resource,
    Window,
};

pub struct LimitedImageCache {
    entries: HashMap<u64, ImageCacheItem>,
    order: VecDeque<u64>,
    limit: usize,
    /// Number of entries evicted because the limit was reached (diagnostics).
    evictions: u64,
}

impl LimitedImageCache {
    pub fn new(cx: &mut App, limit: usize) -> gpui_kit::Entity<Self> {
        let entity = cx.new(|_| Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            limit: limit.max(4),
            evictions: 0,
        });
        cx.observe_release(&entity, |cache, cx| {
            for (_, item) in cache.entries.drain() {
                if let Some(Ok(image)) = item.get() {
                    cx.drop_image(image, None);
                }
            }
            cache.order.clear();
        })
        .detach();
        entity
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn evictions(&self) -> u64 {
        self.evictions
    }

    fn touch(&mut self, hash: u64) {
        if let Some(pos) = self.order.iter().position(|h| *h == hash) {
            self.order.remove(pos);
        }
        self.order.push_back(hash);
    }

    fn evict_overflow(&mut self, window: &mut Window, cx: &mut App) {
        while self.entries.len() > self.limit {
            let Some(victim) = self.order.pop_front() else {
                break;
            };
            if let Some(item) = self.entries.remove(&victim) {
                if let Some(Ok(image)) = item.get() {
                    cx.drop_image(image, Some(window));
                }
                self.evictions = self.evictions.saturating_add(1);
            }
        }
    }

    /// Drop every cached decoded cover texture (used when minimizing to tray).
    /// The window re-requests visible covers on restore and they are re-read
    /// from the local PNG cache.
    pub fn clear(&mut self, window: &mut Window, cx: &mut App) {
        let drained: Vec<(u64, ImageCacheItem)> = self.entries.drain().collect();
        self.order.clear();
        for (_, item) in drained {
            if let Some(Ok(image)) = item.get() {
                cx.drop_image(image, Some(window));
            }
        }
        log::info!("cover texture cache cleared entries=0 limit={}", self.limit);
    }
}

impl ImageCache for LimitedImageCache {
    fn load(
        &mut self,
        resource: &Resource,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        let h = hash(resource);
        if let std::collections::hash_map::Entry::Vacant(slot) = self.entries.entry(h) {
            slot.insert(ImageCacheItem::new(resource, cx));
        }
        self.touch(h);
        let result = self.entries.get(&h).and_then(|item| item.use_image(window));
        if result.is_some() {
            self.evict_overflow(window, cx);
        }
        result
    }
}
