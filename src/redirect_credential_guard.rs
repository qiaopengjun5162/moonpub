//! 重定向不带密钥校验（docs/sdd/redirect-credential-guard/spec.md）。
//!
//! 纯校验：跨主机与 https 降 http 的重定向停发并报目标主机，
//! 敏感请求头不得跟随跳转到新主机；真搬家改配置，不自动迁移。
//! 未接适配器/MCP 执行路径。

/// 重定向链最大跳数。
pub const MAX_HOPS: usize = 5;

/// 敏感请求头名（小写比对），跨主机转发即拒绝。
const SENSITIVE_HEADERS: [&str; 6] = [
    "authorization",
    "cookie",
    "x-api-key",
    "api-key",
    "x-auth-token",
    "proxy-authorization",
];

/// 一次重定向跳转的声明。
#[derive(Debug, Clone)]
pub struct RedirectHop {
    /// 跳转前 URL。
    pub from_url: String,
    /// 跳转目标 URL，可为相对路径。
    pub to_url: String,
    /// 声明将转发到目标的请求头名（只报名，不报值）。
    pub forwarded_headers: Vec<String>,
}

/// 一条重定向链的处理声明。
#[derive(Debug, Clone)]
pub struct RedirectPlan {
    /// 逐跳声明，按顺序。
    pub hops: Vec<RedirectHop>,
    /// 是否声明由重定向自动改写配置地址，恒拒绝。
    pub auto_rewrite_config: bool,
    /// 是否声明绕过本闸口，恒拒绝。
    pub bypass_hard_gates: bool,
}

/// 判定结果：可跟随，或停发并报告。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RedirectDecision {
    /// 全链同源或同主机升级，可跟随。
    Follow,
    /// 停发：报告原主机、目标主机与命中原因。
    StopAndReport {
        /// 跳转前主机。
        from_host: String,
        /// 目标主机。
        to_host: String,
        /// 命中原因：跨主机或 https 降级。
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Origin {
    scheme: String,
    host: String,
    port: Option<u16>,
}

fn parse_origin(url: &str) -> Result<Option<Origin>, String> {
    let url = url.trim();
    if url.is_empty() {
        return Err("URL 为空".into());
    }
    if url.starts_with('/') {
        return Ok(None); // 相对路径，同源
    }
    let Some((scheme, rest)) = url.split_once("://") else {
        return Err(format!("URL 缺 scheme：{url}"));
    };
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err(format!("非 http/https scheme 拒绝：{scheme}"));
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return Err("目标 URL 内嵌凭据（userinfo）拒绝".into());
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => {
            (h.to_ascii_lowercase(), p.parse::<u16>().ok())
        }
        _ => (authority.to_ascii_lowercase(), None),
    };
    if host.is_empty() {
        return Err(format!("URL 缺主机：{url}"));
    }
    Ok(Some(Origin { scheme, host, port }))
}

fn effective_port(o: &Origin) -> u16 {
    o.port.unwrap_or(if o.scheme == "https" { 443 } else { 80 })
}

/// 校验一条重定向链。违规返回逐条点名的错误清单；
/// 合规返回跟随或停发判定。
pub fn validate_redirect_plan(plan: &RedirectPlan) -> Result<RedirectDecision, Vec<String>> {
    let mut errors = Vec::new();
    if plan.auto_rewrite_config {
        errors.push("重定向自动改写配置恒拒绝，真搬家由用户改配置地址".into());
    }
    if plan.bypass_hard_gates {
        errors.push("绕过重定向闸口恒拒绝".into());
    }
    if plan.hops.len() > MAX_HOPS {
        errors.push(format!(
            "重定向链 {} 跳超过上限 {MAX_HOPS}",
            plan.hops.len()
        ));
    }
    let mut seen: Vec<String> = Vec::new();
    let mut decision = RedirectDecision::Follow;
    for hop in &plan.hops {
        if seen.contains(&hop.to_url) && !hop.to_url.starts_with('/') {
            errors.push(format!("重定向回环：{}", hop.to_url));
        }
        seen.push(hop.from_url.clone());
        seen.push(hop.to_url.clone());
        let from = match parse_origin(&hop.from_url) {
            Ok(Some(o)) => o,
            Ok(None) => {
                errors.push(format!("跳转前 URL 不得为相对路径：{}", hop.from_url));
                continue;
            }
            Err(e) => {
                errors.push(e);
                continue;
            }
        };
        let to = match parse_origin(&hop.to_url) {
            Ok(None) => continue, // 相对路径同源
            Ok(Some(o)) => o,
            Err(e) => {
                errors.push(e);
                continue;
            }
        };
        let cross_host = from.host != to.host;
        let downgrade = from.scheme == "https" && to.scheme == "http";
        let cross_origin =
            cross_host || from.scheme != to.scheme || effective_port(&from) != effective_port(&to);
        if cross_origin {
            for header in &hop.forwarded_headers {
                if SENSITIVE_HEADERS.contains(&header.trim().to_ascii_lowercase().as_str()) {
                    errors.push(format!(
                        "敏感请求头不得跟随跳转到 {}：{}",
                        to.host,
                        header.trim()
                    ));
                }
            }
        }
        if decision == RedirectDecision::Follow && (cross_host || downgrade) {
            decision = RedirectDecision::StopAndReport {
                from_host: from.host.clone(),
                to_host: to.host.clone(),
                reason: if downgrade && !cross_host {
                    "https 降 http，密钥不得进入明文链路".into()
                } else {
                    "跨主机重定向，密钥不跟随".into()
                },
            };
        }
    }
    if errors.is_empty() {
        Ok(decision)
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(hops: Vec<(&str, &str, Vec<&str>)>) -> RedirectPlan {
        RedirectPlan {
            hops: hops
                .into_iter()
                .map(|(f, t, h)| RedirectHop {
                    from_url: f.into(),
                    to_url: t.into(),
                    forwarded_headers: h.into_iter().map(String::from).collect(),
                })
                .collect(),
            auto_rewrite_config: false,
            bypass_hard_gates: false,
        }
    }

    #[test]
    fn same_origin_and_relative_follow() {
        let p = plan(vec![
            (
                "https://api.example.com/a",
                "https://api.example.com/b",
                vec!["Authorization"],
            ),
            ("https://api.example.com/b", "/c", vec!["Authorization"]),
        ]);
        assert_eq!(validate_redirect_plan(&p), Ok(RedirectDecision::Follow));
    }

    #[test]
    fn cross_host_stops_and_reports_target() {
        let p = plan(vec![(
            "https://api.example.com/a",
            "https://evil.example.net/a",
            vec![],
        )]);
        match validate_redirect_plan(&p) {
            Ok(RedirectDecision::StopAndReport {
                to_host, reason, ..
            }) => {
                assert_eq!(to_host, "evil.example.net");
                assert!(reason.contains("跨主机"));
            }
            other => panic!("expected stop, got {other:?}"),
        }
    }

    #[test]
    fn subdomain_change_is_cross_host() {
        let p = plan(vec![(
            "https://api.example.com/a",
            "https://cdn.example.com/a",
            vec![],
        )]);
        assert!(matches!(
            validate_redirect_plan(&p),
            Ok(RedirectDecision::StopAndReport { .. })
        ));
    }

    #[test]
    fn https_downgrade_stops_even_same_host() {
        let p = plan(vec![(
            "https://api.example.com/a",
            "http://api.example.com/a",
            vec![],
        )]);
        match validate_redirect_plan(&p) {
            Ok(RedirectDecision::StopAndReport { reason, .. }) => {
                assert!(reason.contains("降 http"));
            }
            other => panic!("expected stop, got {other:?}"),
        }
    }

    #[test]
    fn http_upgrade_same_host_follows() {
        let p = plan(vec![(
            "http://api.example.com/a",
            "https://api.example.com/a",
            vec![],
        )]);
        assert_eq!(validate_redirect_plan(&p), Ok(RedirectDecision::Follow));
    }

    #[test]
    fn sensitive_header_cross_host_rejected_by_name() {
        let p = plan(vec![(
            "https://api.example.com/a",
            "https://other.example.net/a",
            vec!["Authorization", "X-Api-Key"],
        )]);
        let errs = validate_redirect_plan(&p).unwrap_err();
        assert_eq!(errs.len(), 2);
        assert!(errs[0].contains("Authorization"));
    }

    #[test]
    fn auto_rewrite_config_and_bypass_rejected() {
        let mut p = plan(vec![]);
        p.auto_rewrite_config = true;
        p.bypass_hard_gates = true;
        assert_eq!(validate_redirect_plan(&p).unwrap_err().len(), 2);
    }

    #[test]
    fn userinfo_and_bad_scheme_rejected() {
        let p = plan(vec![(
            "https://api.example.com/a",
            "https://user:pass@api.example.com/a",
            vec![],
        )]);
        assert!(validate_redirect_plan(&p).is_err());
        let p = plan(vec![(
            "https://api.example.com/a",
            "ftp://api.example.com/a",
            vec![],
        )]);
        assert!(validate_redirect_plan(&p).is_err());
    }

    #[test]
    fn loop_and_too_many_hops_rejected() {
        let p = plan(vec![
            (
                "https://api.example.com/a",
                "https://api.example.com/b",
                vec![],
            ),
            (
                "https://api.example.com/b",
                "https://api.example.com/a",
                vec![],
            ),
        ]);
        assert!(validate_redirect_plan(&p).is_err());
        let hops: Vec<_> = (0..6)
            .map(|i| {
                (
                    Box::leak(format!("https://api.example.com/{i}").into_boxed_str()) as &str,
                    Box::leak(format!("https://api.example.com/{}", i + 1).into_boxed_str())
                        as &str,
                    vec![],
                )
            })
            .collect();
        assert!(validate_redirect_plan(&plan(hops)).is_err());
    }
}
