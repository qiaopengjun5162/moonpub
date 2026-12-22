//! 个人敏感信息脱敏（EARS 21–22，吸收 factseal `redact.rs`）。
//!
//! 纯函数、零依赖：对 18/15 位身份证号、11 位手机号与邮箱本地部分做掩码；
//! 普通数字与日期原样保留。URL 凭据脱敏仍由 `http_client` 既有实现负责，
//! 本模块不改写、也不替代那套规则。

/// 18 位身份证：保留前 6 后 4，中间 8 位掩码。
fn mask_id18(full: &str) -> String {
    format!("{}********{}", &full[..6], &full[14..])
}

fn mask_digit_run(run: &str) -> String {
    match run.len() {
        18 => mask_id18(run),
        15 => format!("{}*****{}", &run[..6], &run[11..]),
        11 if run.starts_with('1') => format!("{}****{}", &run[..3], &run[7..]),
        _ => run.to_string(),
    }
}

/// 把 `out` 末尾紧邻 `@` 的邮箱本地部分保留首字符、其余替换为 `*`。
fn mask_email_local(out: &mut String) {
    let mut local: Vec<char> = Vec::new();
    while let Some(ch) = out.pop() {
        if ch.is_alphanumeric() || matches!(ch, '.' | '_' | '-' | '+') {
            local.push(ch);
        } else {
            out.push(ch);
            break;
        }
    }
    local.reverse();
    if let Some(first) = local.first() {
        out.push(*first);
        for _ in 1..local.len() {
            out.push('*');
        }
    }
    out.push('@');
}

/// 对字符串中的身份证号、手机号与邮箱本地部分做掩码。
///
/// 只对确定长度的数字串脱敏：18 位、15 位、17 位数字 + 结尾 `X`、以及 1 开头的
/// 11 位手机号；其它数字串（金额、日期、时间戳）原样输出。
pub fn redact_pii(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            let run: String = chars[start..i].iter().collect();
            if run.len() == 17 && matches!(chars.get(i), Some('X' | 'x')) {
                let suffix = chars[i];
                out.push_str(&mask_id18(&format!("{run}{suffix}")));
                i += 1;
            } else {
                out.push_str(&mask_digit_run(&run));
            }
            continue;
        }
        if c == '@' {
            mask_email_local(&mut out);
            i += 1;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_18_digit_id_keeping_first_six_and_last_four() {
        let redacted = redact_pii("id 110101199001011234 done");
        assert!(!redacted.contains("110101199001011234"));
        assert!(redacted.contains("110101********1234"), "{redacted}");
        let x = redact_pii("id 11010119900101123X done");
        assert!(!x.contains("11010119900101123X"));
        assert!(x.contains("110101********123X"), "{x}");
    }

    #[test]
    fn masks_15_digit_legacy_id() {
        let redacted = redact_pii("legacy 110101900101123 done");
        assert!(!redacted.contains("110101900101123"));
        assert!(redacted.contains("110101*****1123"), "{redacted}");
    }

    #[test]
    fn masks_phone_and_leaves_amounts_dates_alone() {
        let redacted = redact_pii("call 13800138000 on 2026-12-22 amount 5000");
        assert!(!redacted.contains("13800138000"));
        assert!(redacted.contains("138****8000"), "{redacted}");
        assert!(redacted.contains("2026-12-22"));
        assert!(redacted.contains("5000"));
        let plain = "refund 5000 -> ALLOW at 2026-12-22 23:59:59";
        assert_eq!(redact_pii(plain), plain);
        let long = "order 20261222123456789012";
        assert_eq!(redact_pii(long), long);
    }

    #[test]
    fn masks_email_local_part_keeping_first_char() {
        assert_eq!(
            redact_pii("mail alice@example.com"),
            "mail a****@example.com"
        );
        assert_eq!(redact_pii("mail li@example.com"), "mail l*@example.com");
        assert_eq!(
            redact_pii("mail first.last+tag@example.com"),
            "mail f*************@example.com"
        );
        assert_eq!(redact_pii("plain @ sign"), "plain @ sign");
    }
}
