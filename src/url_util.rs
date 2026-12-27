//! URL 的宿主判定：把「这个链接属于哪个域」收成一处实现。
//!
//! 按子串判域是这里反复踩过的坑：`url.contains("x.com")` 会把
//! `netflix.com`、`dropbox.com` 当成 Twitter/X，`contains("weixin.qq.com")`
//! 会把 `mp.weixin.qq.com.evil.com` 当成微信文章。域名必须按**标签边界**
//! 比对：等于它本身，或是以 `.它` 结尾。

use url::Url;

/// 输入是否以「非分层 scheme」开头，例如 `mailto:a@b.com`。
///
/// 这类 URL 没有 host，不能被补成 `https://mailto:...`——那样 `url` 会把
/// `mailto:a` 当成 userinfo、把 `b.com` 当成 host，凭空造出一个不存在的域。
/// 判据是 `:` 前是合法 scheme 形状、且 `:` 后不是端口数字：`example.com:8080`
/// 是 host + 端口，`mailto:a` 才是 scheme。
fn starts_with_non_hierarchical_scheme(s: &str) -> bool {
    let Some((head, tail)) = s.split_once(':') else {
        return false;
    };
    if head.contains(['/', '?', '#']) {
        return false;
    }
    let scheme_ok = head.starts_with(|c: char| c.is_ascii_alphabetic())
        && head
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    scheme_ok && !tail.starts_with(|c: char| c.is_ascii_digit())
}

/// 取出 URL 的 host（小写，去掉 userinfo / 端口 / 末尾点）。
///
/// 缺 scheme 时按 `https` 补齐：`moonpub fetch mp.weixin.qq.com/s/x` 是用户
/// 真会输入的形式，直接交给 `Url::parse` 会得到 `None`，然后回落成
/// 「unsupported URL」——那是把可用输入拒掉，不是保守。
pub(crate) fn host_of(url: &str) -> Option<String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = if trimmed.contains("://") {
        trimmed.to_owned()
    } else if starts_with_non_hierarchical_scheme(trimmed) {
        return None;
    } else {
        format!("https://{}", trimmed.trim_start_matches("//"))
    };
    let host = Url::parse(&candidate).ok()?.host_str()?.to_owned();
    Some(host.trim_end_matches('.').to_ascii_lowercase())
}

/// 把用户输入规范成可请求的 http/https URL；不接受 `mailto:`、`tel:`、
/// `javascript:`、`ftp:` 等非 HTTP scheme，也不凭空补 scheme 造域。
///
/// 裸域名与 `host:port` 补 `https://`；显式 http/https 保留原 scheme。
pub(crate) fn normalize_http_url(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = if trimmed.contains("://") {
        trimmed.to_owned()
    } else {
        if scheme_like_prefix(trimmed).is_some() && !looks_like_host_port(trimmed) {
            return None;
        }
        format!("https://{}", trimmed.trim_start_matches("//"))
    };
    let parsed = Url::parse(&candidate).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let host = parsed.host_str()?;
    if host.is_empty() {
        return None;
    }
    Some(parsed.to_string())
}

fn scheme_like_prefix(input: &str) -> Option<(&str, &str)> {
    let (head, tail) = input.split_once(':')?;
    if head.contains(['/', '?', '#']) || head.is_empty() {
        return None;
    }
    let scheme_ok = head.starts_with(|c: char| c.is_ascii_alphabetic())
        && head
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    scheme_ok.then_some((head, tail))
}

fn looks_like_host_port(input: &str) -> bool {
    let Some((head, tail)) = input.split_once(':') else {
        return true;
    };
    let host_ok = head.contains('.') || head.eq_ignore_ascii_case("localhost");
    let port_ok = tail.starts_with(|c: char| c.is_ascii_digit());
    host_ok && port_ok
}

/// `host` 是否等于 `domain` 或它的子域。
///
/// 前导点先剥掉（cookie domain 常写成 `.weixin.qq.com`）；大小写不敏感。
/// `notweixin.qq.com` 与 `weixin.qq.com.cn` 都**不**匹配 `weixin.qq.com`。
pub(crate) fn domain_is_or_subdomain_of(host: &str, domain: &str) -> bool {
    let host = host.trim().trim_start_matches('.').to_ascii_lowercase();
    let domain = domain.trim().trim_start_matches('.').to_ascii_lowercase();
    if host.is_empty() || domain.is_empty() {
        return false;
    }
    host == domain || host.ends_with(&format!(".{domain}"))
}

#[cfg(test)]
mod tests {
    use super::{domain_is_or_subdomain_of, host_of, normalize_http_url};

    /// host 提取要吃掉 scheme / userinfo / 端口 / 大小写 / 末尾点这些噪音，
    /// 并且接受**不带 scheme** 的输入（`moonpub fetch mp.weixin.qq.com/s/x`
    /// 是用户真会敲的形式）。
    #[test]
    fn host_of_strips_scheme_userinfo_port_and_case() {
        let cases = [
            ("https://mp.weixin.qq.com/s/abc", Some("mp.weixin.qq.com")),
            (
                "http://mp.weixin.qq.com/s/abc?x=1#frag",
                Some("mp.weixin.qq.com"),
            ),
            (
                "https://user:pw@mp.weixin.qq.com:8443/s",
                Some("mp.weixin.qq.com"),
            ),
            ("https://MP.Weixin.QQ.com/s", Some("mp.weixin.qq.com")),
            ("https://example.com./x", Some("example.com")),
            ("mp.weixin.qq.com/s/abc", Some("mp.weixin.qq.com")),
            ("//mp.weixin.qq.com/s/abc", Some("mp.weixin.qq.com")),
            ("example.com:8080/x", Some("example.com")),
            ("localhost:3000", Some("localhost")),
        ];
        for (input, expected) in cases {
            assert_eq!(host_of(input).as_deref(), expected, "输入: {input}");
        }
    }

    /// 没有 host 的输入必须是 `None`，而不是随便编一个出来。
    #[test]
    fn host_of_returns_none_without_a_host() {
        for input in ["", "   ", "mailto:a@b.com", "https://", "not a url at all"] {
            assert_eq!(host_of(input), None, "输入: {input}");
        }
    }

    /// 域比对按标签边界：等于本身或以 `.它` 结尾。子串命中不算数——
    /// `netflix.com` 含 `x.com` 这段子串，但它不是 Twitter/X 的域。
    #[test]
    fn domain_match_respects_label_boundaries() {
        assert!(domain_is_or_subdomain_of("weixin.qq.com", "weixin.qq.com"));
        assert!(domain_is_or_subdomain_of(
            "mp.weixin.qq.com",
            "weixin.qq.com"
        ));
        assert!(domain_is_or_subdomain_of(".weixin.qq.com", "weixin.qq.com"));
        assert!(domain_is_or_subdomain_of(
            "MP.Weixin.QQ.com",
            "weixin.qq.com"
        ));

        assert!(domain_is_or_subdomain_of("x.com", "x.com"));
        assert!(domain_is_or_subdomain_of("mobile.x.com", "x.com"));

        // 这些含同一段子串，但都不是那个域。
        assert!(!domain_is_or_subdomain_of("netflix.com", "x.com"));
        assert!(!domain_is_or_subdomain_of("dropbox.com", "x.com"));
        assert!(!domain_is_or_subdomain_of(
            "notweixin.qq.com",
            "weixin.qq.com"
        ));
        assert!(!domain_is_or_subdomain_of(
            "weixin.qq.com.cn",
            "weixin.qq.com"
        ));
        assert!(!domain_is_or_subdomain_of("evil.com", "weixin.qq.com"));
    }

    /// 普通网页只接受 http/https：裸域名补 https，显式 http 保留给本地服务与测试；
    /// 非 HTTP scheme 必须拒绝，不能补成 `https://tel:123` 这种伪 host。
    #[test]
    fn normalize_http_url_accepts_only_http_and_https() {
        let cases = [
            ("https://example.com/post", Some("https://example.com/post")),
            ("example.com/post", Some("https://example.com/post")),
            ("//example.com/post", Some("https://example.com/post")),
            ("example.com:8080/x", Some("https://example.com:8080/x")),
            ("localhost:3000/post", Some("https://localhost:3000/post")),
            (
                "http://127.0.0.1:8080/post",
                Some("http://127.0.0.1:8080/post"),
            ),
            ("mailto:a@b.com", None),
            ("tel:123", None),
            ("javascript:alert(1)", None),
            ("data:text/html,hi", None),
            ("ftp://example.com/file", None),
            ("https://", None),
            ("", None),
            ("   ", None),
        ];
        for (input, expected) in cases {
            assert_eq!(
                normalize_http_url(input).as_deref(),
                expected,
                "输入: {input}"
            );
        }
    }

    /// 空输入不匹配任何域，别让 `ends_with(".")` 这类退化写法把空串判成真。
    #[test]
    fn domain_match_rejects_empty_sides() {
        assert!(!domain_is_or_subdomain_of("", "weixin.qq.com"));
        assert!(!domain_is_or_subdomain_of("weixin.qq.com", ""));
        assert!(!domain_is_or_subdomain_of(".", "."));
    }
}
