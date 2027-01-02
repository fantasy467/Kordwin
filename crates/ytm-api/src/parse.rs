//! InnerTube response parsers for P2-A. Unknown renderers are skipped and counted.

use crate::models::{
    AlbumDetail, ArtistDetail, AudioFormat, HomePage, HomeSection, LibraryPage, PlayerData,
    PlaylistDetail, SearchResults, ShelfKind, Thumbnail, TrackDetail, TrackItem,
};
use serde_json::Value;

// ---------- generic helpers ----------

fn flat_text(v: &Value) -> String {
    if let Some(arr) = v.get("runs").and_then(|r| r.as_array()) {
        let mut s = String::new();
        for r in arr {
            if let Some(t) = r.get("text").and_then(|x| x.as_str()) {
                s.push_str(t);
            }
        }
        return s.trim().to_string();
    }
    if let Some(t) = v.get("simpleText").and_then(|x| x.as_str()) {
        return t.trim().to_string();
    }
    if let Some(t) = v.get("content").and_then(|x| x.as_str()) {
        return t.trim().to_string();
    }
    String::new()
}

fn collect_by_key<'a>(v: &'a Value, key: &str, out: &mut Vec<&'a Value>) {
    match v {
        Value::Object(map) => {
            for (k, val) in map {
                if k == key {
                    out.push(val);
                }
                collect_by_key(val, key, out);
            }
        }
        Value::Array(arr) => {
            for x in arr {
                collect_by_key(x, key, out);
            }
        }
        _ => {}
    }
}

fn find_first<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    let mut out = Vec::new();
    collect_by_key(v, key, &mut out);
    out.into_iter().next()
}

fn find_first_str<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    find_first(v, key).and_then(|x| x.as_str())
}

/// Read the page type attached to the PRIMARY endpoint only.
/// `navigationEndpoint` / `onTap` / a card's first title run are primary;
/// artist chips nested inside flexColumns must never override them.
fn page_type_from_endpoint(endpoint: &Value) -> Option<String> {
    let candidates = [
        endpoint.pointer(
            "/browseEndpoint/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType",
        ),
        endpoint.pointer(
            "/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType",
        ),
        endpoint.get("musicPageType"),
        endpoint.get("pageType"),
    ];
    for c in candidates.into_iter().flatten() {
        if let Some(s) = c.as_str() {
            if s.starts_with("MUSIC_PAGE_TYPE") {
                return Some(s.to_string());
            }
        }
    }
    None
}

fn browse_id_from_endpoint(endpoint: &Value) -> Option<String> {
    endpoint
        .pointer("/browseEndpoint/browseId")
        .and_then(|x| x.as_str())
        .map(String::from)
}

fn video_id_from_endpoint(endpoint: &Value) -> Option<String> {
    endpoint
        .pointer("/watchEndpoint/videoId")
        .and_then(|x| x.as_str())
        .map(String::from)
}

fn first_page_type(v: &Value) -> Option<String> {
    page_type_from_endpoint(v)
}

fn prefix_page_type(browse_id: &str) -> Option<String> {
    if browse_id.starts_with("MPRE") {
        Some("MUSIC_PAGE_TYPE_ALBUM".to_string())
    } else if browse_id.starts_with("VL") {
        Some("MUSIC_PAGE_TYPE_PLAYLIST".to_string())
    } else if browse_id.starts_with("UC") {
        Some("MUSIC_PAGE_TYPE_ARTIST".to_string())
    } else {
        None
    }
}

fn thumbnails_from(v: &Value) -> Vec<Thumbnail> {
    fn parse_list(list: &Value) -> Vec<Thumbnail> {
        let mut out = Vec::new();
        if let Some(arr) = list.as_array() {
            for t in arr {
                let url = t.get("url").and_then(|x| x.as_str()).unwrap_or("");
                if url.is_empty() {
                    continue;
                }
                out.push(Thumbnail {
                    url: url.to_string(),
                    width: t.get("width").and_then(|x| x.as_u64()).map(|x| x as u32),
                    height: t.get("height").and_then(|x| x.as_u64()).map(|x| x as u32),
                });
            }
        }
        out
    }
    // P7-F1c: library playlist/album cards put their cover inside
    // `thumbnailRenderer.musicThumbnailRenderer.thumbnail.thumbnails` (or
    // `thumbnail.musicThumbnailRenderer...`). Some cards also carry an empty
    // `thumbnails` array elsewhere; never stop at the first empty list — pick
    // the first list with a usable URL.
    const CANDIDATE_PATHS: &[&str] = &[
        "/thumbnailRenderer/musicThumbnailRenderer/thumbnail/thumbnails",
        "/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails",
        "/thumbnailRenderer/musicThumbnailRenderer/thumbnails",
        "/thumbnail/musicThumbnailRenderer/thumbnails",
        "/thumbnail/thumbnails",
        "/thumbnailRenderer/thumbnails",
        "/thumbnail/thumbnails",
    ];
    for p in CANDIDATE_PATHS {
        if let Some(list) = v.pointer(p) {
            let out = parse_list(list);
            if !out.is_empty() {
                return out;
            }
        }
    }
    let mut lists = Vec::new();
    collect_by_key(v, "thumbnails", &mut lists);
    for list in lists {
        let out = parse_list(list);
        if !out.is_empty() {
            return out;
        }
    }
    Vec::new()
}

fn parse_duration_token(tok: &str) -> Option<u32> {
    let parts: Vec<&str> = tok.trim().split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return None;
    }
    if !parts
        .iter()
        .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    let mut secs: u32 = 0;
    for p in parts {
        secs = secs.checked_mul(60)?.checked_add(p.parse::<u32>().ok()?)?;
    }
    Some(secs)
}

fn split_tokens(text: &str) -> Vec<String> {
    text.split('•')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

#[derive(Default, Debug)]
struct RunInfo {
    text: String,
    watch_video: Option<String>,
    browse_id: Option<String>,
    page_type: Option<String>,
}

fn run_infos(v: &Value) -> Vec<RunInfo> {
    let mut out = Vec::new();
    let Some(runs) = v.get("runs").and_then(|r| r.as_array()) else {
        return out;
    };
    for r in runs {
        let text = r
            .get("text")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let ep = r.get("navigationEndpoint");
        let mut info = RunInfo {
            text,
            ..Default::default()
        };
        if let Some(ep) = ep {
            info.watch_video = ep
                .get("watchEndpoint")
                .and_then(|w| w.get("videoId"))
                .and_then(|x| x.as_str())
                .map(String::from);
            if let Some(b) = ep.get("browseEndpoint") {
                info.browse_id = b.get("browseId").and_then(|x| x.as_str()).map(String::from);
            }
            info.page_type = first_page_type(ep);
        }
        out.push(info);
    }
    out
}

fn is_artist_browse(r: &RunInfo) -> bool {
    r.page_type.as_deref() == Some("MUSIC_PAGE_TYPE_ARTIST")
        || r.browse_id
            .as_deref()
            .map(|b| b.starts_with("UC"))
            .unwrap_or(false)
}

fn is_album_browse(r: &RunInfo) -> bool {
    r.page_type.as_deref() == Some("MUSIC_PAGE_TYPE_ALBUM")
        || r.browse_id
            .as_deref()
            .map(|b| b.starts_with("MPRE"))
            .unwrap_or(false)
}

/// Parse a `musicResponsiveListItemRenderer` (used by search rows, album/playlist tracks).
pub fn parse_responsive_item(item: &Value, fallback_thumbs: &[Thumbnail]) -> Option<TrackItem> {
    let columns = item.get("flexColumns").and_then(|c| c.as_array())?;
    let mut col_texts: Vec<String> = Vec::new();
    let mut col_runs: Vec<Vec<RunInfo>> = Vec::new();
    for c in columns {
        let text_node = c
            .get("musicResponsiveListItemFlexColumnRenderer")
            .and_then(|r| r.get("text"))
            .cloned()
            .unwrap_or(Value::Null);
        col_texts.push(flat_text(&text_node));
        col_runs.push(run_infos(&text_node));
    }
    let title = col_texts.first().cloned().unwrap_or_default();
    if title.is_empty() {
        return None;
    }

    let top_nav = item.get("navigationEndpoint");
    let title_nav = item.pointer(
        "/flexColumns/0/musicResponsiveListItemFlexColumnRenderer/text/runs/0/navigationEndpoint",
    );
    // Primary navigation only (top-level navigationEndpoint or the title run);
    // NEVER recurse into flexColumns/artist chips (that misclassified albums
    // such as MPREb_… as MUSIC_PAGE_TYPE_ARTIST).
    let mut page_type = top_nav
        .and_then(first_page_type)
        .or_else(|| title_nav.and_then(first_page_type));
    let mut artists: Vec<String> = Vec::new();
    let mut album: Option<String> = None;
    for runs in &col_runs {
        for r in runs {
            let t = r.text.trim();
            if t.is_empty() || t == "•" {
                continue;
            }
            if is_artist_browse(r) && !artists.iter().any(|a| a == t) {
                artists.push(t.to_string());
            } else if is_album_browse(r)
                && album.is_none()
                && !t.chars().all(|c| c.is_ascii_digit())
            {
                album = Some(t.to_string());
            }
            if page_type.is_none() && r.page_type.is_some() {
                page_type = r.page_type.clone();
            }
        }
    }

    // Subtitle (2nd column) tokens: kind tag / duration / artists / year
    let sub_raw = col_texts.get(1).cloned().unwrap_or_default();
    let tokens = split_tokens(&sub_raw);
    let mut duration_secs = None;
    for tok in &tokens {
        if let Some(d) = parse_duration_token(tok) {
            duration_secs = Some(d);
        }
    }
    // Duration can also live in fixedColumns (album/playlist track rows).
    if duration_secs.is_none() {
        if let Some(fixed) = item.get("fixedColumns").and_then(|c| c.as_array()) {
            for f in fixed {
                let t = flat_text(
                    f.get("musicResponsiveListItemFixedColumnRenderer")
                        .and_then(|r| r.get("text"))
                        .unwrap_or(&Value::Null),
                );
                if let Some(d) = parse_duration_token(&t) {
                    duration_secs = Some(d);
                    break;
                }
            }
        }
    }

    let mut plays_text = None;
    for (idx, txt) in col_texts.iter().enumerate().skip(2) {
        if txt.is_empty() {
            continue;
        }
        if txt.starts_with("播放次数")
            || txt.starts_with("播放")
            || txt.contains('亿')
            || txt.contains('万')
        {
            plays_text = Some(txt.clone());
            let _ = idx;
            break;
        }
    }
    if plays_text.is_none() {
        if let Some(t) = col_texts.iter().skip(2).find(|t| !t.is_empty()) {
            plays_text = Some(t.clone());
        }
    }

    let mut video_id = item
        .get("playlistItemData")
        .and_then(|d| d.get("videoId"))
        .and_then(|x| x.as_str())
        .map(String::from);
    if video_id.is_none() {
        video_id = col_runs
            .iter()
            .flat_map(|rs| rs.iter())
            .find_map(|r| r.watch_video.clone());
    }
    if video_id.is_none() {
        video_id = find_first_str(item, "videoId").map(String::from);
    }

    let primary_browse_id = top_nav
        .and_then(browse_id_from_endpoint)
        .or_else(|| title_nav.and_then(browse_id_from_endpoint));
    let mut browse_id = primary_browse_id.clone();
    if video_id.is_none() {
        video_id = top_nav
            .and_then(video_id_from_endpoint)
            .or_else(|| title_nav.and_then(video_id_from_endpoint));
    }
    if browse_id.is_none() {
        browse_id = col_runs
            .first()
            .and_then(|rs| rs.iter().find_map(|r| r.browse_id.clone()));
    }
    if browse_id.is_none() && video_id.is_none() {
        // Only fall back to a browse chip for browse-type cards; a playable
        // song row must keep browse_id=None so clicking it plays the track
        // instead of opening a nested album/playlist chip.
        browse_id = col_runs.iter().flat_map(|rs| rs.iter()).find_map(|r| {
            r.browse_id
                .as_deref()
                .filter(|b| b.starts_with("MPRE") || b.starts_with("VL"))
                .map(String::from)
        });
    }

    if page_type.is_none() {
        page_type = primary_browse_id.as_deref().and_then(prefix_page_type);
    }

    let mut thumbnails = thumbnails_from(item);
    if thumbnails.is_empty() {
        thumbnails = fallback_thumbs.to_vec();
    }

    Some(TrackItem {
        video_id,
        browse_id,
        title,
        artists,
        album,
        duration_secs,
        thumbnails,
        page_type,
        subtitle: (!sub_raw.is_empty()).then_some(sub_raw),
        plays_text,
        params: None,
        icon: None,
    })
}

/// Find the lyrics browseId in a `next` response (tab renderer with
/// `musicLyricsBrowseRenderer` endpoint). Returns None when absent.
/// Parse a single-track detail response (`next` endpoint, or a player-shaped
/// object with `videoDetails`). Always returns the best available metadata;
/// never errors for empty fields (the UI shows what exists plus a hint).
pub fn parse_track_detail(v: &Value, video_id: &str) -> TrackDetail {
    let mut out = TrackDetail {
        video_id: video_id.to_string(),
        ..Default::default()
    };
    if let Some(vd) = v.get("videoDetails") {
        out.title = vd
            .get("title")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        out.artists = vd
            .get("author")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        out.duration_secs = vd.get("lengthSeconds").and_then(|x| {
            x.as_u64()
                .map(|n| n as u32)
                .or_else(|| x.as_str().and_then(|s| s.parse::<u32>().ok()))
        });
        out.thumbnails = thumbnails_from(vd.get("thumbnail").unwrap_or(&Value::Null));
    }
    let mut panels = Vec::new();
    collect_by_key(v, "playlistPanelVideoRenderer", &mut panels);
    let pick = panels
        .iter()
        .find(|p| p.get("videoId").and_then(|x| x.as_str()) == Some(video_id))
        .or_else(|| panels.first());
    if let Some(p) = pick {
        let title = flat_text(p.get("title").unwrap_or(&Value::Null));
        if !title.is_empty() {
            out.title = title;
        }
        let by = p
            .get("longBylineText")
            .or_else(|| p.get("shortBylineText"))
            .map(flat_text)
            .unwrap_or_default();
        if !by.is_empty() {
            out.artists = by;
        }
        if out.duration_secs.is_none() {
            out.duration_secs = p
                .get("lengthText")
                .map(flat_text)
                .and_then(|s| parse_duration_token(&s));
        }
        let th = thumbnails_from(p.get("thumbnail").unwrap_or(&Value::Null));
        if !th.is_empty() {
            out.thumbnails = th;
        }
    }
    if out.title.is_empty() {
        let mut rows = Vec::new();
        collect_by_key(v, "musicResponsiveListItemRenderer", &mut rows);
        for row in rows {
            let s = serde_json::to_string(&row).unwrap_or_default();
            if s.contains(video_id) {
                if let Some(t) = parse_responsive_item(row, &[]) {
                    if out.title.is_empty() {
                        out.title = t.title;
                    }
                    if out.artists.is_empty() && !t.artists.is_empty() {
                        out.artists = t.artists.join(", ");
                    }
                    if out.duration_secs.is_none() {
                        out.duration_secs = t.duration_secs;
                    }
                    if out.thumbnails.is_empty() {
                        out.thumbnails = t.thumbnails;
                    }
                    if out.album.is_none() {
                        out.album = t.album;
                    }
                    break;
                }
            }
        }
    }
    out
}

pub fn extract_lyrics_browse_id(v: &Value) -> Option<String> {
    let mut browses = Vec::new();
    collect_by_key(v, "browseEndpoint", &mut browses);
    for b in browses {
        let id = b.get("browseId").and_then(|x| x.as_str()).unwrap_or("");
        if id.starts_with("MPLYt") {
            return Some(id.to_string());
        }
    }
    None
}

/// Parse lyrics text from a `browse` response over `MPLYt*`
/// (`musicLyricsBrowseRenderer` → description runs).
pub fn parse_lyrics(v: &Value) -> crate::models::Lyrics {
    let mut renderers = Vec::new();
    collect_by_key(v, "musicLyricsBrowseRenderer", &mut renderers);
    let mut text = String::new();
    for r in renderers {
        if let Some(desc) = r.get("description") {
            text.push_str(&flat_text(desc));
        }
    }
    crate::models::Lyrics {
        text: text.trim().to_string(),
    }
}

/// Parse the `player` response: playability + ranked audio candidates
/// (itag 140 > 251 > bitrate). Follows the P0 spike recipe.
pub fn parse_player(v: &Value) -> PlayerData {
    // status/reason are plain strings (not runs) in the player response.
    let playability = v
        .pointer("/playabilityStatus/status")
        .and_then(|x| x.as_str())
        .unwrap_or_default()
        .to_string();
    let reason = v
        .pointer("/playabilityStatus/reason")
        .and_then(|x| x.as_str())
        .unwrap_or_default()
        .to_string();
    let expires = v
        .pointer("/streamingData/expiresInSeconds")
        .and_then(|x| x.as_u64())
        .or_else(|| {
            v.pointer("/streamingData/expiresInSeconds")
                .and_then(|x| x.as_str())
                .and_then(|s| s.parse().ok())
        });

    let mut formats: Vec<AudioFormat> = Vec::new();
    if let Some(arr) = v
        .pointer("/streamingData/adaptiveFormats")
        .and_then(|x| x.as_array())
    {
        for f in arr {
            let mime = f.get("mimeType").and_then(|x| x.as_str()).unwrap_or("");
            if !mime.starts_with("audio/") {
                continue;
            }
            let itag = f.get("itag").and_then(|x| x.as_u64()).unwrap_or(0);
            let bitrate = f.get("bitrate").and_then(|x| x.as_u64()).unwrap_or(0);
            formats.push(AudioFormat {
                itag,
                mime: mime.to_string(),
                bitrate,
                url: f.get("url").and_then(|x| x.as_str()).map(|s| s.to_string()),
                signature_cipher: f
                    .get("signatureCipher")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string()),
            });
        }
    }
    // Rank: itag 140 (AAC 128k) > 251 (Opus) > descending bitrate.
    formats.sort_by(|a, b| {
        let rank = |itag: u64| -> i64 {
            if itag == 140 {
                3000
            } else if itag == 251 {
                2000
            } else {
                1000
            }
        };
        let (ra, rb) = (rank(a.itag), rank(b.itag));
        rb.cmp(&ra).then(b.bitrate.cmp(&a.bitrate))
    });

    PlayerData {
        playability,
        reason,
        audio_formats: formats,
        expires_secs: expires,
    }
}

/// Parse the signed-in library browse (`FEmusic_library_landing` landing page).
/// Supports multiple container shapes (musicShelfRenderer / gridRenderer /
/// musicCarouselShelfRenderer) and classifies shelves by title or by item
/// browseId/pageType when untitled. Legacy uploads shelves remain skipped.
pub fn parse_library(v: &Value) -> LibraryPage {
    parse_library_hint(v, None)
}

/// Like [`parse_library`] but when `section_hint` is one of `playlists`,
/// `liked_songs`, `albums`, `artists`, `songs`, all items parsed from the
/// response go into that bucket regardless of shelf title (the section
/// browse endpoints have fixed semantics; titles vary by locale/AB test).
pub fn parse_library_hint(v: &Value, section_hint: Option<&str>) -> LibraryPage {
    fn container_title(kind: &str, node: &Value) -> String {
        match kind {
            "grid" => {
                let t = node
                    .pointer("/header/gridHeaderRenderer/title")
                    .map(flat_text)
                    .unwrap_or_default();
                if !t.is_empty() {
                    t
                } else {
                    flat_text(node.get("title").unwrap_or(&Value::Null))
                }
            }
            "carousel" => {
                let t = node
                    .pointer("/header/musicCarouselShelfBasicHeaderRenderer/title")
                    .map(flat_text)
                    .unwrap_or_default();
                if !t.is_empty() {
                    t
                } else {
                    flat_text(node.get("title").unwrap_or(&Value::Null))
                }
            }
            _ => flat_text(node.get("title").unwrap_or(&Value::Null)),
        }
    }

    fn collect_containers<'a>(value: &'a Value, out: &mut Vec<(&'static str, &'a Value)>) {
        match value {
            Value::Object(map) => {
                if let Some(shelf) = map.get("musicShelfRenderer") {
                    out.push(("shelf", shelf));
                } else if let Some(shelf) = map.get("musicPlaylistShelfRenderer") {
                    out.push(("playlist_shelf", shelf));
                } else if let Some(grid) = map.get("gridRenderer") {
                    out.push(("grid", grid));
                } else if let Some(car) = map.get("musicCarouselShelfRenderer") {
                    out.push(("carousel", car));
                }
                for (k, val) in map {
                    // Do not descend into a matched container's own children
                    // (avoids double-counting nested structures).
                    if matches!(
                        k.as_str(),
                        "musicShelfRenderer"
                            | "musicPlaylistShelfRenderer"
                            | "gridRenderer"
                            | "musicCarouselShelfRenderer"
                    ) {
                        continue;
                    }
                    collect_containers(val, out);
                }
            }
            Value::Array(arr) => {
                for x in arr {
                    collect_containers(x, out);
                }
            }
            _ => {}
        }
    }

    fn push_item(t: TrackItem, out: &mut LibraryPage) -> bool {
        let bid = t.browse_id.as_deref().unwrap_or("");
        let pt = t.page_type.as_deref().unwrap_or("");
        if bid.starts_with("VL") || pt.contains("PLAYLIST") {
            out.playlists.push(t);
            true
        } else if bid.starts_with("MPRE") || pt.contains("ALBUM") {
            out.albums.push(t);
            true
        } else if bid.starts_with("UC") || pt.contains("ARTIST") || pt.contains("USER_CHANNEL") {
            out.artists.push(t);
            true
        } else if t.video_id.is_some() {
            out.songs.push(t);
            true
        } else {
            false
        }
    }

    let mut out = LibraryPage::default();
    let mut skipped = 0usize;
    let mut containers = Vec::new();
    collect_containers(v, &mut containers);
    for (kind, node) in containers {
        let title = container_title(kind, node);
        let lower = title.to_lowercase();
        let items: Vec<Value> = match kind {
            "grid" => node
                .get("items")
                .and_then(|c| c.as_array())
                .cloned()
                .unwrap_or_default(),
            _ => node
                .get("contents")
                .and_then(|c| c.as_array())
                .cloned()
                .unwrap_or_default(),
        };
        if items.is_empty() {
            continue;
        }
        let mut parsed = Vec::new();
        for it in &items {
            if it.get("musicNavigationButtonRenderer").is_some() {
                continue; // "new playlist" action tile, not a library item
            }
            if let Some(t) = parse_shelf_item(it, &mut skipped) {
                let lower_title = t.title.to_lowercase();
                if lower_title == "新建播放列表"
                    || lower_title == "新建歌单"
                    || lower_title == "new playlist"
                {
                    continue;
                }
                parsed.push(t);
            }
        }
        if parsed.is_empty() {
            skipped += 1;
            continue;
        }
        if let Some(hint) = section_hint {
            match hint {
                "playlists" => out.playlists.extend(parsed),
                "liked_songs" => out.liked_songs.extend(parsed),
                "albums" => out.albums.extend(parsed),
                "artists" => out.artists.extend(parsed),
                "songs" => out.songs.extend(parsed),
                _ => {
                    out.songs.extend(parsed);
                }
            }
            continue;
        }
        let is_liked = lower.contains("点赞") || lower.contains("liked") || lower.contains("喜欢");
        let is_playlists = lower.contains("播放列表") || lower.contains("playlist");
        let is_albums = lower.contains("专辑") || lower.contains("album");
        let is_artists =
            lower.contains("艺人") || lower.contains("音乐人") || lower.contains("artist");
        let is_songs = lower.contains("歌曲") || lower.contains("songs") || lower.contains("song");
        if is_liked {
            out.liked_songs.extend(parsed);
        } else if is_playlists {
            out.playlists.extend(parsed);
        } else if is_albums {
            out.albums.extend(parsed);
        } else if is_artists {
            out.artists.extend(parsed);
        } else if is_songs {
            out.songs.extend(parsed);
        } else if title.trim().is_empty() {
            // Untitled grid (e.g. landing tiles): classify each item.
            let mut unknown = 0usize;
            for t in parsed {
                if !push_item(t, &mut out) {
                    unknown += 1;
                }
            }
            skipped += unknown;
        } else {
            // Uploads / unknown personal shelf: keep counted as skipped.
            skipped += 1;
        }
    }
    // Continuation token (if the landing page offers "show more").
    let mut commands = Vec::new();
    collect_by_key(v, "continuationCommand", &mut commands);
    for c in commands {
        if let Some(tok) = c
            .get("token")
            .and_then(|x| x.as_str())
            .filter(|s| !s.is_empty())
        {
            out.continuation = Some(tok.to_string());
            break;
        }
    }
    out.skipped_renderers = skipped;
    out
}

/// Parse `musicTwoRowItemRenderer` (home/explore/artist carousels).
pub fn parse_two_row(item: &Value) -> Option<TrackItem> {
    let tr = item.get("musicTwoRowItemRenderer")?;
    let title = flat_text(tr.get("title").unwrap_or(&Value::Null));
    if title.is_empty() {
        return None;
    }
    let subtitle = flat_text(tr.get("subtitle").unwrap_or(&Value::Null));
    let nav = tr.get("navigationEndpoint");
    let video_id = nav
        .and_then(|n| n.get("watchEndpoint"))
        .and_then(|w| w.get("videoId"))
        .and_then(|x| x.as_str())
        .map(String::from);
    let browse_id = nav
        .and_then(|n| n.get("browseEndpoint"))
        .and_then(|b| b.get("browseId"))
        .and_then(|x| x.as_str())
        .map(String::from);
    let page_type = nav
        .and_then(first_page_type)
        .or_else(|| {
            tr.pointer("/title/runs/0/navigationEndpoint")
                .and_then(first_page_type)
        })
        .or_else(|| {
            browse_id.as_deref().and_then(|b| {
                if b.starts_with("MPRE") {
                    Some("MUSIC_PAGE_TYPE_ALBUM".to_string())
                } else if b.starts_with("VL") {
                    Some("MUSIC_PAGE_TYPE_PLAYLIST".to_string())
                } else if b.starts_with("UC") {
                    Some("MUSIC_PAGE_TYPE_ARTIST".to_string())
                } else {
                    None
                }
            })
        });
    let artists: Vec<String> = subtitle
        .split('、')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && !s.chars().all(|c| c.is_ascii_digit()))
        .collect();
    let thumbnails = thumbnails_from(tr);
    Some(TrackItem {
        video_id,
        browse_id,
        title,
        artists,
        album: None,
        duration_secs: None,
        thumbnails,
        page_type,
        subtitle: (!subtitle.is_empty()).then_some(subtitle),
        plays_text: None,
        params: None,
        icon: None,
    })
}

fn parse_nav_button(item: &Value) -> Option<TrackItem> {
    let nb = item.get("musicNavigationButtonRenderer")?;
    let title = flat_text(nb.get("buttonText").unwrap_or(&Value::Null));
    if title.is_empty() {
        return None;
    }
    let browse = nb.get("clickCommand").and_then(|c| c.get("browseEndpoint"));
    let params = browse
        .and_then(|b| b.get("params"))
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .map(String::from);
    let browse_id = browse
        .and_then(|b| b.get("browseId"))
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| {
            // Mood/genre category cards often carry params only.
            params
                .as_ref()
                .map(|_| "FEmusic_moods_and_genres_category".to_string())
        });
    let icon = nb
        .pointer("/iconStyle/icon/iconType")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .map(String::from);
    let thumbnails = thumbnails_from(nb);
    Some(TrackItem {
        browse_id,
        title,
        page_type: Some("MUSIC_PAGE_TYPE_MOOD_CATEGORY".to_string()),
        thumbnails,
        params,
        icon,
        ..Default::default()
    })
}

/// Parse one renderer object inside a shelf/grid; returns None and increments skipped if unknown.
pub fn parse_shelf_item(item: &Value, skipped: &mut usize) -> Option<TrackItem> {
    let map = item.as_object()?;
    if map.contains_key("musicTwoRowItemRenderer") {
        return parse_two_row(item);
    }
    if map.contains_key("musicResponsiveListItemRenderer") {
        return parse_responsive_item(&item["musicResponsiveListItemRenderer"], &[]);
    }
    if map.contains_key("musicNavigationButtonRenderer") {
        return parse_nav_button(item);
    }
    *skipped += 1;
    log::debug!("skipping unknown shelf item renderer");
    None
}

/// Parse sectionList contents (home / explore / artist single-column layouts).
pub fn parse_sections(contents: &[Value], skipped: &mut usize) -> Vec<HomeSection> {
    let mut sections = Vec::new();
    for sec in contents {
        let Some(map) = sec.as_object() else {
            *skipped += 1;
            continue;
        };
        if let Some(car) = map.get("musicCarouselShelfRenderer") {
            let header = car
                .get("header")
                .and_then(|h| h.get("musicCarouselShelfBasicHeaderRenderer"));
            let title = header
                .map(|h| flat_text(h.get("title").unwrap_or(&Value::Null)))
                .unwrap_or_default();
            let mut items = Vec::new();
            if let Some(arr) = car.get("contents").and_then(|c| c.as_array()) {
                for it in arr {
                    if let Some(t) = parse_shelf_item(it, skipped) {
                        items.push(t);
                    }
                }
            }
            if items.is_empty() {
                continue;
            }
            sections.push(HomeSection {
                title,
                shelf_kind: ShelfKind::Carousel,
                items,
            });
        } else if let Some(shelf) = map.get("musicShelfRenderer") {
            let title = flat_text(shelf.get("title").unwrap_or(&Value::Null));
            let mut items = Vec::new();
            if let Some(arr) = shelf.get("contents").and_then(|c| c.as_array()) {
                for it in arr {
                    if let Some(t) = parse_shelf_item(it, skipped) {
                        items.push(t);
                    }
                }
            }
            if items.is_empty() {
                continue;
            }
            sections.push(HomeSection {
                title,
                shelf_kind: ShelfKind::Shelf,
                items,
            });
        } else if let Some(grid) = map.get("gridRenderer") {
            let mut items = Vec::new();
            if let Some(arr) = grid.get("items").and_then(|c| c.as_array()) {
                for it in arr {
                    if let Some(t) = parse_shelf_item(it, skipped) {
                        items.push(t);
                    }
                }
            }
            if !items.is_empty() {
                let header_title = grid
                    .pointer("/header/gridHeaderRenderer/title")
                    .map(flat_text)
                    .unwrap_or_default();
                sections.push(HomeSection {
                    title: if header_title.is_empty() {
                        "分类".to_string()
                    } else {
                        header_title
                    },
                    shelf_kind: ShelfKind::Grid,
                    items,
                });
            }
        } else {
            // e.g. musicTastebuilderShelfRenderer, musicDescriptionShelfRenderer
            *skipped += 1;
        }
    }
    sections
}

fn home_tab_sections(v: &Value) -> Vec<Value> {
    if let Some(c) = v
        .pointer("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
        .and_then(|c| c.as_array())
    {
        return c.clone();
    }
    if let Some(c) = v
        .pointer("/contents/twoColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
        .and_then(|c| c.as_array())
    {
        return c.clone();
    }
    if let Some(c) = v
        .pointer(
            "/contents/twoColumnBrowseResultsRenderer/primaryContents/sectionListRenderer/contents",
        )
        .and_then(|c| c.as_array())
    {
        return c.clone();
    }
    Vec::new()
}

pub fn parse_home(v: &Value) -> HomePage {
    let mut page = parse_home_like(&home_tab_sections(v));
    if page.sections.is_empty() {
        page = parse_any_browse_sections(v);
    }
    if page.continuation.is_none() {
        page.continuation = find_page_continuation(v);
    }
    page
}

pub fn parse_explore(v: &Value) -> HomePage {
    let page = parse_home_like(&home_tab_sections(v));
    if page.sections.is_empty() {
        parse_any_browse_sections(v)
    } else {
        page
    }
}

/// Parse an explore/category browse response (moods & genres root or category
/// content, charts, new releases). Uses the standard tab section list first
/// and falls back to scanning grid/carousel/shelf containers anywhere.
pub fn parse_explore_browse(v: &Value) -> HomePage {
    let page = parse_home_like(&home_tab_sections(v));
    if page.sections.is_empty() {
        parse_any_browse_sections(v)
    } else {
        page
    }
}

fn find_page_continuation(v: &Value) -> Option<String> {
    // Prefer an explicit continuationItemRenderer at the end of the feed.
    fn find_ci(v: &Value) -> Option<String> {
        match v {
            Value::Object(map) => {
                if let Some(ci) = map.get("continuationItemRenderer") {
                    if let Some(tok) = find_any_token(ci) {
                        return Some(tok);
                    }
                }
                if let Some(arr) = map.get("contents").and_then(|c| c.as_array()) {
                    for item in arr.iter().rev() {
                        if let Some(t) = find_ci(item) {
                            return Some(t);
                        }
                    }
                }
                for val in map.values() {
                    if let Some(t) = find_ci(val) {
                        return Some(t);
                    }
                }
                None
            }
            Value::Array(arr) => arr.iter().rev().find_map(find_ci),
            _ => None,
        }
    }
    fn find_any_token(v: &Value) -> Option<String> {
        match v {
            Value::Object(map) => {
                if let Some(cmd) = map.get("continuationCommand") {
                    if let Some(tok) = cmd.get("token").and_then(|t| t.as_str()) {
                        if !tok.is_empty() {
                            return Some(tok.to_string());
                        }
                    }
                }
                for val in map.values() {
                    if let Some(t) = find_any_token(val) {
                        return Some(t);
                    }
                }
                None
            }
            Value::Array(arr) => arr.iter().find_map(find_any_token),
            _ => None,
        }
    }
    find_ci(v).or_else(|| find_any_token(v))
}

fn parse_home_like(contents: &[Value]) -> HomePage {
    let mut skipped = 0usize;
    let sections = parse_sections(contents, &mut skipped);
    HomePage {
        sections,
        skipped_renderers: skipped,
        continuation: None,
    }
}

/// Fallback browse parser: collect every grid/carousel/shelf renderer outside
/// another matched container (used by charts/new-releases/mood-category pages
/// whose payload nests section lists under itemSectionRenderer or similar).
fn parse_any_browse_sections(v: &Value) -> HomePage {
    fn collect<'a>(value: &'a Value, out: &mut Vec<(&'static str, &'a Value)>) {
        match value {
            Value::Object(map) => {
                if let Some(n) = map.get("musicCarouselShelfRenderer") {
                    out.push(("carousel", n));
                    return;
                } else if let Some(n) = map.get("gridRenderer") {
                    out.push(("grid", n));
                    return;
                } else if let Some(n) = map.get("musicShelfRenderer") {
                    out.push(("shelf", n));
                    return;
                }
                for val in map.values() {
                    collect(val, out);
                }
            }
            Value::Array(arr) => {
                for x in arr {
                    collect(x, out);
                }
            }
            _ => {}
        }
    }
    let mut containers = Vec::new();
    collect(v, &mut containers);
    let mut sections = Vec::new();
    let mut skipped = 0usize;
    for (kind, node) in containers {
        let title = match kind {
            "carousel" => node
                .pointer("/header/musicCarouselShelfBasicHeaderRenderer/title")
                .map(flat_text)
                .unwrap_or_default(),
            "grid" => node
                .pointer("/header/gridHeaderRenderer/title")
                .map(flat_text)
                .unwrap_or_default(),
            _ => flat_text(node.get("title").unwrap_or(&Value::Null)),
        };
        let items_val = match kind {
            "grid" => node.get("items"),
            _ => node.get("contents"),
        };
        let mut items = Vec::new();
        if let Some(arr) = items_val.and_then(|c| c.as_array()) {
            for it in arr {
                if let Some(t) = parse_shelf_item(it, &mut skipped) {
                    items.push(t);
                } else if skipped > 0 && items.is_empty() && arr.len() == 1 {
                    // counted by parse_shelf_item
                }
            }
        }
        if items.is_empty() {
            skipped += 1;
            continue;
        }
        sections.push(HomeSection {
            title,
            shelf_kind: match kind {
                "grid" => ShelfKind::Grid,
                "shelf" => ShelfKind::Shelf,
                _ => ShelfKind::Carousel,
            },
            items,
        });
    }
    HomePage {
        sections,
        skipped_renderers: skipped,
        continuation: None,
    }
}

/// Parse `search` response. Classification uses the second-column type tag
/// (歌曲/视频/专辑/音乐人/播放列表…) with pageType fallback.
pub fn parse_search(v: &Value) -> SearchResults {
    let mut res = SearchResults::default();
    let sections = v
        .pointer("/contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
        .and_then(|c| c.as_array())
        .cloned()
        .unwrap_or_default();

    for sec in &sections {
        let Some(map) = sec.as_object() else { continue };
        if let Some(card) = map.get("musicCardShelfRenderer") {
            let title = flat_text(card.get("title").unwrap_or(&Value::Null));
            if !title.is_empty() {
                let subtitle = flat_text(card.get("subtitle").unwrap_or(&Value::Null));
                let primary_nav = card
                    .get("onTap")
                    .or_else(|| card.get("navigationEndpoint"))
                    .or_else(|| card.pointer("/title/runs/0/navigationEndpoint"));
                let browse_id = primary_nav
                    .and_then(browse_id_from_endpoint)
                    .or_else(|| find_first_str(card, "browseId").map(String::from));
                let video_id = primary_nav
                    .and_then(video_id_from_endpoint)
                    .or_else(|| find_first_str(card, "videoId").map(String::from));
                let page_type = primary_nav
                    .and_then(first_page_type)
                    .or_else(|| browse_id.as_deref().and_then(prefix_page_type));
                res.top_result = Some(TrackItem {
                    video_id,
                    browse_id,
                    title,
                    artists: Vec::new(),
                    album: None,
                    duration_secs: None,
                    thumbnails: thumbnails_from(card),
                    page_type,
                    subtitle: (!subtitle.is_empty()).then_some(subtitle),
                    plays_text: None,
                    params: None,
                    icon: None,
                });
            }
            // The top card also embeds a few responsive rows (e.g. top songs).
            if let Some(items) = card.get("contents").and_then(|c| c.as_array()) {
                for it in items {
                    if let Some(resp) = it.get("musicResponsiveListItemRenderer") {
                        if let Some(item) = parse_responsive_item(resp, &[]) {
                            classify_search_item(item, &mut res);
                        }
                    }
                }
            }
        } else if let Some(section) = map.get("itemSectionRenderer") {
            if let Some(items) = section.get("contents").and_then(|c| c.as_array()) {
                for it in items {
                    if let Some(map2) = it.as_object() {
                        if let Some(resp) = map2.get("musicResponsiveListItemRenderer") {
                            if let Some(item) = parse_responsive_item(resp, &[]) {
                                classify_search_item(item, &mut res);
                            }
                        } else if map2.contains_key("musicTwoRowItemRenderer") {
                            if let Some(item) = parse_two_row(it) {
                                classify_search_item(item, &mut res);
                            }
                        } else {
                            res.skipped_unknown += 1;
                        }
                    }
                }
            }
        } else if let Some(shelf) = map.get("musicShelfRenderer") {
            if let Some(items) = shelf.get("contents").and_then(|c| c.as_array()) {
                for it in items {
                    if let Some(map2) = it.as_object() {
                        if let Some(resp) = map2.get("musicResponsiveListItemRenderer") {
                            if let Some(item) = parse_responsive_item(resp, &[]) {
                                classify_search_item(item, &mut res);
                            }
                        } else if map2.contains_key("musicTwoRowItemRenderer") {
                            if let Some(item) = parse_two_row(it) {
                                classify_search_item(item, &mut res);
                            }
                        } else {
                            res.skipped_unknown += 1;
                        }
                    }
                }
            }
        }
    }
    res
}

fn classify_search_item(item: TrackItem, res: &mut SearchResults) {
    let sub = item.subtitle.clone().unwrap_or_default();
    let tag = sub.split('•').next().unwrap_or("").trim();
    let page = item.page_type.clone().unwrap_or_default();
    match tag {
        "歌曲" => res.songs.push(item),
        "视频" | "分集" | "播客" => res.videos.push(item),
        "专辑" | "单曲" | "EP" | "迷你专辑" => res.albums.push(item),
        "音乐人" | "个人资料" | "艺术家" => res.artists.push(item),
        "播放列表" | "播放列表专辑" => res.playlists.push(item),
        _ => {
            if page.contains("ALBUM") {
                res.albums.push(item);
            } else if page.contains("ARTIST") || page.contains("USER_CHANNEL") {
                res.artists.push(item);
            } else if page.contains("PLAYLIST") {
                res.playlists.push(item);
            } else if item.video_id.is_some() {
                res.songs.push(item);
            } else {
                res.skipped_unknown += 1;
            }
        }
    }
}

fn find_any_shelf_items(v: &Value) -> Vec<Value> {
    // Preferred: legacy twoColumnBrowseResultsRenderer.secondaryContents.
    if let Some(arr) = v
        .pointer("/contents/twoColumnBrowseResultsRenderer/secondaryContents/sectionListRenderer/contents")
        .and_then(|c| c.as_array())
    {
        for sec in arr {
            if let Some(shelf) = sec.get("musicPlaylistShelfRenderer") {
                if let Some(c) = shelf.get("contents").and_then(|x| x.as_array()) {
                    return c.clone();
                }
            }
            if let Some(shelf) = sec.get("musicShelfRenderer") {
                if let Some(c) = shelf.get("contents").and_then(|x| x.as_array()) {
                    return c.clone();
                }
            }
        }
    }
    // Newer layouts: scan any playlist/shelf renderer anywhere in the response
    // and pick the largest item list (primary track list, not related shelves).
    let mut best: Vec<Value> = Vec::new();
    for key in ["musicPlaylistShelfRenderer", "musicShelfRenderer"] {
        let mut shelves = Vec::new();
        collect_by_key(v, key, &mut shelves);
        for shelf in shelves {
            if let Some(c) = shelf.get("contents").and_then(|x| x.as_array()) {
                if c.len() > best.len() {
                    best = c.clone();
                }
            }
        }
    }
    if !best.is_empty() {
        return best;
    }
    // Last resort: top-level tab sectionList contents (album track shelf).
    for contents in [home_tab_sections(v)] {
        for sec in contents {
            if let Some(c) = sec
                .get("musicShelfRenderer")
                .and_then(|s| s.get("contents"))
                .and_then(|x| x.as_array())
            {
                if c.len() > best.len() {
                    best = c.clone();
                }
            }
        }
    }
    best
}

fn header_info(header: &Value) -> (String, String, String, Option<String>, Vec<Thumbnail>) {
    let title = flat_text(header.get("title").unwrap_or(&Value::Null));
    let subtitle = flat_text(header.get("subtitle").unwrap_or(&Value::Null));
    let strapline = flat_text(header.get("straplineTextOne").unwrap_or(&Value::Null));
    let desc = {
        let raw_desc = header.get("description").cloned().unwrap_or(Value::Null);
        let mut d = flat_text(&raw_desc);
        if d.is_empty() {
            if let Some(inner) = find_first(&raw_desc, "description") {
                d = flat_text(inner);
            }
        }
        if d.is_empty() {
            None
        } else {
            Some(d)
        }
    };
    let thumbs = thumbnails_from(header.get("thumbnail").unwrap_or(&Value::Null));
    (title, subtitle, strapline, desc, thumbs)
}

pub fn parse_album(v: &Value, browse_id: &str) -> AlbumDetail {
    let mut skipped = 0usize;
    let header = [
        "musicResponsiveHeaderRenderer",
        "musicDetailHeaderRenderer",
        "musicEditablePlaylistDetailHeaderRenderer",
        "musicVisualHeaderRenderer",
    ]
    .iter()
    .find_map(|k| find_first(v, k))
    .unwrap_or(&Value::Null);
    let (title, subtitle, artist, _desc, thumbs) = header_info(header);
    let mut tracks = Vec::new();
    for it in find_any_shelf_items(v) {
        if let Some(resp) = it.get("musicResponsiveListItemRenderer") {
            if let Some(mut t) = parse_responsive_item(resp, &thumbs) {
                if t.artists.is_empty() && !artist.is_empty() {
                    t.artists.push(artist.clone());
                }
                if t.album.is_none() && !title.is_empty() {
                    t.album = Some(title.clone());
                }
                tracks.push(t);
            } else {
                skipped += 1;
            }
        } else {
            skipped += 1;
        }
    }
    AlbumDetail {
        browse_id: browse_id.to_string(),
        title,
        subtitle,
        artist,
        thumbnails: thumbs,
        track_count: tracks.len(),
        tracks,
        skipped_renderers: skipped,
    }
}

pub fn parse_playlist(v: &Value, browse_id: &str) -> PlaylistDetail {
    let mut skipped = 0usize;
    let header = [
        "musicResponsiveHeaderRenderer",
        "musicDetailHeaderRenderer",
        "musicEditablePlaylistDetailHeaderRenderer",
        "musicVisualHeaderRenderer",
    ]
    .iter()
    .find_map(|k| find_first(v, k))
    .unwrap_or(&Value::Null);
    let (title, subtitle, _artist, description, thumbs) = header_info(header);
    let mut tracks = Vec::new();
    for it in find_any_shelf_items(v) {
        if let Some(resp) = it.get("musicResponsiveListItemRenderer") {
            if let Some(t) = parse_responsive_item(resp, &thumbs) {
                tracks.push(t);
            } else {
                skipped += 1;
            }
        } else {
            skipped += 1;
        }
    }
    PlaylistDetail {
        browse_id: browse_id.to_string(),
        title,
        subtitle,
        description,
        thumbnails: thumbs,
        track_count: tracks.len(),
        tracks,
        skipped_renderers: skipped,
    }
}

pub fn parse_artist(v: &Value, browse_id: &str) -> ArtistDetail {
    let mut skipped = 0usize;
    let header = [
        "musicImmersiveHeaderRenderer",
        "musicVisualHeaderRenderer",
        "musicResponsiveHeaderRenderer",
    ]
    .iter()
    .find_map(|k| find_first(v, k))
    .unwrap_or(&Value::Null);
    let name = flat_text(header.get("title").unwrap_or(&Value::Null));
    let mut thumbs = thumbnails_from(header.get("thumbnail").unwrap_or(&Value::Null));
    if thumbs.is_empty() {
        if let Some(h) = v.get("header") {
            thumbs = thumbnails_from(h);
        }
    }

    let mut out = ArtistDetail {
        browse_id: browse_id.to_string(),
        name,
        thumbnails: thumbs,
        ..Default::default()
    };
    let contents = home_tab_sections(v);
    for sec in contents {
        let Some(map) = sec.as_object() else {
            skipped += 1;
            continue;
        };
        if let Some(shelf) = map.get("musicShelfRenderer") {
            let title = flat_text(shelf.get("title").unwrap_or(&Value::Null));
            let lower = title.to_ascii_lowercase();
            if title.contains("热门") || lower.contains("popular") || lower.contains("top song") {
                if let Some(items) = shelf.get("contents").and_then(|c| c.as_array()) {
                    for it in items {
                        if let Some(resp) = it.get("musicResponsiveListItemRenderer") {
                            if let Some(t) = parse_responsive_item(resp, &[]) {
                                out.top_songs.push(t);
                            } else {
                                skipped += 1;
                            }
                        } else {
                            skipped += 1;
                        }
                    }
                } else {
                    skipped += 1;
                }
            } else {
                skipped += 1;
            }
        } else if let Some(car) = map.get("musicCarouselShelfRenderer") {
            let header = car
                .get("header")
                .and_then(|h| h.get("musicCarouselShelfBasicHeaderRenderer"));
            let title = header
                .map(|h| flat_text(h.get("title").unwrap_or(&Value::Null)))
                .unwrap_or_default();
            let lower = title.to_ascii_lowercase();
            let mut items = Vec::new();
            if let Some(arr) = car.get("contents").and_then(|c| c.as_array()) {
                for it in arr {
                    if let Some(t) = parse_shelf_item(it, &mut skipped) {
                        items.push(t);
                    }
                }
            }
            if items.is_empty() {
                continue;
            }
            if title.contains("单曲") || lower.contains("single") {
                out.singles.extend(items);
            } else if title.contains("专辑") || lower.contains("album") {
                out.albums.extend(items);
            } else if title.contains("播放列表") || lower.contains("playlist") {
                out.playlists.extend(items);
            } else {
                // 喜欢/相关/粉丝、视频/现场/精选及任何未知 carousel 都归入 related，避免丢内容。
                out.related.extend(items);
            }
        } else {
            skipped += 1;
        }
    }
    out.skipped_renderers = skipped;
    out
}
