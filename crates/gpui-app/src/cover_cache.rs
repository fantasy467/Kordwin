//! R13: byte-budget LRU texture cache for cover images (`img(path)`).
//!
//! Budget is measured from the actual decoded RGBA bytes (`w * h * 4`) and
//! hard-capped at 12 MB. Visible/near-visible cover paths are pinned by the
//! page viewport and are never chosen for eviction; offscreen entries are
//! dropped with `drop_image` and re-read from the local PNG when scrolled back.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{
    hash, App, AppContext as _, ImageCache, ImageCacheError, ImageCacheItem, RenderImage, Resource,
    Window,
};

pub const COVER_TEXTURE_BUDGET_BYTES: usize = 12 * 1024 * 1024;

struct Entry {
    item: ImageCacheItem,
    bytes: usize,
}

pub struct LimitedImageCache {
    entries: HashMap<u64, Entry>,
    order: VecDeque<u64>,
    pinned: HashSet<u64>,
    limit_bytes: usize,
    bytes_used: usize,
    evictions: u64,
    /// High-water mark for diagnostics/tests.
    peak_bytes: usize,
}

impl LimitedImageCache {
    pub fn new(cx: &mut App, limit_bytes: usize) -> gpui_kit::Entity<Self> {
        let entity = cx.new(|_| Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            pinned: HashSet::new(),
            limit_bytes: limit_bytes.clamp(1024 * 1024, COVER_TEXTURE_BUDGET_BYTES),
            bytes_used: 0,
            evictions: 0,
            peak_bytes: 0,
        });
        cx.observe_release(&entity, |cache, cx| {
            for (_, entry) in cache.entries.drain() {
                if let Some(Ok(image)) = entry.item.get() {
                    cx.drop_image(image, None);
                }
            }
            cache.order.clear();
            cache.pinned.clear();
            cache.bytes_used = 0;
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

    pub fn bytes_used(&self) -> usize {
        self.bytes_used
    }

    pub fn limit_bytes(&self) -> usize {
        self.limit_bytes
    }

    pub fn peak_bytes(&self) -> usize {
        self.peak_bytes
    }

    /// Replace the pinned (visible/near-visible) cover path set.
    pub fn set_pinned_paths(&mut self, paths: &[PathBuf]) {
        self.pinned = paths
            .iter()
            .map(|p| hash(&Resource::from(p.clone())))
            .collect();
    }

    /// Pin one path without clearing the existing pin set.
    pub fn pin_path(&mut self, path: &Path) {
        self.pinned
            .insert(hash(&Resource::from(path.to_path_buf())));
    }

    fn touch(&mut self, hash: u64) {
        if let Some(pos) = self.order.iter().position(|h| *h == hash) {
            self.order.remove(pos);
        }
        self.order.push_back(hash);
    }

    fn evict_overflow(&mut self, window: &mut Window, cx: &mut App) {
        if self.bytes_used <= self.limit_bytes {
            return;
        }
        // Never evict visible/pinned entries. Scan from LRU head for the first
        // unpinned entry; if everything is pinned keep the pin set intact.
        let mut i = 0;
        while self.bytes_used > self.limit_bytes && i < self.order.len() {
            let victim = self.order[i];
            if self.pinned.contains(&victim) {
                i += 1;
                continue;
            }
            self.order.remove(i);
            if let Some(entry) = self.entries.remove(&victim) {
                self.bytes_used = self.bytes_used.saturating_sub(entry.bytes);
                if let Some(Ok(image)) = entry.item.get() {
                    cx.drop_image(image, Some(window));
                }
                self.evictions = self.evictions.saturating_add(1);
            }
        }
    }

    /// Drop every cached decoded cover texture (used when minimizing to tray).
    pub fn clear(&mut self, window: &mut Window, cx: &mut App) {
        let drained: Vec<(u64, Entry)> = self.entries.drain().collect();
        self.order.clear();
        self.bytes_used = 0;
        for (_, entry) in drained {
            if let Some(Ok(image)) = entry.item.get() {
                cx.drop_image(image, Some(window));
            }
        }
        log::info!(
            "cover texture cache cleared entries=0 limit_bytes={}",
            self.limit_bytes
        );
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
            slot.insert(Entry {
                item: ImageCacheItem::new(resource, cx),
                bytes: 0,
            });
        }
        self.touch(h);
        let result = self.entries.get_mut(&h).and_then(|entry| {
            let r = entry.item.use_image(window);
            if let Some(Ok(img)) = r.as_ref() {
                let size = img.size(0);
                let bytes = (size.width.0.max(0) as usize) * (size.height.0.max(0) as usize) * 4;
                if entry.bytes == 0 && bytes > 0 {
                    entry.bytes = bytes;
                    self.bytes_used = self.bytes_used.saturating_add(bytes);
                    self.peak_bytes = self.peak_bytes.max(self.bytes_used);
                }
            }
            r
        });
        if result.is_some() {
            self.evict_overflow(window, cx);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texture_budget_is_at_most_12mb() {
        assert_eq!(COVER_TEXTURE_BUDGET_BYTES, 12 * 1024 * 1024);
    }
}
