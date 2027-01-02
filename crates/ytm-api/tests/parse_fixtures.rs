use serde_json::{json, Value};
use ytm_api::client::{
    classify_transport_error, map_http_status, parse_json_body, SearchFilter,
    WEB_REMIX_CLIENT_VERSION, WEB_REMIX_WEB_KEY,
};
use ytm_api::parse::*;
use ytm_api::sanitize::{sanitize_value, sensitive_marker_counts};
use ytm_api::ApiError;
use ytm_api::ShelfKind;

const HOME: &str = include_str!("fixtures/home.json");
const EXPLORE: &str = include_str!("fixtures/explore.json");
const SEARCH: &str = include_str!("fixtures/search.json");
const ALBUM: &str = include_str!("fixtures/album.json");
const PLAYLIST: &str = include_str!("fixtures/playlist.json");
const ARTIST: &str = include_str!("fixtures/artist.json");
const LIBRARY: &str = include_str!("fixtures/library.json");
const LIBRARY_LANDING: &str = include_str!("fixtures/library_landing.json");

fn v(s: &str) -> Value {
    serde_json::from_str(s).unwrap()
}

#[test]
fn home_has_sections_titles_and_20_items() {
    let page = parse_home(&v(HOME));
    assert!(page.sections.len() >= 2, "sections={}", page.sections.len());
    assert!(page
        .sections
        .iter()
        .any(|s| s.title == "Merry Christmas🎄" || s.title == "Today's hits"));
    assert!(page.sections.iter().all(|s| !s.title.is_empty()));
    assert!(page.total_items() >= 20, "items={}", page.total_items());
    assert!(
        page.skipped_renderers >= 1,
        "tastebuilder shelf must be counted as skipped"
    );
    assert_eq!(page.sections[0].shelf_kind, ShelfKind::Carousel);
    println!(
        "HOME sections={} titles={:?} items={} skipped={}",
        page.sections.len(),
        page.sections
            .iter()
            .map(|s| s.title.as_str())
            .collect::<Vec<_>>(),
        page.total_items(),
        page.skipped_renderers
    );
}

#[test]
fn home_items_have_title_thumbnail_browse_id() {
    let page = parse_home(&v(HOME));
    let items: Vec<_> = page.sections.iter().flat_map(|s| s.items.iter()).collect();
    for it in &items {
        assert!(!it.title.is_empty());
        assert!(
            !it.thumbnails.is_empty(),
            "item {} missing thumbnail",
            it.title
        );
        assert!(
            it.browse_id.is_some() || it.video_id.is_some(),
            "item {} missing browse_id/video_id",
            it.title
        );
        assert!(
            it.page_type.is_some(),
            "item {} missing page_type",
            it.title
        );
    }
    let playlist_items = items
        .iter()
        .filter(|i| i.page_type.as_deref() == Some("MUSIC_PAGE_TYPE_PLAYLIST"))
        .count();
    assert!(playlist_items >= 10, "playlist_items={playlist_items}");
    println!(
        "HOME items_complete={}/{} playlist_page_type={}",
        items.len(),
        items.len(),
        playlist_items
    );
}

#[test]
fn search_buckets_cover_every_category() {
    let res = parse_search(&v(SEARCH));
    assert!(res.top_result.is_some());
    assert_eq!(res.top_result.as_ref().unwrap().title, "周杰倫");
    assert!(!res.songs.is_empty());
    assert!(!res.videos.is_empty());
    assert!(!res.albums.is_empty());
    assert!(!res.artists.is_empty());
    assert!(!res.playlists.is_empty());
    assert_eq!(res.total(), 29);
    println!(
        "SEARCH total={} songs={} videos={} albums={} artists={} playlists={} top={}",
        res.total(),
        res.songs.len(),
        res.videos.len(),
        res.albums.len(),
        res.artists.len(),
        res.playlists.len(),
        res.top_result
            .as_ref()
            .map(|t| t.title.as_str())
            .unwrap_or("")
    );
}

#[test]
fn search_song_fields_are_complete() {
    let res = parse_search(&v(SEARCH));
    let song = res
        .songs
        .iter()
        .find(|s| s.title == "稻香")
        .expect("稻香 in songs");
    assert_eq!(song.video_id.as_deref(), Some("l6a5D6yxqEU"));
    assert_eq!(song.duration_secs, Some(3 * 60 + 44));
    assert!(!song.thumbnails.is_empty());
    assert_eq!(song.plays_text.as_deref(), Some("播放次数：1.3亿"));
    let core = res
        .songs
        .iter()
        .filter(|s| !s.title.is_empty() && s.video_id.is_some() && !s.thumbnails.is_empty())
        .count();
    let with_dur = res
        .songs
        .iter()
        .filter(|s| s.duration_secs.is_some())
        .count();
    let with_artists = res.songs.iter().filter(|s| !s.artists.is_empty()).count();
    assert_eq!(
        core,
        res.songs.len(),
        "songs={:?}",
        res.songs
            .iter()
            .map(|s| (
                &s.title,
                s.video_id.is_some(),
                s.duration_secs,
                s.thumbnails.len()
            ))
            .collect::<Vec<_>>()
    );
    assert!(with_dur >= 3, "with_dur={with_dur}");
    println!(
        "SEARCH songs_core_complete={}/{} duration={}/{} artists={}/{} sample_duration={:?} plays={:?}",
        core, res.songs.len(), with_dur, res.songs.len(), with_artists, res.songs.len(), song.duration_secs, song.plays_text
    );
}

#[test]
fn search_album_artist_playlist_fields() {
    let res = parse_search(&v(SEARCH));
    let alb = res.albums.first().expect("album item");
    assert!(!alb.title.is_empty());
    let art = res.artists.first().expect("artist item");
    assert!(!art.title.is_empty());
    let pl = res.playlists.first().expect("playlist item");
    assert!(!pl.title.is_empty());
    assert!(pl.browse_id.as_deref().unwrap_or("").starts_with("VL"));
    println!(
        "SEARCH sample album={:?} artist={:?} playlist={:?}",
        res.albums[0].title, res.artists[0].title, res.playlists[0].title
    );
}

#[test]
fn album_detail_tracks_header_and_fallback_fields() {
    let a = parse_album(&v(ALBUM), "MPREb_uCGLYKfIZNj");
    assert_eq!(a.title, "魔杰座");
    assert_eq!(a.artist, "周杰倫");
    assert!(!a.thumbnails.is_empty());
    assert_eq!(a.tracks.len(), 11);
    assert_eq!(a.track_count, 11);
    let t0 = &a.tracks[0];
    assert_eq!(t0.title, "龍戰騎士");
    assert_eq!(t0.duration_secs, Some(4 * 60 + 32));
    assert!(t0.video_id.is_some());
    assert_eq!(
        t0.artists,
        vec!["周杰倫".to_string()],
        "album artist fallback"
    );
    assert_eq!(t0.album.as_deref(), Some("魔杰座"));
    assert!(!t0.thumbnails.is_empty(), "cover fallback thumbnail");
    let complete = a
        .tracks
        .iter()
        .filter(|t| {
            !t.title.is_empty()
                && t.video_id.is_some()
                && t.duration_secs.is_some()
                && !t.thumbnails.is_empty()
        })
        .count();
    assert_eq!(complete, 11);
    println!(
        "ALBUM title={} artist={} tracks={} complete={}/11 first_dur={:?}",
        a.title,
        a.artist,
        a.tracks.len(),
        complete,
        t0.duration_secs
    );
}

#[test]
fn playlist_detail_63_tracks_with_artists_and_durations() {
    let p = parse_playlist(
        &v(PLAYLIST),
        "VLRDCLAK5uy_nbK9qSkqYZvtMXH1fLCMmC1yn8HEm0W90",
    );
    assert_eq!(p.title, "J-Hits!");
    assert!(!p.thumbnails.is_empty());
    assert_eq!(p.tracks.len(), 63);
    assert_eq!(p.track_count, 63);
    assert!(p.description.is_some());
    let with_artist = p.tracks.iter().filter(|t| !t.artists.is_empty()).count();
    let with_dur = p
        .tracks
        .iter()
        .filter(|t| t.duration_secs.is_some())
        .count();
    let with_vid = p.tracks.iter().filter(|t| t.video_id.is_some()).count();
    assert!(with_artist >= 60, "artists={with_artist}");
    assert_eq!(with_dur, 63);
    assert_eq!(with_vid, 63);
    println!(
        "PLAYLIST title={} tracks={} artists={} durations={} videos={} desc_len={:?}",
        p.title,
        p.tracks.len(),
        with_artist,
        with_dur,
        with_vid,
        p.description.as_ref().map(|d| d.len())
    );
}

#[test]
fn artist_detail_top_songs_and_carousels() {
    let a = parse_artist(&v(ARTIST), "UCL2MDNdwEtV6aYUgNjFQGZA");
    assert_eq!(a.name, "周杰倫");
    assert!(!a.thumbnails.is_empty());
    assert_eq!(a.top_songs.len(), 5);
    assert_eq!(a.albums.len(), 10);
    assert_eq!(a.singles.len(), 10);
    assert_eq!(a.playlists.len(), 6);
    assert!(a.related.len() >= 10);
    assert!(a.skipped_renderers >= 1);
    let top = &a.top_songs[0];
    assert!(!top.title.is_empty());
    assert!(top.video_id.is_some());
    println!(
        "ARTIST name={} top_songs={} albums={} singles={} playlists={} related={} skipped={}",
        a.name,
        a.top_songs.len(),
        a.albums.len(),
        a.singles.len(),
        a.playlists.len(),
        a.related.len(),
        a.skipped_renderers
    );
}

#[test]
fn explore_has_grid_and_carousels() {
    let e = parse_explore(&v(EXPLORE));
    assert!(
        e.sections.len() >= 4,
        "explore sections={}",
        e.sections.len()
    );
    assert_eq!(e.sections[0].shelf_kind, ShelfKind::Grid);
    assert!(e.sections[0].items.len() >= 3);
    assert!(e.sections[0]
        .items
        .iter()
        .all(|i| !i.title.is_empty() && i.browse_id.is_some()));
    let nav_items: usize = e
        .sections
        .iter()
        .flat_map(|s| s.items.iter())
        .filter(|i| i.page_type.as_deref() == Some("MUSIC_PAGE_TYPE_MOOD_CATEGORY"))
        .count();
    assert!(nav_items >= 3, "nav/mood items={nav_items}");
    assert!(e.total_items() >= 50);
    println!(
        "EXPLORE sections={} grid={} total_items={} mood_buttons={}",
        e.sections.len(),
        e.sections[0].items.len(),
        e.total_items(),
        nav_items
    );
}

#[test]
fn library_fixture_parses_playlists_and_liked() {
    let page = parse_library(&v(LIBRARY));
    assert_eq!(
        page.playlists.len(),
        3,
        "playlists={}",
        page.playlists.len()
    );
    assert_eq!(
        page.liked_songs.len(),
        5,
        "liked={}",
        page.liked_songs.len()
    );
    assert_eq!(page.total(), 8);
    // All structural fields present, none personal.
    for pl in &page.playlists {
        assert!(!pl.title.is_empty());
        assert!(pl.browse_id.as_deref().unwrap_or("").starts_with("VLMOCK"));
    }
    for s in &page.liked_songs {
        assert!(!s.title.is_empty());
        assert!(s.duration_secs.is_some(), "liked row must carry duration");
    }
    // The uploads shelf is neither playlist nor liked: counted as skipped.
    assert_eq!(
        page.skipped_renderers, 1,
        "skipped={}",
        page.skipped_renderers
    );
    println!(
        "LIBRARY playlists={} liked={} skipped={}",
        page.playlists.len(),
        page.liked_songs.len(),
        page.skipped_renderers
    );
}

#[test]
fn unknown_renderers_are_skipped_and_counted() {
    let contents = vec![
        json!({"musicTastebuilderShelfRenderer": {"title": {"simpleText": "x"}}}),
        json!({"musicUnknownFutureRenderer": {}}),
        json!({"musicCarouselShelfRenderer": {
            "header": {"musicCarouselShelfBasicHeaderRenderer": {"title": {"simpleText": "混入未知"}}},
            "contents": [{"musicUnknownItemRenderer": {}}, {"musicTwoRowItemRenderer": {
                "title": {"simpleText": "已知卡"},
                "subtitle": {"simpleText": "A、B"},
                "navigationEndpoint": {"browseEndpoint": {"browseId": "VL123"}},
                "thumbnailRenderer": {"musicThumbnailRenderer": {"thumbnail": {"thumbnails": [{"url": "https://x.example/t.jpg", "width": 1, "height": 1}]}}}
            }}]
        }}),
    ];
    let mut skipped = 0usize;
    let sections = parse_sections(&contents, &mut skipped);
    assert_eq!(skipped, 3, "2 unknown sections + 1 unknown item");
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0].items.len(), 1);
    assert_eq!(sections[0].items[0].title, "已知卡");
    assert_eq!(sections[0].items[0].browse_id.as_deref(), Some("VL123"));
    println!(
        "UNKNOWN skipped={skipped} kept_items={}",
        sections[0].items.len()
    );
}

#[test]
fn error_classification_timeout_auth_403_parse() {
    // timeout / transport error -> Network
    let t = classify_transport_error("operation timed out after 8000 ms");
    assert!(matches!(t, ApiError::Network(ref m) if m.contains("timed out")));
    // 401 -> Auth
    assert_eq!(map_http_status(401), Err(ApiError::Auth));
    assert_eq!(map_http_status(407), Err(ApiError::Auth));
    assert_eq!(map_http_status(200), Ok(()));
    // 403 -> Http(403)
    assert_eq!(map_http_status(403), Err(ApiError::Http(403)));
    assert_eq!(map_http_status(500), Err(ApiError::Http(500)));
    // bad JSON -> Parse
    let p = parse_json_body("{\"contents\": [not valid").unwrap_err();
    assert!(matches!(p, ApiError::Parse(_)), "got {p:?}");
    // SessionExpired exists in taxonomy and has Chinese display text
    assert!(ApiError::SessionExpired.to_string().contains("登录已过期"));
    println!(
        "ERRORS timeout=Network auth=Auth 403=Http(403) bad_json=Parse session={}",
        ApiError::SessionExpired
    );
}

#[test]
fn track_item_helpers_best_thumbnail_and_subtitle() {
    let res = parse_search(&v(SEARCH));
    let song = &res.songs[0];
    let best = song.best_thumbnail().unwrap();
    assert!(!best.url.is_empty());
    assert!(best.width.unwrap_or(0) >= 60);
    let item = ytm_api::TrackItem {
        title: "t".into(),
        artists: vec!["A".into(), "B".into()],
        album: Some("Alb".into()),
        ..Default::default()
    };
    assert_eq!(item.subtitle_text(), "A、B");
    let item2 = ytm_api::TrackItem {
        subtitle: Some("sub".into()),
        ..item
    };
    assert_eq!(item2.subtitle_text(), "sub");
}

#[test]
fn sanitizer_removes_security_and_personal_fields() {
    let mut raw = json!({
        "set-cookie": "SID=abc",
        "Authorization": "SAPISIDHASH 1_x",
        "x-goog-visitor-id": "CgtTOKEN",
        "visitorData": "CgtTOKEN",
        "nested": {
            "clickTrackingParams": "CPwCEPiRBRgA",
            "transactionId": "txn-123",
            "continuation": "4qmFsgJ...",
            "menu": {"menuRenderer": {}},
            "feedbackEndpoint": {"feedbackToken": "secret"},
            "email": "user@gmail.com",
            "avatar": {"thumbnails": []},
            "channelHandle": "@someone",
            "text": "hello @handle from SAPISID leak",
            "thumb": "https://yt3.googleusercontent.com/abc=s192",
            "kept": "正常标题"
        }
    });
    let st = sanitize_value(&mut raw);
    let s = serde_json::to_string(&raw).unwrap();
    for bad in [
        "set-cookie",
        "Authorization",
        "x-goog",
        "feedbackEndpoint",
        "gmail",
        "channelHandle",
        "SAPISID",
        "yt3.googleusercontent.com",
        "\"avatar\"",
    ] {
        assert!(!s.contains(bad), "sanitizer left {bad}: {s}");
    }
    assert!(!s.contains("CgtTOKEN"));
    assert!(!s.contains("CPwCEPiRBRgA"));
    assert!(s.contains("REDACTED_TOKEN"));
    assert!(s.contains("正常标题"));
    assert!(st.tokens_redacted >= 4);
    assert!(st.keys_removed >= 4);
    println!(
        "SANITIZE tokens={} keys={} urls={} strings={}",
        st.tokens_redacted, st.keys_removed, st.urls_scrubbed, st.strings_scrubbed
    );
}

#[test]
fn fixtures_have_zero_sensitive_markers_and_redacted_tokens() {
    for (name, text) in [
        ("home", HOME),
        ("explore", EXPLORE),
        ("search", SEARCH),
        ("album", ALBUM),
        ("playlist", PLAYLIST),
        ("artist", ARTIST),
    ] {
        let markers = sensitive_marker_counts(text);
        assert!(
            markers.is_empty(),
            "{name} still has sensitive markers: {markers:?}"
        );
        assert!(
            text.contains("REDACTED_TOKEN"),
            "{name} missing REDACTED_TOKEN"
        );
        assert!(
            text.len() < 400_000,
            "{name} fixture unexpectedly large: {}",
            text.len()
        );
    }
}

#[test]
fn client_constants_are_wired() {
    assert_eq!(WEB_REMIX_CLIENT_VERSION, "1.20261213.16.00");
    assert_eq!(WEB_REMIX_WEB_KEY.len(), 39);
    assert!(SearchFilter::Albums.params().is_some());
}

#[test]
fn player_parse_ranks_audio_formats_and_playability() {
    let v = json!({
        "playabilityStatus": {"status": "OK", "reason": ""},
        "streamingData": {
            "expiresInSeconds": "21540",
            "adaptiveFormats": [
                {"itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "bitrate": 160000, "url": "https://example.test/opus"},
                {"itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "bitrate": 129000, "signatureCipher": "s=abc&sp=sig&url=https%3A%2F%2Fexample.test%2Faac"},
                {"itag": 137, "mimeType": "video/mp4", "bitrate": 2000000, "url": "https://example.test/video"}
            ]
        }
    });
    let p = parse_player(&v);
    assert_eq!(p.playability, "OK");
    assert_eq!(p.expires_secs, Some(21540));
    // Video-only format filtered out.
    assert_eq!(p.audio_formats.len(), 2);
    // itag 140 ranks first despite lower bitrate.
    assert_eq!(p.audio_formats[0].itag, 140);
    assert!(p.audio_formats[0].url.is_none());
    assert!(p.audio_formats[0].signature_cipher.is_some());
    assert!(p.audio_formats[1].itag == 251 && p.audio_formats[1].url.is_some());
    // Best() returns the top candidate.
    assert_eq!(p.best().unwrap().itag, 140);
    println!(
        "PLAYER playability=OK formats={} top_itag={}",
        p.audio_formats.len(),
        p.audio_formats[0].itag
    );
}

#[test]
fn player_parse_login_required_surface() {
    let v = json!({
        "playabilityStatus": {"status": "LOGIN_REQUIRED", "reason": "请先登录以播放此视频"}
    });
    let p = parse_player(&v);
    assert_eq!(p.playability, "LOGIN_REQUIRED");
    assert!(p.reason.contains("登录"));
    assert!(p.audio_formats.is_empty());
    println!("PLAYER LOGIN_REQUIRED reason={}", p.reason);
}

#[test]
fn lyrics_parse_three_states() {
    // 1) Normal: MPLYt browse with description runs.
    let v = json!({
        "contents": [{
            "sectionListRenderer": {"contents": [{
                "musicLyricsBrowseRenderer": {
                    "description": {"runs": [{"text": "晴天\n故事的小黄花\n从出生那年就飘着"}]}
                }
            }]}
        }]
    });
    let l = parse_lyrics(&v);
    assert!(l.text.contains("晴天"));
    assert!(l.text.contains("小黄花"));
    // 2) Empty lyrics: renderer exists with no description.
    let empty = json!({"contents": []});
    let l2 = parse_lyrics(&empty);
    assert!(l2.is_empty());
    // 3) browseId extraction: MPLYt* found among other endpoints.
    let next = json!({
        "contents": {"singleColumnMusicBasicSimilarInfoRenderer": {
            "buttons": [{"buttonRenderer": {"navigationEndpoint": {"browseEndpoint": {"browseId": "VLOther"}}}}]
        }},
        "tabs": [{"tabRenderer": {"content": {"musicDescriptionShelfRenderer": {
            "footer": {"runs": [{"navigationEndpoint": {"browseEndpoint": {"browseId": "MPLYt1234"}}}]}
        }}}}]
    });
    assert_eq!(
        extract_lyrics_browse_id(&next).as_deref(),
        Some("MPLYt1234")
    );
    // No lyrics tab → None (hide entry).
    assert_eq!(extract_lyrics_browse_id(&json!({"tabs": []})), None);
    println!("LYRICS states=3 parse=PASS");
}

#[test]
fn track_detail_parses_next_panel_and_player_fallback() {
    use ytm_api::parse::parse_track_detail;
    let next = serde_json::json!({
        "contents": {
            "singleColumnMusicWatchNextResultsRenderer": {
                "tabbedRenderer": { "watchNextTabbedResultsRenderer": { "tabs": [{
                    "tabRenderer": { "content": { "musicQueueRenderer": { "content": {
                        "playlistPanelRenderer": { "contents": [
                            {"playlistPanelVideoRenderer": {
                                "videoId": "other",
                                "title": {"runs": [{"text": "别的歌"}]}
                            }},
                            {"playlistPanelVideoRenderer": {
                                "videoId": "vid_track_1",
                                "title": {"runs": [{"text": "单曲详情测试"}]},
                                "longBylineText": {"runs": [{"text": "测试歌手"}]},
                                "lengthText": {"runs": [{"text": "3:05"}]},
                                "thumbnail": {"thumbnails": [{"url": "https://example.invalid/a.jpg", "width": 544, "height": 544}]}
                            }}
                        ]}
                    }}}}
                }]}}
            }
        }
    });
    let t = parse_track_detail(&next, "vid_track_1");
    assert_eq!(t.video_id, "vid_track_1");
    assert_eq!(t.title, "单曲详情测试");
    assert_eq!(t.artists, "测试歌手");
    assert_eq!(t.duration_secs, Some(185));
    assert!(!t.thumbnails.is_empty());

    let player = serde_json::json!({
        "videoDetails": {
            "videoId": "vid_track_2",
            "title": "Player 元数据",
            "author": "歌手 B",
            "lengthSeconds": "201",
            "thumbnail": {"thumbnails": [{"url": "https://example.invalid/b.jpg"}]}
        }
    });
    let t2 = parse_track_detail(&player, "vid_track_2");
    assert_eq!(t2.title, "Player 元数据");
    assert_eq!(t2.artists, "歌手 B");
    assert_eq!(t2.duration_secs, Some(201));

    let empty = parse_track_detail(&serde_json::json!({}), "vid_empty");
    assert_eq!(empty.video_id, "vid_empty");
    assert!(empty.title.is_empty());
    println!(
        "TRACK_DETAIL title={} artist={} dur={:?} fallback_title={} PASS",
        t.title, t.artists, t.duration_secs, t2.title
    );
}

#[test]
fn library_landing_fixture_parses_sections_and_continuation() {
    let page = parse_library(&v(LIBRARY_LANDING));
    assert_eq!(
        page.playlists.len(),
        2,
        "playlists={}",
        page.playlists.len()
    );
    assert_eq!(page.albums.len(), 2, "albums={}", page.albums.len());
    assert_eq!(page.artists.len(), 1, "artists={}", page.artists.len());
    assert_eq!(page.songs.len(), 2, "songs={}", page.songs.len());
    assert_eq!(page.continuation.as_deref(), Some("CONT_LANDING_1"));
    assert!(page
        .albums
        .iter()
        .any(|a| a.browse_id.as_deref() == Some("MPREb_MPU6eis6IlG")));
    assert!(page
        .albums
        .iter()
        .all(|a| a.page_type.as_deref() == Some("MUSIC_PAGE_TYPE_ALBUM")));
    assert!(page.playlists.iter().all(|p| p
        .browse_id
        .as_deref()
        .unwrap_or("")
        .starts_with("VLMOCK_LANDING")));
    println!(
        "LIBRARY_LANDING playlists={} albums={} artists={} songs={} continuation={}",
        page.playlists.len(),
        page.albums.len(),
        page.artists.len(),
        page.songs.len(),
        page.continuation.is_some()
    );
}

fn h3m_album_card() -> Value {
    // Album card (MPREb_…) whose subtitle embeds an artist chip with
    // MUSIC_PAGE_TYPE_ARTIST — previously collect_page_types picked the chip.
    json!({
        "flexColumns": [
            {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{
                "text": "H3M",
                "navigationEndpoint": {"browseEndpoint": {
                    "browseId": "MPREb_MPU6eis6IlG",
                    "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {
                        "pageType": "MUSIC_PAGE_TYPE_ALBUM"
                    }}
                }}
            }]}}},
            {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [
                {"text": "专辑"},
                {"text": " • "},
                {"text": "歌手", "navigationEndpoint": {"browseEndpoint": {
                    "browseId": "UCMOCK_H3M_ARTIST",
                    "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {
                        "pageType": "MUSIC_PAGE_TYPE_ARTIST"
                    }}
                }}},
                {"text": " • "},
                {"text": "2024"}
            ]}}}
        ],
        "navigationEndpoint": {"browseEndpoint": {
            "browseId": "MPREb_MPU6eis6IlG",
            "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {
                "pageType": "MUSIC_PAGE_TYPE_ALBUM"
            }}
        }}
    })
}

#[test]
fn h3m_album_card_ignores_nested_artist_chip() {
    let item = parse_responsive_item(&h3m_album_card(), &[]).expect("album card parses");
    assert_eq!(item.title, "H3M");
    assert_eq!(item.browse_id.as_deref(), Some("MPREb_MPU6eis6IlG"));
    assert_eq!(item.page_type.as_deref(), Some("MUSIC_PAGE_TYPE_ALBUM"));
    assert!(item.video_id.is_none());
    // Through parse_search the card must land in albums, never artists.
    let search = json!({
        "contents": {"tabbedSearchResultsRenderer": {"tabs": [{"tabRenderer": {
            "content": {"sectionListRenderer": {"contents": [{"itemSectionRenderer": {
                "contents": [{"musicResponsiveListItemRenderer": h3m_album_card()}]
            }}]}}
        }}]}}
    });
    let res = parse_search(&search);
    assert_eq!(
        res.albums.len(),
        1,
        "albums={} artists={}",
        res.albums.len(),
        res.artists.len()
    );
    assert_eq!(res.artists.len(), 0);
    assert_eq!(
        res.albums[0].browse_id.as_deref(),
        Some("MPREb_MPU6eis6IlG")
    );
    println!("H3M_CARD kind=album browse_id=MPREb_MPU6eis6IlG albums=1 artists=0 PASS");
}

const LIBRARY_PLAYLISTS: &str = include_str!("fixtures/library_playlists.json");
const EXPLORE_MOODS: &str = include_str!("fixtures/explore_moods.json");
const EXPLORE_MOOD_CONTENT: &str = include_str!("fixtures/explore_mood_content.json");
const EXPLORE_CHARTS: &str = include_str!("fixtures/explore_charts.json");
const EXPLORE_NEW_RELEASES: &str = include_str!("fixtures/explore_new_releases.json");
const SEARCH_H3M: &str = include_str!("fixtures/search_h3m.json");

#[test]
fn library_playlists_have_cover_urls_even_with_empty_overlay_list() {
    let page = ytm_api::parse::parse_library_hint(&v(LIBRARY_PLAYLISTS), Some("playlists"));
    assert_eq!(
        page.playlists.len(),
        2,
        "playlists={}",
        page.playlists.len()
    );
    assert!(
        page.playlists.iter().all(|p| !p.thumbnails.is_empty()),
        "every library playlist card must carry a cover URL"
    );
    assert_eq!(
        page.playlists[0].thumbnails[0].url,
        "https://lh3.googleusercontent.com/liked=w226-h226-l90-rj"
    );
    assert!(page.playlists[0]
        .browse_id
        .as_deref()
        .unwrap()
        .starts_with("VL"));
    let with_cover = page
        .playlists
        .iter()
        .filter(|p| !p.thumbnails.is_empty())
        .count();
    println!(
        "LIBRARY_COVERS playlists={} with_cover={} PASS",
        page.playlists.len(),
        with_cover
    );
}

#[test]
fn explore_mood_categories_parse_params_and_titles() {
    let page = ytm_api::parse::parse_explore_browse(&v(EXPLORE_MOODS));
    assert_eq!(page.sections.len(), 1);
    assert_eq!(page.sections[0].title, "流派");
    assert_eq!(page.sections[0].items.len(), 5);
    assert!(page.sections[0]
        .items
        .iter()
        .all(|i| i.icon.as_deref() == Some("STICKER_EMOTICON")));
    assert!(page.sections[0]
        .items
        .iter()
        .any(|i| i.title == "1980s" && i.params.is_some()));
    let chill = &page.sections[0].items[0];
    assert_eq!(chill.title, "Chill");
    assert_eq!(
        chill.browse_id.as_deref(),
        Some("FEmusic_moods_and_genres_category")
    );
    assert_eq!(chill.params.as_deref(), Some("ggMPOg1uXzVuc0dnZlhpV3Ba"));
    assert_eq!(chill.icon.as_deref(), Some("STICKER_EMOTICON"));
    println!(
        "MOOD_CATEGORIES sections={} items={} first={} params={} PASS",
        page.sections.len(),
        page.sections[0].items.len(),
        chill.title,
        chill.params.is_some()
    );
}

#[test]
fn explore_mood_content_parses_playlist_cards() {
    let page = ytm_api::parse::parse_explore_browse(&v(EXPLORE_MOOD_CONTENT));
    assert_eq!(page.sections.len(), 1);
    assert_eq!(page.sections[0].title, "Chill");
    let item = &page.sections[0].items[0];
    assert_eq!(item.browse_id.as_deref(), Some("VLPLchillmix"));
    assert!(!item.thumbnails.is_empty());
    println!(
        "MOOD_CONTENT sections={} items={} playlist={} thumbnails={} PASS",
        page.sections.len(),
        page.total_items(),
        item.browse_id.as_deref().unwrap_or(""),
        item.thumbnails.len()
    );
}

#[test]
fn explore_charts_and_new_releases_parse_real_shapes() {
    let charts = ytm_api::parse::parse_explore_browse(&v(EXPLORE_CHARTS));
    let chart_items: Vec<_> = charts
        .sections
        .iter()
        .flat_map(|s| s.items.iter())
        .collect();
    assert!(
        chart_items
            .iter()
            .any(|i| i.browse_id.as_deref() == Some("VLPLchart_top")),
        "chart playlist missing"
    );
    assert!(
        chart_items
            .iter()
            .any(|i| i.browse_id.as_deref() == Some("UCchartartist")),
        "chart artist missing"
    );
    let releases = ytm_api::parse::parse_explore_browse(&v(EXPLORE_NEW_RELEASES));
    let album = releases
        .sections
        .iter()
        .flat_map(|s| s.items.iter())
        .find(|i| i.browse_id.as_deref() == Some("MPREb_newalbum"))
        .expect("new release album");
    assert_eq!(album.page_type.as_deref(), Some("MUSIC_PAGE_TYPE_ALBUM"));
    assert!(!album.thumbnails.is_empty());
    println!(
        "EXPLORE_CATEGORIES charts_sections={} charts_items={} releases_sections={} releases_items={} PASS",
        charts.sections.len(),
        charts.total_items(),
        releases.sections.len(),
        releases.total_items()
    );
}

#[test]
fn search_h3m_returns_clickable_album_result() {
    let res = parse_search(&v(SEARCH_H3M));
    let top = res.top_result.as_ref().expect("top result");
    assert_eq!(top.title, "H3M");
    assert_eq!(top.browse_id.as_deref(), Some("MPREb_MPU6eis6IlG"));
    assert_eq!(top.page_type.as_deref(), Some("MUSIC_PAGE_TYPE_ALBUM"));
    assert!(!top.thumbnails.is_empty());
    let album = res
        .albums
        .iter()
        .find(|a| a.browse_id.as_deref() == Some("MPREb_MPU6eis6IlG"))
        .expect("H3M album bucket");
    assert_eq!(album.page_type.as_deref(), Some("MUSIC_PAGE_TYPE_ALBUM"));
    assert_eq!(res.artists.len(), 0);
    // The album detail fixture still parses its 11-track layout (album route target).
    let detail = parse_album(&v(ALBUM), "MPREb_uCGLYKfIZNj");
    assert_eq!(detail.tracks.len(), 11);
    println!(
        "SEARCH_H3M top={} albums={} artists={} album_id={} album_tracks_fixture={} PASS",
        top.title,
        res.albums.len(),
        res.artists.len(),
        album.browse_id.as_deref().unwrap_or(""),
        detail.tracks.len()
    );
}
