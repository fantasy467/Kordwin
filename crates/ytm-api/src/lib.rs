//! YouTube Music InnerTube client for Kordwin (P2-A): anonymous WEB_REMIX context,
//! browse/search/album/playlist/artist parsing into stable models, and fixture sanitizer.

pub mod client;
pub mod error;
pub mod image_cache;
pub mod models;
pub mod parse;
pub mod sanitize;

pub use client::{
    ClientConfig, LikeRating, SearchFilter, YtmClient, DEFAULT_HL, WEB_REMIX_CLIENT_NAME,
    WEB_REMIX_CLIENT_NAME_ID, WEB_REMIX_CLIENT_VERSION, WEB_REMIX_WEB_KEY,
};
pub use error::ApiError;
pub use models::{
    AlbumDetail, ArtistDetail, AudioFormat, HomePage, HomeSection, LibraryPage, Lyrics, PlayerData,
    PlaylistDetail, SearchResults, ShelfKind, Thumbnail, TrackDetail, TrackItem,
};
