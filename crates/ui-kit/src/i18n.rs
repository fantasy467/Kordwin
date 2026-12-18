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
    PageExploreTitle,
    PageExploreBody,
    PageLibraryTitle,
    PageLibraryBody,
    PageSearchTitle,
    PageSearchBody,
    HomeEmptyCache,
    WelcomeTitle,
    WelcomeBody,
    WelcomeRetry,
    WelcomeSetProxy,
    WelcomeBrowseCache,
    SettingsTitle,
    SettingsTabAccount,
    SettingsTabPlayback,
    SettingsTabAppearance,
    SettingsTabNetwork,
    SettingsTabAbout,
    SettingsPlaceholder,
    ModeDirect,
    ModeSystem,
    ModeManual,
    ManualKindSocks5,
    ManualKindHttp,
    ManualKindHttps,
    FieldAddress,
    FieldPort,
    FieldUsername,
    FieldPassword,
    AuthToggle,
    SavedCredHint,
    BtnSaveApply,
    BtnRetest,
    BtnCopyDiag,
    CopiedHint,
    SaveOk,
    SaveFailedPrefix,
    StatusLinePrefix,
    LocalWaiting,
    ProbingEllipsis,
    ExitIpPrefix,
    DiagTitle,
    DiagEmpty,
    DiagOk,
    DiagFail,
    DiagReasonPrefix,
    DiagSuggestPrefix,
    RulesTitle,
    RulesDefaultNote,
    RulePatternHint,
    RuleAdd,
    RuleDirect,
    RuleProxy,
    RuleDelete,
    DirectRuleRisk,
    NetworkBottomNote,
    ErrAddressRequired,
    ErrPortInvalid,
    ErrUsernameRequired,
    ErrSaveFailed,
    ErrNoStore,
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
        Key::PageExploreTitle => "探索",
        Key::PageExploreBody => "探索内容将在后续版本接入。",
        Key::PageLibraryTitle => "曲库",
        Key::PageLibraryBody => "曲库内容将在后续版本接入。",
        Key::PageSearchTitle => "搜索",
        Key::PageSearchBody => "搜索内容将在后续版本接入。",
        Key::HomeEmptyCache => "暂无缓存",
        Key::WelcomeTitle => "欢迎使用 Pearl",
        Key::WelcomeBody => {
            "当前处于离线或首次启动状态，尚无缓存内容。你可以重试连接、先设置代理，或先看看缓存。"
        }
        Key::WelcomeRetry => "重试连接",
        Key::WelcomeSetProxy => "设置代理",
        Key::WelcomeBrowseCache => "先看看缓存",
        Key::SettingsTitle => "设置",
        Key::SettingsTabAccount => "账号",
        Key::SettingsTabPlayback => "播放",
        Key::SettingsTabAppearance => "外观",
        Key::SettingsTabNetwork => "网络与代理",
        Key::SettingsTabAbout => "关于",
        Key::SettingsPlaceholder => "后续版本：该设置项尚未提供。",
        Key::ModeDirect => "直连",
        Key::ModeSystem => "跟随系统",
        Key::ModeManual => "手动",
        Key::ManualKindSocks5 => "SOCKS5",
        Key::ManualKindHttp => "HTTP",
        Key::ManualKindHttps => "HTTPS",
        Key::FieldAddress => "地址",
        Key::FieldPort => "端口",
        Key::FieldUsername => "用户名",
        Key::FieldPassword => "密码",
        Key::AuthToggle => "需要认证",
        Key::SavedCredHint => "已存入凭据管理器（不回显密码）",
        Key::BtnSaveApply => "保存并应用",
        Key::BtnRetest => "重新测试",
        Key::BtnCopyDiag => "复制诊断",
        Key::CopiedHint => "已复制",
        Key::SaveOk => "已保存并应用",
        Key::SaveFailedPrefix => "保存失败：",
        Key::StatusLinePrefix => "状态：",
        Key::LocalWaiting => "离线 · 等待网络",
        Key::ProbingEllipsis => "探测中…",
        Key::ExitIpPrefix => "出口 IP：",
        Key::DiagTitle => "诊断结果",
        Key::DiagEmpty => "尚未运行诊断。",
        Key::DiagOk => "正常",
        Key::DiagFail => "失败",
        Key::DiagReasonPrefix => "原因：",
        Key::DiagSuggestPrefix => "建议：",
        Key::RulesTitle => "分流规则",
        Key::RulesDefaultNote => "默认：全部走代理",
        Key::RulePatternHint => "如 *.example.com",
        Key::RuleAdd => "添加规则",
        Key::RuleDirect => "直连",
        Key::RuleProxy => "代理",
        Key::RuleDelete => "删除",
        Key::DirectRuleRisk => "IP 不一致风险：存在直连规则，切换代理后可能「能浏览、不能播」。",
        Key::NetworkBottomNote => "保存后立即生效，无需重启；断网时也可修改，网络恢复后自动应用。",
        Key::ErrAddressRequired => "请填写代理地址",
        Key::ErrPortInvalid => "端口必须在 1–65535 之间",
        Key::ErrUsernameRequired => "开启认证时必须填写用户名",
        Key::ErrSaveFailed => "保存失败：数据目录不可写或代理客户端构建失败",
        Key::ErrNoStore => "配置目录不可写，无法保存",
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
    fn key_texts_are_non_empty() {
        // Smoke-check a representative spread of keys including all new P1-G strings.
        let keys = [
            Key::NavSettings,
            Key::WelcomeTitle,
            Key::WelcomeRetry,
            Key::WelcomeSetProxy,
            Key::WelcomeBrowseCache,
            Key::HomeEmptyCache,
            Key::ModeManual,
            Key::FieldAddress,
            Key::SavedCredHint,
            Key::BtnSaveApply,
            Key::DirectRuleRisk,
            Key::NetworkBottomNote,
            Key::ErrAddressRequired,
            Key::ErrPortInvalid,
            Key::ErrUsernameRequired,
        ];
        for k in keys {
            assert!(!t(k).trim().is_empty(), "empty i18n for {k:?}");
        }
        assert!(t(Key::DirectRuleRisk).contains("IP 不一致风险"));
        assert!(t(Key::WelcomeTitle).contains("欢迎"));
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
