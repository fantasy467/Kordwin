use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thumbnail {
    pub url: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackItem {
    pub video_id: Option<String>,
    pub browse_id: Option<String>,
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub duration_secs: Option<u32>,
    pub thumbnails: Vec<Thumbnail>,
    pub page_type: Option<String>,
    pub subtitle: Option<String>,
    pub plays_text: Option<String>,
    /// Browse params for category/navigation cards (e.g. moods/genre params).
    #[serde(default)]
    pub params: Option<String>,
    /// Optional iconType hint (e.g. MUSIC_NEW_RELEASE / TRENDING_UP).
    #[serde(default)]
    pub icon: Option<String>,
}

impl TrackItem {
    pub fn best_thumbnail(&self) -> Option<&Thumbnail> {
        self.thumbnails
            .iter()
            .max_by_key(|t| t.width.unwrap_or(0) * t.height.unwrap_or(0))
    }

    pub fn subtitle_text(&self) -> String {
        if let Some(s) = &self.subtitle {
            if !s.trim().is_empty() {
                return s.clone();
            }
        }
        if !self.artists.is_empty() {
            return self.artists.join("、");
        }
        self.album.clone().unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShelfKind {
    #[default]
    Carousel,
    Shelf,
    Grid,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomeSection {
    pub title: String,
    pub shelf_kind: ShelfKind,
    pub items: Vec<TrackItem>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomePage {
    pub sections: Vec<HomeSection>,
    pub skipped_renderers: usize,
    /// P9-R19: continuation token for loading the remaining home feed pages.
    #[serde(default)]
    pub continuation: Option<String>,
}

impl HomePage {
    pub fn total_items(&self) -> usize {
        self.sections.iter().map(|s| s.items.len()).sum()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchResults {
    pub songs: Vec<TrackItem>,
    pub videos: Vec<TrackItem>,
    pub albums: Vec<TrackItem>,
    pub artists: Vec<TrackItem>,
    pub playlists: Vec<TrackItem>,
    pub top_result: Option<TrackItem>,
    pub skipped_unknown: usize,
}

impl SearchResults {
    pub fn total(&self) -> usize {
        self.songs.len()
            + self.videos.len()
            + self.albums.len()
            + self.artists.len()
            + self.playlists.len()
    }
}

/// Personal library page (P2-G): playlists + liked songs from the signed-in
/// `get_library` browse. Items carry only structural fields (title/artists/id);
/// signed-in responses are never persisted whole.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryPage {
    pub playlists: Vec<TrackItem>,
    pub liked_songs: Vec<TrackItem>,
    /// Landing-page album shelf/tiles (if present).
    #[serde(default)]
    pub albums: Vec<TrackItem>,
    /// Landing-page artist shelf/tiles (if present).
    #[serde(default)]
    pub artists: Vec<TrackItem>,
    /// Landing-page songs shelf/rows (if present; liked songs stay separate).
    #[serde(default)]
    pub songs: Vec<TrackItem>,
    /// Continuation token for the library landing (if present).
    #[serde(default)]
    pub continuation: Option<String>,
    pub skipped_renderers: usize,
}

impl LibraryPage {
    pub fn total(&self) -> usize {
        self.playlists.len() + self.liked_songs.len()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlbumDetail {
    pub browse_id: String,
    pub title: String,
    pub subtitle: String,
    pub artist: String,
    pub thumbnails: Vec<Thumbnail>,
    pub track_count: usize,
    pub tracks: Vec<TrackItem>,
    pub skipped_renderers: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaylistDetail {
    pub browse_id: String,
    pub title: String,
    pub subtitle: String,
    pub description: Option<String>,
    pub thumbnails: Vec<Thumbnail>,
    pub track_count: usize,
    pub tracks: Vec<TrackItem>,
    pub skipped_renderers: usize,
}

/// Single-track detail page (real `next` endpoint metadata; no stream URLs).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackDetail {
    pub video_id: String,
    pub title: String,
    pub artists: String,
    pub album: Option<String>,
    pub duration_secs: Option<u32>,
    pub thumbnails: Vec<Thumbnail>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtistDetail {
    pub browse_id: String,
    pub name: String,
    pub thumbnails: Vec<Thumbnail>,
    pub top_songs: Vec<TrackItem>,
    pub albums: Vec<TrackItem>,
    pub singles: Vec<TrackItem>,
    pub playlists: Vec<TrackItem>,
    pub related: Vec<TrackItem>,
    pub skipped_renderers: usize,
}

/// One audio stream candidate from `streamingData.adaptiveFormats` (P3-D).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioFormat {
    pub itag: u64,
    pub mime: String,
    pub bitrate: u64,
    /// Direct URL when present (no cipher path).
    pub url: Option<String>,
    /// Raw `signatureCipher` when the format needs nsig deciphering.
    pub signature_cipher: Option<String>,
}

/// `player` response subset Kordwin needs (P3-D). Structural fields only —
/// never persisted whole, no personal data.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerData {
    /// `playabilityStatus.status` (OK / LOGIN_REQUIRED / …).
    pub playability: String,
    /// `playabilityStatus.reason` (user-facing on failure).
    pub reason: String,
    /// Audio-only candidates, ranked: itag 140 (AAC 128k) > 251 (Opus) > bitrate.
    pub audio_formats: Vec<AudioFormat>,
    /// `streamingData.expiresInSeconds` (pre-buffer planning).
    pub expires_secs: Option<u64>,
}

impl PlayerData {
    /// Best playable candidate: direct URL first (no nsig needed), else cipher.
    pub fn best(&self) -> Option<&AudioFormat> {
        self.audio_formats.first()
    }

    pub fn direct_url(&self) -> Option<&str> {
        self.audio_formats
            .iter()
            .find(|f| f.url.is_some())
            .and_then(|f| f.url.as_deref())
    }
}

/// Lyrics for the now-playing track (P3-G). Structural data only.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lyrics {
    /// Present = lyrics exist; empty = track has no lyrics (hide entry).
    pub text: String,
}

impl Lyrics {
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
    }
}
