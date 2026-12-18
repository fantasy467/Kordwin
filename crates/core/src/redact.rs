/// Remove userinfo (user:pass@) from any URL-like string before logging.
///
/// Scheme is everything up to `://`; userinfo is between `://` and the first `@`
/// before the path/query starts. Non-URL strings are returned unchanged.
pub fn redact_url_userinfo(input: &str) -> String {
    let Some(scheme_end) = input.find("://") else {
        return input.to_string();
    };
    let rest_start = scheme_end + 3;
    let rest = &input[rest_start..];
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    if let Some(at) = authority.rfind('@') {
        let mut out = String::with_capacity(input.len());
        out.push_str(&input[..rest_start]);
        out.push_str("***@");
        out.push_str(&authority[at + 1..]);
        out.push_str(&rest[end..]);
        out
    } else {
        input.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_userinfo_but_keeps_host_port() {
        let s = redact_url_userinfo("socks5://alice:s3cret@127.0.0.1:1080");
        assert_eq!(s, "socks5://***@127.0.0.1:1080");
        assert!(!s.contains("alice"));
        assert!(!s.contains("s3cret"));
    }

    #[test]
    fn keeps_url_without_userinfo() {
        assert_eq!(
            redact_url_userinfo("http://127.0.0.1:8080/x"),
            "http://127.0.0.1:8080/x"
        );
    }

    #[test]
    fn handles_at_in_path_only() {
        assert_eq!(redact_url_userinfo("http://host/a@b"), "http://host/a@b");
    }
}
