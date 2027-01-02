use std::fmt;

/// Errors returned by the InnerTube client (P2-A).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiError {
    /// Transport/DNS/timeout/egress failure (no HTTP status received).
    Network(String),
    /// Non-2xx HTTP status other than 401/407.
    Http(u16),
    /// 401/407 or explicit login-required response.
    Auth,
    /// Malformed JSON or unexpected response shape.
    Parse(String),
    /// Login session expired (used from R3; kept in the stable error taxonomy).
    SessionExpired,
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ApiError::Network(msg) => write!(f, "网络请求失败：{msg}"),
            ApiError::Http(code) => write!(f, "服务返回 HTTP {code}"),
            ApiError::Auth => write!(f, "需要登录或凭据失效"),
            ApiError::Parse(msg) => write!(f, "响应解析失败：{msg}"),
            ApiError::SessionExpired => write!(f, "登录已过期，请重新登录"),
        }
    }
}

impl std::error::Error for ApiError {}

/// User-facing Chinese explanation + next-step suggestion for an API error.
pub fn explain_error(err: &ApiError) -> (String, String) {
    match err {
        ApiError::Network(msg) => (
            format!("无法连接 YouTube Music（{msg}）。"),
            "检查网络或在「设置·网络与代理」里重新测试代理；也可以先看缓存。".to_string(),
        ),
        ApiError::Http(code) => (
            format!("服务返回 HTTP {code}：连接已建立但被拒绝。"),
            "稍后重试；若只在当前网络出现，尝试切换代理节点或连接方式。".to_string(),
        ),
        ApiError::Auth => (
            "需要登录或登录状态无效（HTTP 401/407）。".to_string(),
            "下一轮将提供登录入口；当前可继续查看已缓存内容。".to_string(),
        ),
        ApiError::Parse(msg) => (
            format!("响应内容无法解析：{msg}"),
            "可能是服务端结构更新；请稍后重试或更新 Kordwin。".to_string(),
        ),
        ApiError::SessionExpired => (
            "登录已过期。".to_string(),
            "请重新登录；已缓存内容仍可查看。".to_string(),
        ),
    }
}
