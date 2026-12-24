//! `kordwin-ytm-auth` — P2-G account layer.
//!
//! Cookie jar + cross-platform encrypted cookie store + SAPISIDHASH auth
//! header + session state machine. The heavy `wry` login window is behind the
//! `login-window` feature so the default workspace gate stays lean.
//!
//! Secret hygiene (D18): no cookie/SAPISID value is ever logged, persisted in
//! plaintext on Windows, or serialized into reports.

pub mod auth;
pub mod cookie;
pub mod store;

pub use auth::{sapisidhash, sapisidhash_at, AuthHeader, SessionState, YTM_ORIGIN};
pub use cookie::{has_complete_youtube_auth, Cookie, CookieJar};
pub use store::{default_store, CookieStore, LinuxCookieStore};

#[cfg(windows)]
pub use store::WindowsDpapiStore;

#[cfg(feature = "login-window")]
pub mod login_window;
