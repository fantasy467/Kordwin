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

fn collect_page_types(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(map) => {
            for (k, val) in map {
                if k == "musicPageType" || k == "pageType" {
                    if let Some(s) = val.as_str() {
                        if s.starts_with("MUSIC_PAGE_TYPE") {
                            out.push(s.to_string());
                        }
                    }
                }
                collect_page_types(val, out);
            }
        }
        Value::Array(arr) => {
            for x in arr {
                collect_page_types(x, out);
            }
        }
        _ => {}
    }
}

fn first_page_type(v: &Value) -> Option<String> {
    let mut pts = Vec::new();
    collect_page_types(v, &mut pts);
    pts.into_iter().next()
}

fn thumbnails_from(v: &Value) -> Vec<Thumbnail> {
    let mut lists = Vec::new();
    collect_by_key(v, "thumbnails", &mut lists);
    let mut out = Vec::new();
    if let Some(list) = lists.into_iter().next() {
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
    }
    out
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

    let mut page_type = first_page_type(item);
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

    let top_nav = item.get("navigationEndpoint");
    if page_type.is_none() {
        page_type = top_nav.and_then(first_page_type);
    }
    let mut browse_id = top_nav
        .and_then(|n| n.get("browseEndpoint"))
        .and_then(|b| b.get("browseId"))
        .and_then(|x| x.as_str())
        .map(String::from);
    if video_id.is_none() {
        video_id = top_nav
            .and_then(|n| n.get("watchEndpoint"))
            .and_then(|w| w.get("videoId"))
            .and_then(|x| x.as_str())
            .map(String::from);
    }
    if browse_id.is_none() {
        browse_id = col_runs
            .first()
            .and_then(|rs| rs.iter().find_map(|r| r.browse_id.clone()));
    }
    if browse_id.is_none() {
        browse_id = col_runs.iter().flat_map(|rs| rs.iter()).find_map(|r| {
            r.browse_id
                .as_deref()
                .filter(|b| b.starts_with("MPRE") || b.starts_with("VL"))
                .map(String::from)
        });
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

/// Parse the signed-in library browse (`FEmusic_library_corpus` / `get_library`).
/// Shelves are matched by title: "播放列表"/"Playlists" → playlists,
/// "点赞"/"Liked" → liked songs. Unknown shelves count as skipped. The input
/// is a sanitized/fixture response; personal values never reach logs.
pub fn parse_library(v: &Value) -> LibraryPage {
    let mut skipped = 0usize;
    let mut shelves = Vec::new();
    collect_by_key(v, "musicShelfRenderer", &mut shelves);
    let mut out = LibraryPage::default();
    for shelf in shelves {
        let title = flat_text(shelf.get("title").unwrap_or(&Value::Null));
        let lower = title.to_lowercase();
        let mut items = Vec::new();
        if let Some(arr) = shelf.get("contents").and_then(|c| c.as_array()) {
            for it in arr {
                if let Some(t) = parse_shelf_item(it, &mut skipped) {
                    items.push(t);
                }
            }
        }
        if items.is_empty() {
            skipped += 1;
            continue;
        }
        if lower.contains("播放列表") || lower.contains("playlist") {
            out.playlists = items;
        } else if lower.contains("点赞") || lower.contains("liked") {
            out.liked_songs = items;
        } else {
            // Unknown personal shelf (uploads / albums / artists): keep count.
            skipped += 1;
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
    let page_type = nav.and_then(first_page_type);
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
    })
}

fn parse_nav_button(item: &Value) -> Option<TrackItem> {
    let nb = item.get("musicNavigationButtonRenderer")?;
    let title = flat_text(nb.get("buttonText").unwrap_or(&Value::Null));
    if title.is_empty() {
        return None;
    }
    let browse_id = nb
        .get("clickCommand")
        .and_then(|c| c.get("browseEndpoint"))
        .and_then(|b| b.get("browseId"))
        .and_then(|x| x.as_str())
        .map(String::from);
    Some(TrackItem {
        browse_id,
        title,
        page_type: Some("MUSIC_PAGE_TYPE_MOOD_CATEGORY".to_string()),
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
                sections.push(HomeSection {
                    title: "分类".to_string(),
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
    parse_home_like(&home_tab_sections(v))
}

pub fn parse_explore(v: &Value) -> HomePage {
    parse_home_like(&home_tab_sections(v))
}

fn parse_home_like(contents: &[Value]) -> HomePage {
    let mut skipped = 0usize;
    let sections = parse_sections(contents, &mut skipped);
    HomePage {
        sections,
        skipped_renderers: skipped,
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
                let mut pts = Vec::new();
                collect_page_types(card, &mut pts);
                let browse_id = find_first_str(card, "browseId").map(String::from);
                let video_id = find_first_str(card, "videoId").map(String::from);
                let page_type = pts.into_iter().next();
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
