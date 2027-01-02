//! InnerTube WEB_REMIX client. All outbound traffic goes through `kordwin_proxy::Egress`.

use crate::error::ApiError;
use crate::models::{
    AlbumDetail, ArtistDetail, HomePage, LibraryPage, PlayerData, PlaylistDetail, SearchResults,
    TrackDetail,
};
use crate::parse;
use kordwin_proxy::Egress;
use serde_json::{json, Value};
use std::sync::Arc;

pub const WEB_REMIX_CLIENT_NAME: &str = "WEB_REMIX";
/// InnerTube numeric client id for WEB_REMIX (X-YouTube-Client-Name).
pub const WEB_REMIX_CLIENT_NAME_ID: &str = "67";
/// Fixed client version confirmed from the live bootstrap response (2026-12-19).
pub const WEB_REMIX_CLIENT_VERSION: &str = "1.20261213.16.00";
/// Public WEB_REMIX web key (not a secret); override via `ClientConfig::api_key`.
pub const WEB_REMIX_WEB_KEY: &str = "AIzaSyC9XL3ZjWddXya6X74dJoCTL-WEYFDNX30";
pub const DEFAULT_HL: &str = "zh-CN";
/// P7-F1b: legal YouTube Music Web library endpoints, verified against
/// ytmusicapi's LibraryMixin (master, 2026-12): playlists=`FEmusic_liked_playlists`,
/// liked songs=`FEmusic_liked_videos`, albums=`FEmusic_liked_albums`,
/// artists=`FEmusic_library_corpus_track_artists`, uploads=`FEmusic_library_privately_owned_tracks`.
/// The old single `FEmusic_library_corpus` browseId is rejected with HTTP 400.
pub const LIBRARY_SECTIONS: &[(&str, &str)] = &[
    ("playlists", "FEmusic_liked_playlists"),
    ("liked_songs", "FEmusic_liked_videos"),
    ("albums", "FEmusic_liked_albums"),
    ("artists", "FEmusic_library_corpus_track_artists"),
    ("songs", "FEmusic_library_privately_owned_tracks"),
];
/// Fallback landing/legacy ids probed only when every section request failed.
pub const LIBRARY_FALLBACK_BROWSE_IDS: &[&str] = &[
    "FEmusic_library_landing",
    "FEmusic_library_playlists",
    "FEmusic_library_corpus",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientConfig {
    pub api_key: String,
    pub client_version: String,
    pub hl: String,
    pub visitor_data: Option<String>,
    /// Optional InnerTube origin override (without trailing slash). `None`
    /// uses the production `https://music.youtube.com` origin; only test
    /// helpers point this at a loopback mock server.
    pub base_url: Option<String>,
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            api_key: WEB_REMIX_WEB_KEY.to_string(),
            client_version: WEB_REMIX_CLIENT_VERSION.to_string(),
            hl: DEFAULT_HL.to_string(),
            visitor_data: None,
            base_url: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LikeRating {
    Like,
    Dislike,
    Indifferent,
}

impl LikeRating {
    /// InnerTube WEB_REMIX like mutation endpoint (matches ytmusicapi `rate_song`).
    pub fn endpoint(self) -> &'static str {
        match self {
            LikeRating::Like => "like/like",
            LikeRating::Dislike => "like/dislike",
            LikeRating::Indifferent => "like/removelike",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchFilter {
    All,
    Songs,
    Albums,
    Artists,
    Playlists,
}

impl SearchFilter {
    /// InnerTube filter params (sent as `params` in the search body).
    pub fn params(self) -> Option<&'static str> {
        match self {
            SearchFilter::All => None,
            SearchFilter::Songs => Some("EgWKAQIIAWoMEA4QChADEAQQCAMDCCgD"),
            SearchFilter::Albums => Some("EgWKAQIYAWoMEA4QChADEAQQCAMDCCgD"),
            SearchFilter::Artists => Some("EgWKAQIgAWoMEA4QChADEAQQCAMDCCgD"),
            SearchFilter::Playlists => Some("EgWKAQIoAWoMEA4QChADEAQQCAMDCCgD"),
        }
    }
}

/// Signed-in session attached to the client. The cookie header is exported by
/// the app from `CookieJar` for `music.youtube.com`; values are never logged.
#[derive(Clone)]
pub struct Session {
    pub cookie_header: String,
    pub sapisid: String,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("cookie_header", &"<redacted>")
            .field("sapisid", &"<redacted>")
            .finish()
    }
}

#[derive(Clone)]
pub struct YtmClient {
    egress: Arc<Egress>,
    cfg: ClientConfig,
    session: Option<Session>,
}

impl YtmClient {
    pub fn new(egress: Arc<Egress>, cfg: ClientConfig) -> Self {
        Self {
            egress,
            cfg,
            session: None,
        }
    }

    /// Attach a signed-in session (cookie header + SAPISID for SAPISIDHASH).
    pub fn set_session(&mut self, session: Session) {
        self.session = Some(session);
    }

    /// Detach the session (anonymous mode).
    pub fn clear_session(&mut self) {
        self.session = None;
    }

    pub fn has_session(&self) -> bool {
        self.session.is_some()
    }

    /// Server-side validation of the attached session. Calls the signed-in
    /// `account/account_menu` endpoint and only reports `Ok(true)` when the
    /// response contains a real account object. 401/407 surface as `ApiError::Auth`; 403 as `ApiError::Http(403)`.
    /// Never logs cookie values or account identifiers.
    pub async fn validate_session(&self) -> Result<bool, ApiError> {
        if self.session.is_none() {
            return Ok(false);
        }
        let v = self.post("account/account_menu", json!({})).await?;
        Ok(account_menu_signed_in(&v))
    }

    pub fn config(&self) -> &ClientConfig {
        &self.cfg
    }

    pub fn visitor_data(&self) -> Option<&str> {
        self.cfg.visitor_data.as_deref()
    }

    fn context(&self) -> Value {
        let mut client = json!({
            "clientName": WEB_REMIX_CLIENT_NAME,
            "clientVersion": self.cfg.client_version,
            "hl": self.cfg.hl,
        });
        if let Some(v) = self.cfg.visitor_data.as_deref().filter(|s| !s.is_empty()) {
            client["visitorData"] = json!(v);
        }
        json!({
            "client": client,
            "user": { "lockedSafetyMode": false },
            "request": { "useSsl": true }
        })
    }

    fn origin_base(&self) -> &str {
        self.cfg
            .base_url
            .as_deref()
            .map(|s| s.trim_end_matches('/'))
            .filter(|s| !s.is_empty())
            .unwrap_or("https://music.youtube.com")
    }

    fn endpoint_url(&self, endpoint: &str) -> String {
        format!(
            "{}/youtubei/v1/{}?prettyPrint=false&key={}",
            self.origin_base(),
            endpoint,
            self.cfg.api_key
        )
    }

    async fn post(&self, endpoint: &str, mut body: Value) -> Result<Value, ApiError> {
        if let Some(map) = body.as_object_mut() {
            map.insert("context".to_string(), self.context());
        }
        let url = self.endpoint_url(endpoint);
        let mut headers: Vec<(&str, &str)> = vec![
            ("X-YouTube-Client-Name", WEB_REMIX_CLIENT_NAME_ID),
            ("X-YouTube-Client-Version", &self.cfg.client_version),
            ("Origin", "https://music.youtube.com"),
            ("Referer", "https://music.youtube.com/"),
        ];
        if let Some(v) = self.cfg.visitor_data.as_deref() {
            if !v.is_empty() {
                headers.push(("X-Goog-Visitor-Id", v));
            }
        }
        // Signed-in session: Cookie header + SAPISIDHASH (timestamp computed
        // per request). Values are never logged.
        let auth_value;
        let cookie_value;
        if let Some(sess) = &self.session {
            if let Some(h) = kordwin_ytm_auth::sapisidhash(&sess.sapisid) {
                auth_value = format!("SAPISIDHASH {}", h);
                headers.push(("Authorization", &auth_value));
                headers.push(("X-Goog-AuthUser", "0"));
            }
            cookie_value = sess.cookie_header.clone();
            headers.push(("Cookie", &cookie_value));
        }
        let (status, text) = self
            .egress
            .post_json(&url, &body, &headers)
            .await
            .map_err(|e| classify_transport_error(&format!("{e:#}")))?;
        map_http_status(status)?;
        parse_json_body(&text)
    }

    /// Fetch https://music.youtube.com/ HTML through Egress and extract `VISITOR_DATA`.
    /// Stored in `ClientConfig::visitor_data` for subsequent requests.
    /// Fallback (D21-6①): when the bootstrap HTML carries no VISITOR_DATA
    /// (e.g. datacenter egress IPs get a stripped page), a locally generated
    /// synthetic visitor id fills `context.client.visitorData` instead of
    /// failing the session — signed-in browse then no longer 400s on the
    /// missing field.
    pub async fn bootstrap_visitor(&mut self) -> Result<String, ApiError> {
        let (status, html) = self
            .egress
            .get_text(&format!("{}/", self.origin_base()))
            .await
            .map_err(|e| classify_transport_error(&format!("{e:#}")))?;
        if status == 401 || status == 407 {
            return Err(ApiError::Auth);
        }
        if !(200..300).contains(&status) {
            return Err(ApiError::Http(status));
        }
        let vis = visitor_or_fallback(extract_visitor_data(&html));
        log::info!(
            "visitor data source={} len={}",
            if extract_visitor_data(&html).is_some() {
                "bootstrap"
            } else {
                "local-fallback"
            },
            vis.len()
        );
        self.cfg.visitor_data = Some(vis.clone());
        Ok(vis)
    }

    pub async fn browse_home(&self) -> Result<HomePage, ApiError> {
        let v = self
            .post("browse", json!({ "browseId": "FEmusic_home" }))
            .await?;
        let page = parse::parse_home(&v);
        log::info!(
            "home loaded sections={} items={} skipped={}",
            page.sections.len(),
            page.total_items(),
            page.skipped_renderers
        );
        for sec in &page.sections {
            let with_cover = sec
                .items
                .iter()
                .filter(|i| !i.thumbnails.is_empty())
                .count();
            let collections = sec
                .items
                .iter()
                .filter(|i| {
                    let b = i.browse_id.as_deref().unwrap_or("");
                    let p = i.page_type.as_deref().unwrap_or("");
                    b.starts_with("MPRE")
                        || b.starts_with("VL")
                        || p.contains("ALBUM")
                        || p.contains("PLAYLIST")
                })
                .count();
            log::info!(
                "home section kind={:?} title_len={} items={} with_cover={} collections={}",
                sec.shelf_kind,
                sec.title.chars().count(),
                sec.items.len(),
                with_cover,
                collections
            );
        }
        Ok(page)
    }

    /// P9-R19: fetch the next home feed page via continuation token.
    pub async fn browse_home_continuation(&self, token: &str) -> Result<HomePage, ApiError> {
        let v = self
            .post("browse", json!({ "continuation": token }))
            .await?;
        let page = parse::parse_home(&v);
        log::info!(
            "home continuation loaded sections={} items={} skipped={}",
            page.sections.len(),
            page.total_items(),
            page.skipped_renderers
        );
        Ok(page)
    }

    pub async fn browse_explore(&self) -> Result<HomePage, ApiError> {
        let v = self
            .post("browse", json!({ "browseId": "FEmusic_explore" }))
            .await?;
        let page = parse::parse_explore(&v);
        log::info!(
            "explore loaded sections={} items={} skipped={}",
            page.sections.len(),
            page.total_items(),
            page.skipped_renderers
        );
        Ok(page)
    }

    /// Browse an explore category. `browse_id` is e.g. `FEmusic_moods_and_genres_
    /// category` (with `params` from the mood card), `FEmusic_charts`,
    /// `FEmusic_new_releases` or `FEmusic_moods_and_genres` (category grid).
    pub async fn explore_browse(
        &self,
        browse_id: &str,
        params: Option<&str>,
    ) -> Result<HomePage, ApiError> {
        let mut body = json!({ "browseId": browse_id });
        if let Some(p) = params.filter(|p| !p.is_empty()) {
            body["params"] = json!(p);
        }
        let v = self.post("browse", body).await?;
        let mut page = parse::parse_explore_browse(&v);
        let mut used = browse_id.to_string();
        // Real explore payload links the "New releases" tile to
        // FEmusic_new_releases; if that landing is empty, resolve its known
        // albums carousel id (`FEmusic_new_releases_albums`) from explore.
        if page.total_items() == 0 && browse_id == "FEmusic_new_releases" {
            log::info!("explore category browseId=FEmusic_new_releases empty -> fallback FEmusic_new_releases_albums");
            if let Ok(v2) = self
                .post(
                    "browse",
                    json!({ "browseId": "FEmusic_new_releases_albums" }),
                )
                .await
            {
                let p2 = parse::parse_explore_browse(&v2);
                if p2.total_items() > 0 {
                    page = p2;
                    used = "FEmusic_new_releases_albums".to_string();
                }
            }
        }
        log::info!(
            "explore category browseId={} used={} params={} sections={} items={} skipped={}",
            browse_id,
            used,
            params.is_some(),
            page.sections.len(),
            page.total_items(),
            page.skipped_renderers
        );
        Ok(page)
    }

    pub async fn search(&self, query: &str) -> Result<SearchResults, ApiError> {
        self.search_with(query, SearchFilter::All).await
    }

    pub async fn search_with(
        &self,
        query: &str,
        filter: SearchFilter,
    ) -> Result<SearchResults, ApiError> {
        let mut body = json!({ "query": query });
        if let Some(p) = filter.params() {
            body["params"] = json!(p);
        }
        let v = self.post("search", body).await?;
        let res = parse::parse_search(&v);
        let q = query
            .chars()
            .take(80)
            .collect::<String>()
            .replace('\n', " ");
        log::info!(
            "search query={} results={} albums={} artists={} songs={} playlists={} top={} skipped={}",
            q,
            res.total(),
            res.albums.len(),
            res.artists.len(),
            res.songs.len(),
            res.playlists.len(),
            res.top_result.is_some(),
            res.skipped_unknown
        );
        Ok(res)
    }

    pub async fn album(&self, browse_id: &str) -> Result<AlbumDetail, ApiError> {
        let v = self
            .post("browse", json!({ "browseId": browse_id }))
            .await?;
        Ok(parse::parse_album(&v, browse_id))
    }

    pub async fn playlist(&self, browse_id: &str) -> Result<PlaylistDetail, ApiError> {
        let v = self
            .post("browse", json!({ "browseId": browse_id }))
            .await?;
        Ok(parse::parse_playlist(&v, browse_id))
    }

    pub async fn artist(&self, browse_id: &str) -> Result<ArtistDetail, ApiError> {
        let v = self
            .post("browse", json!({ "browseId": browse_id }))
            .await?;
        Ok(parse::parse_artist(&v, browse_id))
    }

    /// Real like / unlike mutation. Requires a validated signed-in session;
    /// posts the standard InnerTube `like/like` or `like/removelike` endpoint
    /// with `{target:{videoId}}` and cookie + SAPISIDHASH (attached by `post`).
    /// No credentials or response body are logged.
    pub async fn rate_song(&self, video_id: &str, rating: LikeRating) -> Result<(), ApiError> {
        if self.session.is_none() {
            return Err(ApiError::Auth);
        }
        let vid = video_id.trim();
        if vid.is_empty() {
            return Err(ApiError::Parse("like: empty video id".into()));
        }
        let body = json!({ "target": { "videoId": vid } });
        let endpoint = rating.endpoint();
        match self.post(endpoint, body).await {
            Ok(_) => {
                log::info!(
                    "like_mutation endpoint={endpoint} video_len={} status=ok",
                    vid.len()
                );
                Ok(())
            }
            Err(e) => {
                log::warn!(
                    "like_mutation endpoint={endpoint} video_len={} status=failed error={}",
                    vid.len(),
                    e
                );
                Err(e)
            }
        }
    }

    /// Single-track detail metadata via the watch-next endpoint. Uses the
    /// signed-in session + visitorData context attached by `post` (same as
    /// every other browse request), never fetches stream URLs.
    pub async fn track(&self, video_id: &str) -> Result<TrackDetail, ApiError> {
        let mut body = self.context();
        body["videoId"] = json!(video_id);
        let v = self.post("next", body).await?;
        Ok(parse::parse_track_detail(&v, video_id))
    }

    /// Signed-in personal library: fetch the legal Web library sections
    /// (playlists, liked songs, albums, artists, uploads) and merge them into
    /// one `LibraryPage`. Logs each section's HTTP status/counts without
    /// response bodies or credentials. 401/407 surfaces as `ApiError::Auth`.
    /// Fallback landing/legacy browseIds are only probed if every section
    /// request failed, so one bad endpoint cannot blank the whole library.
    pub async fn library(&self) -> Result<LibraryPage, ApiError> {
        fn merge(into: &mut LibraryPage, part: LibraryPage) {
            into.playlists.extend(part.playlists);
            into.liked_songs.extend(part.liked_songs);
            into.albums.extend(part.albums);
            into.artists.extend(part.artists);
            into.songs.extend(part.songs);
            into.skipped_renderers += part.skipped_renderers;
            if into.continuation.is_none() {
                into.continuation = part.continuation;
            }
        }
        fn status_label(e: &ApiError) -> String {
            match e {
                ApiError::Http(code) => format!("status={code}"),
                ApiError::Network(_) => "status=network".to_string(),
                ApiError::Parse(_) => "status=parse".to_string(),
                ApiError::SessionExpired => "status=session_expired".to_string(),
                ApiError::Auth => "status=auth".to_string(),
            }
        }
        let mut merged = LibraryPage::default();
        let mut any_ok = false;
        let mut last_err: Option<ApiError> = None;
        for (section, bid) in LIBRARY_SECTIONS {
            match self.post("browse", json!({ "browseId": bid })).await {
                Ok(v) => {
                    any_ok = true;
                    let page = parse::parse_library_hint(&v, Some(section));
                    log::info!(
                        "library probe section={} browseId={} status=200 playlists={} covers={} liked={} albums={} artists={} songs={} skipped={} continuation={}",
                        section,
                        bid,
                        page.playlists.len(),
                        page.playlists
                            .iter()
                            .filter(|p| !p.thumbnails.is_empty())
                            .count(),
                        page.liked_songs.len(),
                        page.albums.len(),
                        page.artists.len(),
                        page.songs.len(),
                        page.skipped_renderers,
                        page.continuation.is_some()
                    );
                    merge(&mut merged, page);
                }
                Err(ApiError::Auth) => {
                    log::warn!(
                        "library probe section={} browseId={} status=auth auth=true",
                        section,
                        bid
                    );
                    return Err(ApiError::Auth);
                }
                Err(e) => {
                    log::warn!(
                        "library probe section={} browseId={} {} auth=false error={}",
                        section,
                        bid,
                        status_label(&e),
                        e
                    );
                    last_err = Some(e);
                }
            }
        }
        if any_ok {
            return Ok(merged);
        }
        for bid in LIBRARY_FALLBACK_BROWSE_IDS {
            match self.post("browse", json!({ "browseId": bid })).await {
                Ok(v) => {
                    let page = parse::parse_library(&v);
                    log::info!(
                        "library fallback probe browseId={} status=200 playlists={} liked={} albums={} artists={} songs={} skipped={} continuation={}",
                        bid,
                        page.playlists.len(),
                        page.liked_songs.len(),
                        page.albums.len(),
                        page.artists.len(),
                        page.songs.len(),
                        page.skipped_renderers,
                        page.continuation.is_some()
                    );
                    return Ok(page);
                }
                Err(ApiError::Auth) => {
                    log::warn!(
                        "library fallback probe browseId={} status=auth auth=true",
                        bid
                    );
                    return Err(ApiError::Auth);
                }
                Err(e) => {
                    log::warn!(
                        "library fallback probe browseId={} {} auth=false error={}",
                        bid,
                        status_label(&e),
                        e
                    );
                    last_err = Some(e);
                }
            }
        }
        Err(last_err.unwrap_or_else(|| {
            ApiError::Parse("library: no library section succeeded".to_string())
        }))
    }

    /// `player` request (P0 spike recipe, D13 table row C): session cookies +
    /// SAPISIDHASH (already attached by `post` when a session is set) +
    /// visitorData + `signatureTimestamp` (STS from youtube.com). Anonymous
    /// requests are allowed but typically return LOGIN_REQUIRED.
    pub async fn player(&self, video_id: &str) -> Result<PlayerData, ApiError> {
        let sts = self.fetch_sts().await.unwrap_or(None);
        let mut body = self.context();
        body["videoId"] = json!(video_id);
        let mut cpc = json!({ "html5Preference": "HTML5_PREF_WANTS" });
        if let Some(v) = sts {
            cpc["signatureTimestamp"] = json!(v);
        }
        body["playbackContext"] = json!({ "contentPlaybackContext": cpc });
        let v = self.post("player", body).await?;
        Ok(parse::parse_player(&v))
    }

    /// Lyrics via the `next` endpoint (lyrics tab) + `browse` (P3-G).
    /// Returns `Ok(None)` when the track has no lyrics entry (hide entry).
    pub async fn lyrics(&self, video_id: &str) -> Result<Option<crate::models::Lyrics>, ApiError> {
        let mut body = self.context();
        body["videoId"] = json!(video_id);
        let v = self.post("next", body).await?;
        let Some(browse_id) = parse::extract_lyrics_browse_id(&v) else {
            return Ok(None); // no lyrics tab for this track
        };
        let v2 = self
            .post("browse", json!({ "browseId": browse_id }))
            .await?;
        Ok(Some(parse::parse_lyrics(&v2)))
    }

    /// Fetch `"STS":<n>` from youtube.com (signatureTimestamp for `player`).
    async fn fetch_sts(&self) -> Result<Option<u64>, ApiError> {
        let (status, html) = self
            .egress
            .get_text("https://www.youtube.com/")
            .await
            .map_err(|e| classify_transport_error(&format!("{e:#}")))?;
        if !(200..300).contains(&status) {
            return Ok(None);
        }
        Ok(extract_sts(&html))
    }
}

// ---------- pure classification helpers (unit-testable without network) ----------

pub fn map_http_status(status: u16) -> Result<(), ApiError> {
    if status == 401 || status == 407 {
        return Err(ApiError::Auth);
    }
    if (200..300).contains(&status) {
        Ok(())
    } else {
        Err(ApiError::Http(status))
    }
}

pub fn classify_transport_error(message: &str) -> ApiError {
    ApiError::Network(message.to_string())
}

pub fn parse_json_body(text: &str) -> Result<Value, ApiError> {
    serde_json::from_str(text).map_err(|e| ApiError::Parse(e.to_string()))
}

/// Extract the `signatureTimestamp` (STS) from youtube.com bootstrap HTML.
pub fn extract_sts(html: &str) -> Option<u64> {
    let idx = html.find("\"STS\":")? + 6;
    let rest = &html[idx..];
    let digits: String = rest
        .chars()
        .skip_while(|c| c.is_whitespace())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

pub fn extract_visitor_data(html: &str) -> Option<String> {
    let needle = "\"VISITOR_DATA\":\"";
    let idx = html.find(needle)? + needle.len();
    let rest = &html[idx..];
    let end = rest.find('"')?;
    let v = &rest[..end];
    if v.is_empty() {
        None
    } else {
        Some(v.to_string())
    }
}

/// Locally generated synthetic `visitorData` (D21-6① fallback). Shape mirrors
/// YouTube's bootstrap value (base64-ish protobuf blob, URL-encoded padding)
/// so `context.client.visitorData` is structurally valid. Contains no personal
/// data — it is a per-process random identifier, not a credential.
pub fn generate_visitor_data() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x5eed_1234_5678_9abc);
    // Splitmix-style scramble to decorrelate same-instant spawns.
    let mut z = nanos.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    // 16 bytes → base64 (~22 chars) + URL-encoded padding, like the real value.
    let mut bytes = z.to_le_bytes().to_vec();
    bytes.extend_from_slice(&nanos.to_le_bytes());
    let b64 = {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut out = String::with_capacity(24);
        for chunk in bytes.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = *chunk.get(1).unwrap_or(&0) as u32;
            let b2 = *chunk.get(2).unwrap_or(&0) as u32;
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(TABLE[(n >> 18) as usize & 63] as char);
            out.push(TABLE[(n >> 12) as usize & 63] as char);
            if chunk.len() > 1 {
                out.push(TABLE[(n >> 6) as usize & 63] as char);
            }
            if chunk.len() > 2 {
                out.push(TABLE[n as usize & 63] as char);
            }
        }
        out
    };
    format!("Cgt{b64}%3D%3D")
}

/// D21-6① fallback selector: use the bootstrapped value when present,
/// otherwise the locally generated synthetic id (never empty).
pub fn visitor_or_fallback(extracted: Option<String>) -> String {
    extracted
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(generate_visitor_data)
}

/// Pure parser for the `account/account_menu` InnerTube response. Returns true
/// only when a non-empty account name/email/handle is present and the payload
/// does not carry an explicit login-required/unauthenticated error.
pub fn account_menu_signed_in(v: &Value) -> bool {
    fn has_error_marker(v: &Value) -> bool {
        match v {
            Value::String(s) => {
                let u = s.to_ascii_uppercase();
                u == "LOGIN_REQUIRED" || u == "UNAUTHENTICATED" || u == "SIGN_IN_REQUIRED"
            }
            Value::Array(a) => a.iter().any(has_error_marker),
            Value::Object(o) => o.values().any(has_error_marker),
            _ => false,
        }
    }
    fn non_empty_text(v: &Value) -> bool {
        match v {
            Value::String(s) => !s.trim().is_empty(),
            Value::Array(a) => a.iter().any(non_empty_text),
            Value::Object(o) => ["simpleText", "content", "text", "runs"]
                .iter()
                .any(|k| o.get(*k).map(non_empty_text).unwrap_or(false)),
            _ => false,
        }
    }
    fn find_account(v: &Value) -> bool {
        match v {
            Value::Object(o) => {
                for key in ["accountName", "email", "channelHandle"] {
                    if o.get(key).map(non_empty_text).unwrap_or(false) {
                        return true;
                    }
                }
                o.values().any(find_account)
            }
            Value::Array(a) => a.iter().any(find_account),
            _ => false,
        }
    }
    if has_error_marker(v) {
        return false;
    }
    find_account(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_key_and_version_are_centralized_constants() {
        assert_eq!(WEB_REMIX_CLIENT_NAME, "WEB_REMIX");
        assert_eq!(WEB_REMIX_CLIENT_NAME_ID, "67");
        assert_eq!(WEB_REMIX_CLIENT_VERSION, "1.20261213.16.00");
        assert_eq!(WEB_REMIX_WEB_KEY, "AIzaSyC9XL3ZjWddXya6X74dJoCTL-WEYFDNX30");
        let cfg = ClientConfig::default();
        assert_eq!(cfg.hl, "zh-CN");
        assert!(cfg.visitor_data.is_none());
        assert_eq!(cfg.api_key, WEB_REMIX_WEB_KEY);
        // Config override is possible for the public web key.
        let custom = ClientConfig {
            api_key: "custom-key".into(),
            ..Default::default()
        };
        assert_eq!(custom.api_key, "custom-key");
    }

    #[test]
    fn extracts_visitor_data_from_bootstrap_html() {
        let html = r#"<script>window.ytcfg={"VISITOR_DATA":"CgtTOKEN123","X":1}</script>"#;
        assert_eq!(extract_visitor_data(html).as_deref(), Some("CgtTOKEN123"));
        assert_eq!(extract_visitor_data("no visitor here"), None);
        assert_eq!(extract_visitor_data(r#""VISITOR_DATA":"""#), None);
    }

    #[test]
    fn extracts_sts_from_youtube_html() {
        let html = r#"window.ytcfg = {"STS": 20261, "x": 1}"#;
        assert_eq!(extract_sts(html), Some(20261));
        assert_eq!(extract_sts("no sts here"), None);
        assert_eq!(extract_sts("\"STS\":\"\""), None);
    }

    #[test]
    fn visitor_fallback_covers_missing_bootstrap_value() {
        // Bootstrapped value wins.
        assert_eq!(
            visitor_or_fallback(Some("CgtRealValue%3D".into())),
            "CgtRealValue%3D"
        );
        // Missing / blank bootstrap → local synthetic (non-empty, prefixed).
        let fb = visitor_or_fallback(None);
        assert!(fb.starts_with("Cgt") && fb.len() > 20, "shape: {fb}");
        let fb_blank = visitor_or_fallback(Some("   ".into()));
        assert!(fb_blank.starts_with("Cgt") && fb_blank.len() > 20);
        // Two fallbacks differ (per-process randomness).
        assert_ne!(generate_visitor_data(), generate_visitor_data());
        println!("VISITOR_FALLBACK shape_ok len={}", fb.len());
    }

    #[test]
    fn library_sections_use_verified_web_browse_ids() {
        let ids: Vec<&str> = LIBRARY_SECTIONS.iter().map(|(_, id)| *id).collect();
        for want in [
            "FEmusic_liked_playlists",
            "FEmusic_liked_videos",
            "FEmusic_liked_albums",
            "FEmusic_library_corpus_track_artists",
            "FEmusic_library_privately_owned_tracks",
        ] {
            assert!(
                ids.contains(&want),
                "missing section browseId {want}: {ids:?}"
            );
        }
        assert!(
            !ids.contains(&"FEmusic_library_corpus"),
            "legacy 400 id must not be primary"
        );
        assert!(LIBRARY_FALLBACK_BROWSE_IDS.contains(&"FEmusic_library_corpus"));
    }

    #[test]
    fn search_filter_params_are_present_for_categories() {
        assert!(SearchFilter::All.params().is_none());
        for f in [
            SearchFilter::Songs,
            SearchFilter::Albums,
            SearchFilter::Artists,
            SearchFilter::Playlists,
        ] {
            assert!(!f.params().unwrap().is_empty());
        }
    }
    #[test]
    fn account_menu_validation_accepts_real_account_and_rejects_errors() {
        let ok = serde_json::json!({
            "response": { "accountMenu": { "accountName": "Test User", "channelHandle": "@test" } }
        });
        assert!(account_menu_signed_in(&ok));
        let nested = serde_json::json!({ "response": { "a": [{ "email": "a@example.invalid" }] } });
        assert!(account_menu_signed_in(&nested));
        // Real web_remix shape: accountName is a runs object, not a bare string.
        let runs_obj = json!({
            "header": {
                "activeAccountHeaderRenderer": {
                    "accountName": {"runs": [{"text": "Demo User"}]},
                    "channelHandle": {"runs": [{"text": "@demo"}]}
                }
            }
        });
        assert!(account_menu_signed_in(&runs_obj));
        let empty_runs = json!({
            "header": {"activeAccountHeaderRenderer": {"accountName": {"runs": [{"text": ""}]}}}
        });
        assert!(!account_menu_signed_in(&empty_runs));
        let logged_out = serde_json::json!({ "response": { "actions": [] } });
        assert!(!account_menu_signed_in(&logged_out));
        let login_required = serde_json::json!({
            "response": { "accountName": "LooksLikeName", "errors": [{ "reason": "LOGIN_REQUIRED" }] }
        });
        assert!(!account_menu_signed_in(&login_required));
        let empty_name = serde_json::json!({ "response": { "accountName": "   " } });
        assert!(!account_menu_signed_in(&empty_name));
    }
}
