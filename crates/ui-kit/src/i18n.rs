use pearl_core::state::{NetworkState, NetworkStatus, StatusReason};

/// All user-visible static strings (zh-CN table; P1-B/G).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    AppTitle,
    NavHome,
    NavExplore,
    NavLibrary,
    NavSearch,
    NavSettings,
    SearchPlaceholder,
    PlaybackPlaceholder,
    SidebarExpand,
    SidebarCollapse,
    PageHomeTitle,
    PageHomeBody,
    PageExploreTitle,
    PageExploreBody,
    PageLibraryTitle,
    PageLibraryBody,
    PageSearchTitle,
    PageSearchBody,
    SettingsTitle,
    SettingsTabAccount,
    SettingsTabPlayback,
    SettingsTabAppearance,
    SettingsTabNetwork,
    SettingsTabAbout,
    SettingsPlaceholder,
    SettingsNetworkPlaceholder,
    StatusLocal,
    StatusProbing,
    StatusOnline,
    StatusDegraded,
    TipNotProbed,
    TipProbing,
    TipConnected,
    TipAllProbesFailed,
    TipPartialFailure,
    TipProbeSkipped,
    TipEgressChanged,
    StoreErrorBanner,
    SecondInstanceExit,
}

/// Translate a key. Table is exhaustive so no key can fall through silently.
pub fn t(key: Key) -> &'static str {
    match key {
        Key::AppTitle => "Pearl",
        Key::NavHome => "首页",
        Key::NavExplore => "探索",
        Key::NavLibrary => "曲库",
        Key::NavSearch => "搜索",
        Key::NavSettings => "设置",
        Key::SearchPlaceholder => "搜索歌曲、艺人或专辑（Ctrl+K）",
        Key::PlaybackPlaceholder => "未在播放 · 播放条占位",
        Key::SidebarExpand => "展开侧栏",
        Key::SidebarCollapse => "收起侧栏",
        Key::PageHomeTitle => "首页",
        Key::PageHomeBody => "首页内容将在后续版本接入。",
        Key::PageExploreTitle => "探索",
        Key::PageExploreBody => "探索内容将在后续版本接入。",
        Key::PageLibraryTitle => "曲库",
        Key::PageLibraryBody => "曲库内容将在后续版本接入。",
        Key::PageSearchTitle => "搜索",
        Key::PageSearchBody => "搜索内容将在后续版本接入。",
        Key::SettingsTitle => "设置",
        Key::SettingsTabAccount => "账号",
        Key::SettingsTabPlayback => "播放",
        Key::SettingsTabAppearance => "外观",
        Key::SettingsTabNetwork => "网络与代理",
        Key::SettingsTabAbout => "关于",
        Key::SettingsPlaceholder => "该设置项将在后续版本提供。",
        Key::SettingsNetworkPlaceholder => "网络与代理设置页将在下一轮接入。",
        Key::StatusLocal => "本地",
        Key::StatusProbing => "探测中",
        Key::StatusOnline => "在线",
        Key::StatusDegraded => "离线",
        Key::TipNotProbed => "尚未进行网络探测，当前仅使用本地功能。",
        Key::TipProbing => "正在测试网络连通性…",
        Key::TipConnected => "网络连接正常。",
        Key::TipAllProbesFailed => "所有探测均失败：请检查网络或代理设置。",
        Key::TipPartialFailure => "部分服务不可达：功能可能受限。",
        Key::TipProbeSkipped => "已跳过探测。",
        Key::TipEgressChanged => "出口 IP 已变化，正在重新探测并清理缓存。",
        Key::StoreErrorBanner => "配置目录不可写：本次修改不会保存。请检查数据目录权限。",
        Key::SecondInstanceExit => "Pearl 已在运行，本次启动自动退出。",
    }
}

pub fn status_label(status: NetworkStatus) -> &'static str {
    match status {
        NetworkStatus::Local => t(Key::StatusLocal),
        NetworkStatus::Probing => t(Key::StatusProbing),
        NetworkStatus::Online => t(Key::StatusOnline),
        NetworkStatus::Degraded => t(Key::StatusDegraded),
    }
}

pub fn status_tip(reason: StatusReason) -> &'static str {
    match reason {
        StatusReason::NotProbed => t(Key::TipNotProbed),
        StatusReason::Probing => t(Key::TipProbing),
        StatusReason::Connected => t(Key::TipConnected),
        StatusReason::AllProbesFailed => t(Key::TipAllProbesFailed),
        StatusReason::PartialFailure => t(Key::TipPartialFailure),
        StatusReason::ProbeSkipped => t(Key::TipProbeSkipped),
        StatusReason::EgressChanged => t(Key::TipEgressChanged),
    }
}

pub fn state_tip(state: &NetworkState) -> String {
    let tip = status_tip(state.reason);
    match &state.egress_ip {
        Some(ip) if !ip.is_empty() => format!("{tip} 出口 IP：{ip}"),
        _ => tip.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_has_non_empty_zh_text() {
        // Force the match to be exhaustive by listing all variants here.
        let keys = [
            Key::AppTitle,
            Key::NavHome,
            Key::NavExplore,
            Key::NavLibrary,
            Key::NavSearch,
            Key::NavSettings,
            Key::SearchPlaceholder,
            Key::PlaybackPlaceholder,
            Key::SidebarExpand,
            Key::SidebarCollapse,
            Key::PageHomeTitle,
            Key::PageHomeBody,
            Key::PageExploreTitle,
            Key::PageExploreBody,
            Key::PageLibraryTitle,
            Key::PageLibraryBody,
            Key::PageSearchTitle,
            Key::PageSearchBody,
            Key::SettingsTitle,
            Key::SettingsTabAccount,
            Key::SettingsTabPlayback,
            Key::SettingsTabAppearance,
            Key::SettingsTabNetwork,
            Key::SettingsTabAbout,
            Key::SettingsPlaceholder,
            Key::SettingsNetworkPlaceholder,
            Key::StatusLocal,
            Key::StatusProbing,
            Key::StatusOnline,
            Key::StatusDegraded,
            Key::TipNotProbed,
            Key::TipProbing,
            Key::TipConnected,
            Key::TipAllProbesFailed,
            Key::TipPartialFailure,
            Key::TipProbeSkipped,
            Key::TipEgressChanged,
            Key::StoreErrorBanner,
            Key::SecondInstanceExit,
        ];
        for k in keys {
            assert!(!t(k).trim().is_empty(), "empty i18n for {k:?}");
        }
        assert_eq!(t(Key::NavSettings), "设置");
    }

    #[test]
    fn status_labels_are_chinese() {
        assert_eq!(status_label(NetworkStatus::Local), "本地");
        assert_eq!(status_label(NetworkStatus::Online), "在线");
        assert_eq!(status_label(NetworkStatus::Degraded), "离线");
        let st = NetworkState::online(Some("203.0.113.1".into()));
        assert!(state_tip(&st).contains("203.0.113.1"));
    }
}
