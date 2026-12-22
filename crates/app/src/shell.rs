use kordwin_ui_kit::i18n::Key;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    Account,
    Playback,
    Appearance,
    Network,
    About,
}

impl SettingsTab {
    pub const ALL: [SettingsTab; 5] = [
        SettingsTab::Account,
        SettingsTab::Playback,
        SettingsTab::Appearance,
        SettingsTab::Network,
        SettingsTab::About,
    ];

    pub fn label_key(self) -> Key {
        match self {
            SettingsTab::Account => Key::SettingsTabAccount,
            SettingsTab::Playback => Key::SettingsTabPlayback,
            SettingsTab::Appearance => Key::SettingsTabAppearance,
            SettingsTab::Network => Key::SettingsTabNetwork,
            SettingsTab::About => Key::SettingsTabAbout,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetailKind {
    Album,
    Playlist,
    Artist,
    Track,
}

impl DetailKind {
    pub fn as_str(self) -> &'static str {
        match self {
            DetailKind::Album => "album",
            DetailKind::Playlist => "playlist",
            DetailKind::Artist => "artist",
            DetailKind::Track => "track",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Route {
    #[default]
    Home,
    Explore,
    Library,
    Search,
    Settings(SettingsTab),
    Detail(DetailKind, String),
    /// Minimal now-playing page (P3-C): cover / title / artists / progress.
    NowPlaying,
}

impl Route {
    pub fn nav_label_key(&self) -> Key {
        match self {
            Route::Home => Key::NavHome,
            Route::Explore => Key::NavExplore,
            Route::Library => Key::NavLibrary,
            Route::Search => Key::NavSearch,
            Route::Settings(_) => Key::NavSettings,
            Route::Detail(..) => Key::PageDetailTitle,
            Route::NowPlaying => Key::PageNowPlayingTitle,
        }
    }
}

/// Pure route/history model behind the P1 shell (unit-testable without a window).
/// P7-F1b: routing kind for a browse item — browseId prefix wins over the
/// pageType hint (nested artist chips used to misclassify `MPREb_…` albums as
/// artists). `FEmusic_*` mood/genre browse ids are explore categories, never
/// playlist details (returns None).
pub fn detail_kind_for_browse(browse_id: &str, page_type: Option<&str>) -> Option<DetailKind> {
    if browse_id.starts_with("FEmusic_") {
        return None;
    }
    if browse_id.starts_with("MPRE") {
        return Some(DetailKind::Album);
    }
    if browse_id.starts_with("VL") {
        return Some(DetailKind::Playlist);
    }
    if browse_id.starts_with("UC") {
        return Some(DetailKind::Artist);
    }
    match page_type {
        Some(p) if p.contains("ALBUM") => Some(DetailKind::Album),
        Some(p) if p.contains("ARTIST") || p.contains("USER_CHANNEL") => Some(DetailKind::Artist),
        Some(p) if p.contains("PLAYLIST") => Some(DetailKind::Playlist),
        Some(p) if p.contains("MOOD") => None,
        _ => Some(DetailKind::Playlist),
    }
}

#[derive(Clone, Debug)]
pub struct ShellState {
    route: Route,
    back_stack: Vec<Route>,
    forward_stack: Vec<Route>,
    pub search_focus_pending: bool,
    pub sidebar_collapsed: bool,
}

impl Default for ShellState {
    fn default() -> Self {
        Self {
            route: Route::Home,
            back_stack: Vec::new(),
            forward_stack: Vec::new(),
            search_focus_pending: false,
            sidebar_collapsed: false,
        }
    }
}

impl ShellState {
    pub fn route(&self) -> Route {
        self.route.clone()
    }

    pub fn navigate(&mut self, route: Route) {
        if route == self.route {
            return;
        }
        self.back_stack.push(self.route.clone());
        self.forward_stack.clear();
        self.route = route;
    }

    pub fn back(&mut self) -> bool {
        if let Some(prev) = self.back_stack.pop() {
            self.forward_stack.push(self.route.clone());
            self.route = prev;
            true
        } else {
            false
        }
    }

    pub fn forward(&mut self) -> bool {
        if let Some(next) = self.forward_stack.pop() {
            self.back_stack.push(self.route.clone());
            self.route = next;
            true
        } else {
            false
        }
    }

    pub fn on_ctrl_k(&mut self) {
        if self.route != Route::Search {
            self.navigate(Route::Search);
        }
        self.search_focus_pending = true;
    }

    pub fn on_ctrl_comma(&mut self) {
        self.navigate(Route::Settings(SettingsTab::Account));
    }

    pub fn on_status_capsule_click(&mut self) {
        self.navigate(Route::Settings(SettingsTab::Network));
    }

    pub fn take_search_focus(&mut self) -> bool {
        let v = self.search_focus_pending;
        self.search_focus_pending = false;
        v
    }

    pub fn toggle_sidebar(&mut self) {
        self.sidebar_collapsed = !self.sidebar_collapsed;
    }

    #[cfg(test)]
    pub fn back_depth(&self) -> usize {
        self.back_stack.len()
    }

    #[cfg(test)]
    pub fn forward_depth(&self) -> usize {
        self.forward_stack.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigate_back_forward_history() {
        let mut s = ShellState::default();
        assert_eq!(s.route(), Route::Home);
        s.navigate(Route::Explore);
        s.navigate(Route::Library);
        assert_eq!(s.route(), Route::Library);
        assert!(s.back());
        assert_eq!(s.route(), Route::Explore);
        assert!(s.back());
        assert_eq!(s.route(), Route::Home);
        assert!(!s.back());
        assert!(s.forward());
        assert_eq!(s.route(), Route::Explore);
        assert!(s.forward());
        assert_eq!(s.route(), Route::Library);
        assert!(!s.forward());
        // New navigation clears forward stack.
        s.navigate(Route::Search);
        assert_eq!(s.forward_depth(), 0);
        assert_eq!(s.back_depth(), 3);
    }

    #[test]
    fn same_route_is_noop() {
        let mut s = ShellState::default();
        s.navigate(Route::Home);
        assert_eq!(s.back_depth(), 0);
    }

    #[test]
    fn ctrl_k_and_ctrl_comma_and_capsule() {
        let mut s = ShellState::default();
        s.on_ctrl_k();
        assert_eq!(s.route(), Route::Search);
        assert!(s.take_search_focus());
        assert!(!s.take_search_focus());
        s.on_ctrl_k();
        assert_eq!(s.route(), Route::Search);
        assert_eq!(s.back_depth(), 1);
        s.on_status_capsule_click();
        assert_eq!(s.route(), Route::Settings(SettingsTab::Network));
        s.on_ctrl_comma();
        assert_eq!(s.route(), Route::Settings(SettingsTab::Account));
    }

    #[test]
    fn detail_kind_uses_browse_id_prefix_before_page_type() {
        // H3M-style album card that also embeds an artist chip.
        assert_eq!(
            detail_kind_for_browse("MPREb_MPU6eis6IlG", Some("MUSIC_PAGE_TYPE_ARTIST")),
            Some(DetailKind::Album)
        );
        assert_eq!(
            detail_kind_for_browse("MPREb_uDrJoRLmr6j", Some("MUSIC_PAGE_TYPE_ARTIST")),
            Some(DetailKind::Album)
        );
        assert_eq!(
            detail_kind_for_browse("VLPL_test", Some("MUSIC_PAGE_TYPE_ARTIST")),
            Some(DetailKind::Playlist)
        );
        assert_eq!(
            detail_kind_for_browse("UC12345", Some("MUSIC_PAGE_TYPE_ALBUM")),
            Some(DetailKind::Artist)
        );
        // Explore mood/genre category must not open playlist detail.
        assert_eq!(
            detail_kind_for_browse("FEmusic_moods_and_genres", Some("MUSIC_PAGE_TYPE_PLAYLIST")),
            None
        );
        // Fallback to page_type when prefix is unknown.
        assert_eq!(
            detail_kind_for_browse("MPLYt_abc", Some("MUSIC_PAGE_TYPE_ALBUM")),
            Some(DetailKind::Album)
        );
        assert_eq!(
            detail_kind_for_browse("MPLYt_abc", Some("MUSIC_PAGE_TYPE_MOOD_CATEGORY")),
            None
        );
    }

    #[test]
    fn settings_tabs_all_have_labels() {
        for tab in SettingsTab::ALL {
            assert!(!kordwin_ui_kit::t(tab.label_key()).is_empty());
        }
    }
    #[test]
    fn h3m_search_album_result_routes_to_album_detail() {
        const SEARCH_H3M: &str = include_str!("../../ytm-api/tests/fixtures/search_h3m.json");
        let raw: serde_json::Value = serde_json::from_str(SEARCH_H3M).unwrap();
        let res = ytm_api::parse::parse_search(&raw);
        let top = res.top_result.as_ref().expect("H3M top result");
        assert_eq!(
            top.browse_id.as_deref(),
            Some("MPREb_MPU6eis6IlG"),
            "top result must carry the album browseId"
        );
        assert_eq!(
            detail_kind_for_browse(top.browse_id.as_deref().unwrap(), top.page_type.as_deref()),
            Some(DetailKind::Album),
            "clicking the H3M top result must open the Album layout"
        );
        let album = res
            .albums
            .iter()
            .find(|a| a.browse_id.as_deref() == Some("MPREb_MPU6eis6IlG"))
            .expect("H3M album bucket");
        assert_eq!(
            detail_kind_for_browse(
                album.browse_id.as_deref().unwrap(),
                album.page_type.as_deref()
            ),
            Some(DetailKind::Album)
        );
        println!("H3M_SEARCH_ROUTE top=album albums=1 click=Album PASS");
    }
}
