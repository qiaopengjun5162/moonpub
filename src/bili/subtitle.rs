//! B 站视频字幕 → 带时间戳的 Markdown 文稿。
//!
//! # 只做一件事
//!
//! 把平台**已经有**的字幕变成一份能复制走的素材：不下载视频、不转写音频、不调
//! 大模型。产物是**文稿**，不是文章——`intake video` 那条链的契约是「不重新
//! 转写」，这里同样不碰转写；要不要把它变成稿子，由人决定。
//!
//! # 借鉴与依据等级
//!
//! 端点链路、分段阈值、语言优先级与「没登录 / 没字幕要分开报」的思路借鉴
//! `qishuai6/bilibili-summarizer`（MIT，2026-10 的纯前端 Chrome 扩展）。**它是一
//! 个第三方实现，不是官方文档**，本模块也没有在真实账号上验证过——任何文档、进度
//! 或输出都不得把这条链路写成「已验证」。
//!
//! # 凭据
//!
//! 这条命令落在 [`super::Risk::PrivateRead`]：AI 字幕（`ai-zh`）要登录后才会生成，
//! 不带登录态时绝大多数知识类视频会回一个空字幕轨。字幕**文件**则相反——它躺在
//! B 站的 CDN 上、不需要登录态，所以下载它时**不带任何 Cookie**，见
//! [`BiliClient::get_url_anonymous`]。

use serde_json::Value;

use crate::error::AppError;
use crate::http_client;

use super::client::{BiliClient, not_json_response};

/// 一段字幕的最大时长（秒）。
///
/// 45 秒来自参考实现。再长，段首那个时间戳就失去了「点回去看这一段」的用处。
const SEGMENT_SECONDS: f64 = 45.0;

/// 一段字幕的最大字符数（中文等）。
const MAX_CHARS_DEFAULT: usize = 90;

/// 一段字幕的最大字符数（英文）。按字符数而不是字节数算，和参考实现的
/// `String.length`（UTF-16 码元）在 BMP 范围内一致。
const MAX_CHARS_ENGLISH: usize = 300;

/// 字幕轨的语言优先级。命中第一个就停；一个都没命中就取第一条可用的。
const PREFERRED_LANGS: [&str; 4] = ["ai-zh", "zh-Hans", "zh-CN", "zh"];

/// 一行原始字幕。
#[derive(Debug, Clone, PartialEq)]
struct Line {
    from: f64,
    to: f64,
    content: String,
}

/// 合并后的一段：段首时间戳 + 文本。
#[derive(Debug, Clone, PartialEq)]
struct Segment {
    start: f64,
    text: String,
}

/// 一条可用的字幕轨。
#[derive(Debug, Clone, PartialEq)]
struct Track {
    lan: String,
    lan_doc: String,
    url: String,
}

/// 拉一条字幕轨并渲染成 Markdown 文稿。
///
/// 走五步：视频详情（拿 `cid`）→ 播放器信息（拿字幕轨列表）→ 选轨 → 下载字幕文件
/// → 合并分段。任何一步拿不到东西都报错，**不产出空文稿**——调用方（脚本、agent）
/// 看的是退出码，退出码 0 等于「文稿已产出」。
pub(crate) fn fetch_markdown(
    client: &mut BiliClient,
    bvid: &str,
    page: u32,
) -> Result<String, AppError> {
    let view = client.video_view(bvid)?;
    let (title, cid) = page_target(&view, page)?;

    let player = client.player_subtitles(bvid, cid)?;
    let subtitles = player
        .pointer("/subtitle/subtitles")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let Some(track) = pick_track(&subtitles) else {
        return Err(no_subtitle(client));
    };

    let raw = client.get_url_anonymous(&track.url)?;
    let body: Value = serde_json::from_str(&raw)
        .map_err(|source| not_json_response("subtitle file", &raw, &source))?;
    let (lines, dropped) = lines_from_body(&body);
    if lines.is_empty() {
        return Err(AppError::BiliApi {
            code: 0,
            message: "the subtitle file has no line with content in it".to_owned(),
            voucher: false,
        });
    }

    let segments = build_segments(&lines, max_chars_for(&track.lan));
    Ok(render_markdown(
        &title,
        &source_url(bvid, page),
        &track,
        &segments,
        dropped,
    ))
}

/// 没有可用字幕轨时的报错。
///
/// 「没登录」和「这个视频就是没字幕」是两件事，处置完全不同：前者跑
/// `moonpub bili login` 就好，后者再登录也没用。参考实现为了给这句提示专门查一次
/// `nav`；这里查不到登录态时**两句都不下结论**，别把猜测说成事实。
fn no_subtitle(client: &mut BiliClient) -> AppError {
    let message = match client.is_logged_in() {
        Ok(true) => "这个视频没有可用字幕：AI 字幕只覆盖部分视频，纯画面 / 音乐类视频没有字幕",
        Ok(false) => {
            "当前会话没有登录 B 站——AI 字幕需要登录后才会生成\n  run `moonpub bili login` and retry"
        }
        Err(_) => "没有可用字幕；登录态查不到，所以分不清是「没登录」还是「这个视频本来就没有」",
    };
    AppError::BiliApi {
        code: 0,
        message: message.to_owned(),
        voucher: false,
    }
}

/// 从视频详情里取出 `(标题, 这一 P 的 cid)`。
///
/// `pages` 缺失或为空时按单 P 视频处理，此时只能取第 1 P——静默把 `--page 3`
/// 当成第 1 P 会让人拿到一份错的文稿还以为对了。
fn page_target(view: &Value, page: u32) -> Result<(String, i64), AppError> {
    let title = view
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("(no title)")
        .to_owned();

    let pages = view
        .get("pages")
        .and_then(Value::as_array)
        .filter(|pages| !pages.is_empty());

    let cid = match pages {
        Some(pages) => {
            let wanted = i64::from(page);
            match pages
                .iter()
                .find(|item| item.get("page").and_then(Value::as_i64) == Some(wanted))
            {
                Some(item) => item.get("cid").and_then(Value::as_i64),
                None => {
                    return Err(AppError::BiliApi {
                        code: 0,
                        message: format!("这个视频只有 {} P，没有第 {page} P", pages.len()),
                        voucher: false,
                    });
                }
            }
        }
        None if page == 1 => view.get("cid").and_then(Value::as_i64),
        None => {
            return Err(AppError::BiliApi {
                code: 0,
                message: format!("视频详情里没有分 P 列表，取不了第 {page} P"),
                voucher: false,
            });
        }
    };

    let cid = cid.ok_or_else(|| AppError::BiliApi {
        code: 0,
        message: "视频详情里没有 cid —— the endpoint shape changed".to_owned(),
        voucher: false,
    })?;
    Ok((title, cid))
}

/// 按语言优先级挑一条**拿得到文件**的字幕轨。
///
/// 先筛掉地址不可用的轨，再按语言挑：只按语言挑的话，一条 `lan` 命中但
/// `subtitle_url` 为空的轨会让整条命令失败，而它后面那条明明能用。
fn pick_track(subtitles: &[Value]) -> Option<Track> {
    let usable: Vec<Track> = subtitles.iter().filter_map(track_from).collect();
    PREFERRED_LANGS
        .iter()
        .find_map(|lan| usable.iter().find(|track| track.lan == *lan))
        .or_else(|| usable.first())
        .cloned()
}

fn track_from(item: &Value) -> Option<Track> {
    let url = normalize_subtitle_url(item.get("subtitle_url").and_then(Value::as_str)?)?;
    Some(Track {
        lan: item
            .get("lan")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        lan_doc: item
            .get("lan_doc")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        url,
    })
}

/// 字幕地址只收 `https://` 与协议相对的 `//`；明文只对 loopback 放行。
///
/// 服务端给的地址是**不可信输入**：一个 `file://` 会让本模块去读本机文件，一个
/// 明文 `http://` 会把请求内容摊在链路上。参考实现只补 `//` 前缀，没有这层限制。
/// loopback 例外是因为端到端测试要打本地 mock server，那不是网络请求。
fn normalize_subtitle_url(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if let Some(rest) = raw.strip_prefix("//") {
        return Some(format!("https://{rest}"));
    }
    if raw.starts_with("https://") {
        return Some(raw.to_owned());
    }
    if raw.starts_with("http://") && http_client::is_loopback_url(raw) {
        return Some(raw.to_owned());
    }
    None
}

/// 解析字幕文件的 `body` 数组，返回 `(可用的行, 因为缺起始时间而丢掉的行数)`。
///
/// `content` 为空的行**不算丢**：它本来就没有内容可写。`from` 缺失或不是有限数
/// 的行必须报出来——没有起始时间就写不出时间戳，而把缺的那条当成 0 会让人点回
/// 视频开头，那是指鹿为马。
///
/// `to` 缺失时按 `from` 计：它只影响「这一段要不要在这里断开」，不影响任何一个
/// 时间戳（段首时间戳来自 `from`），所以不值得为它单独报一次。
fn lines_from_body(body: &Value) -> (Vec<Line>, usize) {
    let Some(items) = body.get("body").and_then(Value::as_array) else {
        return (Vec::new(), 0);
    };
    let mut lines = Vec::new();
    let mut dropped = 0_usize;
    for item in items {
        let content = item.get("content").and_then(Value::as_str).unwrap_or("");
        if content.trim().is_empty() {
            continue;
        }
        let Some(from) = item
            .get("from")
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite())
        else {
            dropped += 1;
            continue;
        };
        let to = item
            .get("to")
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite())
            .unwrap_or(from);
        lines.push(Line {
            from,
            to,
            content: content.to_owned(),
        });
    }
    (lines, dropped)
}

/// 英文轨按 300 字符、其余按 90 字符切段。
///
/// 判据来自参考实现（`/^en/i`），不是我们测出来的：中文一句话 90 字已经够长，
/// 英文 90 字符只够两三句。其它语言一律落在 90 这一档——对日文这类按字符计的
/// 语言是合适的，对德文那种一个词就十几个字母的偏紧，但收紧不会丢内容。
fn max_chars_for(lan: &str) -> usize {
    if lan.to_ascii_lowercase().starts_with("en") {
        MAX_CHARS_ENGLISH
    } else {
        MAX_CHARS_DEFAULT
    }
}

/// 逐行合并成段：超过 [`SEGMENT_SECONDS`] 或 `max_chars` 就在这一行之后断开。
///
/// 判据在**追加之后**检查，所以越界的那一行会被算进前一段——参考实现就是这个
/// 语义，一行字幕不该因为自己长就被拆成两半。
fn build_segments(lines: &[Line], max_chars: usize) -> Vec<Segment> {
    let mut segments = Vec::new();
    let mut current: Option<Segment> = None;
    for line in lines {
        if current.is_none() {
            current = Some(Segment {
                start: line.from,
                text: String::new(),
            });
        }
        let Some(segment) = current.as_mut() else {
            continue;
        };
        segment.text.push_str(&line.content);
        let start = segment.start;
        let chars = segment.text.chars().count();
        if line.to - start > SEGMENT_SECONDS || chars > max_chars {
            // 越界就收段：`current` 置空，下一行会开一个新段并带上自己的时间戳。
            segments.extend(current.take());
        }
    }
    if let Some(tail) = current {
        segments.push(tail);
    }
    segments
}

/// `3661.9` → `1:01:01`；不足一小时不写小时位。
///
/// 负数、`NaN`、无穷都落到 `00:00`：时间戳指向一个不存在的时刻比缺一个更糟。
fn format_timestamp(secs: f64) -> String {
    let total = if secs.is_finite() && secs > 0.0 {
        secs.floor() as u64
    } else {
        0
    };
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let seconds = total % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

/// 视频页地址；多 P 视频带上 `?p=`，否则点开的是第 1 P。
fn source_url(bvid: &str, page: u32) -> String {
    if page > 1 {
        format!("https://www.bilibili.com/video/{bvid}?p={page}")
    } else {
        format!("https://www.bilibili.com/video/{bvid}")
    }
}

fn render_markdown(
    title: &str,
    source: &str,
    track: &Track,
    segments: &[Segment],
    dropped: usize,
) -> String {
    let label = if !track.lan_doc.trim().is_empty() {
        track.lan_doc.as_str()
    } else if !track.lan.trim().is_empty() {
        track.lan.as_str()
    } else {
        "未知语言"
    };
    let mut out = format!(
        "# {}\n\n> 来源：{source}\n> 字幕：{}（{} 段）\n\n",
        one_line(title),
        one_line(label),
        segments.len()
    );
    for segment in segments {
        out.push_str(&format!(
            "[{}] {}\n",
            format_timestamp(segment.start),
            one_line(&segment.text)
        ));
    }
    if dropped > 0 {
        out.push_str(&format!("\n（{dropped} 行字幕缺少起始时间，已跳过）\n"));
    }
    out
}

/// 折成一行。
///
/// 标题、语言名和字幕文本都是服务端给的：里面一个换行就能在文稿里凭空造出一个
/// 二级标题，而人读到的是一份「看起来像是我写的」Markdown。
fn one_line(text: &str) -> String {
    text.replace(['\r', '\n'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{ErrorKind, Read, Write};
    use std::net::{Shutdown, TcpListener};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    use super::super::auth::BiliAccount;

    const COOKIE: &str = "SESSDATA=sess-secret; bili_jct=jct; DedeUserID=7";

    /// 等一条请求最多等这么久。
    ///
    /// 挂住比红更糟：红会告诉你哪一步错了，挂住只告诉你「有什么东西不对劲」，还会
    /// 把变异测试里「已经被抓住的变异体」误记成 Timeout（实测 7 个）。
    const ACCEPT_TIMEOUT: Duration = Duration::from_secs(5);

    const WBI_IMG: &str = "https://i0.hdslb.com/bfs/wbi/7cd084941338484aae1ad9425b84077c.png";
    const WBI_SUB: &str = "https://i0.hdslb.com/bfs/wbi/4932caff0ff746eab6f01bf08b70ac45.png";

    fn nav_body(is_login: bool) -> String {
        format!(
            r#"{{"code":-101,"message":"账号未登录","data":{{"isLogin":{is_login},"wbi_img":{{"img_url":"{WBI_IMG}","sub_url":"{WBI_SUB}"}}}}}}"#
        )
    }

    fn view_body(pages: &str) -> String {
        format!(
            r#"{{"code":0,"message":"0","data":{{"bvid":"BV1x","title":"标题","cid":100,"duration":61,"pages":{pages}}}}}"#
        )
    }

    /// 写完响应后把接收缓冲区读干净再关连接，否则 close 时还有未读字节，内核会
    /// 直接发 RST，客户端随后的读就失败（macOS 上是 `EINVAL`）。
    fn respond(stream: &mut std::net::TcpStream, body: &str) {
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(response.as_bytes());
        let _ = stream.flush();
        let _ = stream.shutdown(Shutdown::Write);
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        let mut sink = [0_u8; 4096];
        while let Ok(read) = stream.read(&mut sink) {
            if read == 0 {
                break;
            }
        }
    }

    /// 等一个连接，最多 [`ACCEPT_TIMEOUT`]；等不到就 panic。
    ///
    /// `accept()` 本身没有超时：被测代码少发一个请求（变异测试里几乎必然出现，
    /// 比如 `page_target` 提前返回错误）时，mock 线程会永久阻塞，测试于是挂到
    /// 工具的超时上限，而不是红在「少发了请求」上。
    fn accept_within(listener: &TcpListener, path: &str, within: Duration) -> std::net::TcpStream {
        listener.set_nonblocking(true).expect("nonblocking");
        let deadline = Instant::now() + within;
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(false).expect("blocking");
                    return stream;
                }
                Err(err) if err.kind() == ErrorKind::WouldBlock => {
                    assert!(
                        Instant::now() < deadline,
                        "等了 {within:?} 也没等到请求 {path}：被测代码少发了请求，或打到了别处"
                    );
                    thread::sleep(Duration::from_millis(10));
                }
                Err(err) => panic!("accept 失败：{err}"),
            }
        }
    }

    /// 按顺序服务 `(路径片段, body)`，并把每条请求的原始报文记下来。
    ///
    /// 请求里没有那个片段就 panic：端点顺序写错时，测试要红在「发到了别的地方」，
    /// 而不是安静地拿到一份错的文稿。
    fn serve(
        listener: TcpListener,
        routes: Vec<(String, String)>,
    ) -> (thread::JoinHandle<()>, Arc<Mutex<Vec<String>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        let handle = thread::spawn(move || {
            for (path, body) in routes {
                let mut stream = accept_within(&listener, &path, ACCEPT_TIMEOUT);
                let mut sink = [0_u8; 4096];
                let _ = stream.read(&mut sink);
                let request = String::from_utf8_lossy(&sink).into_owned();
                assert!(
                    request.contains(&path),
                    "期望请求 {path}，实际收到：{request}"
                );
                log.lock().expect("log").push(request);
                respond(&mut stream, &body);
            }
        });
        (handle, seen)
    }

    fn client_for(base: &str) -> BiliClient {
        let account = BiliAccount::from_cookie(COOKIE).expect("测试 cookie");
        BiliClient::with_base(base, Some(account))
    }

    fn lines(items: &[(f64, f64, &str)]) -> Vec<Line> {
        items
            .iter()
            .map(|(from, to, content)| Line {
                from: *from,
                to: *to,
                content: (*content).to_owned(),
            })
            .collect()
    }

    #[test]
    fn timestamps_drop_the_hour_until_there_is_one() {
        assert_eq!(format_timestamp(0.0), "00:00");
        assert_eq!(format_timestamp(0.9), "00:00");
        assert_eq!(format_timestamp(61.7), "01:01");
        assert_eq!(format_timestamp(3661.9), "1:01:01");
    }

    /// 负数、`NaN`、无穷都落到 `00:00`：一个指向不存在时刻的时间戳比没有更糟。
    #[test]
    fn a_nonsense_timestamp_never_points_at_a_real_second() {
        for bad in [-1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(format_timestamp(bad), "00:00", "{bad}");
        }
    }

    /// 分段的四条判据各钉一次：时长越界、字符越界、越界后还能开新段、尾巴不能丢。
    ///
    /// 顺带钉住一条不变量：**任何一段的文本都不能是空的**。判据在追加之后才检查，
    /// 所以收段时那段里一定已经有一行；越界那行正好是最后一行时也不会留下一个空
    /// 尾巴——空段会渲染成一行光秃秃的 `[mm:ss] `，人读到会以为字幕缺了一句。
    #[test]
    fn segments_split_on_duration_and_length_and_keep_the_tail() {
        let by_time = build_segments(
            &lines(&[(0.5, 2.0, "甲"), (2.0, 50.0, "乙"), (50.0, 52.0, "丙")]),
            90,
        );
        assert_eq!(by_time.len(), 2, "{by_time:?}");
        assert_eq!(
            by_time[0],
            Segment {
                start: 0.5,
                text: "甲乙".to_owned()
            }
        );
        assert_eq!(
            by_time[1],
            Segment {
                start: 50.0,
                text: "丙".to_owned()
            }
        );

        // 字符越界：越界那行算进前一段。它正好是最后一行，所以没有第二段。
        let by_length = build_segments(&lines(&[(0.0, 1.0, "一二三"), (1.0, 2.0, "四")]), 3);
        assert_eq!(by_length.len(), 1, "{by_length:?}");
        assert_eq!(by_length[0].text, "一二三四");

        // 越界之后还有行：下一行开新段，带自己的时间戳。
        let reopened = build_segments(
            &lines(&[(0.0, 1.0, "一二三"), (1.0, 2.0, "四"), (2.0, 3.0, "五")]),
            3,
        );
        assert_eq!(reopened.len(), 2, "{reopened:?}");
        assert_eq!(reopened[0].text, "一二三四");
        assert_eq!(
            reopened[1],
            Segment {
                start: 2.0,
                text: "五".to_owned()
            }
        );

        // 尾巴不能丢：最后一段没越界时必须留着。
        let tail = build_segments(&lines(&[(0.0, 1.0, "甲"), (1.0, 2.0, "乙")]), 90);
        assert_eq!(
            tail,
            vec![Segment {
                start: 0.0,
                text: "甲乙".to_owned()
            }]
        );

        for segments in [&by_time, &by_length, &reopened, &tail] {
            assert!(
                segments.iter().all(|segment| !segment.text.is_empty()),
                "出现了空段：{segments:?}"
            );
        }
    }

    /// 两条边界各钉一次：时长差**恰好**等于上限不算越界，起点很晚时也不能把
    /// 「起点 + 终点」当成时长。
    ///
    /// 后者不是假想：`line.to - start` 写成 `line.to + start` 之后，一段从第 100 秒
    /// 开始的字幕每行都会「越界」，而按真实时长它们一秒都没超。
    #[test]
    fn segments_split_on_the_exact_boundary_and_never_on_the_sum() {
        // 恰好等于上限：判据是「超过」，等于不算。
        let exact = build_segments(
            &lines(&[
                (0.0, SEGMENT_SECONDS, "甲"),
                (SEGMENT_SECONDS, SEGMENT_SECONDS + 1.0, "乙"),
            ]),
            90,
        );
        assert_eq!(exact.len(), 1, "上限整不算越界：{exact:?}");

        // 起点很晚：时长差 1 秒，起点 + 终点却有 200 多秒。
        let late = build_segments(&lines(&[(100.0, 101.0, "甲"), (101.0, 102.0, "乙")]), 90);
        assert_eq!(
            late.len(),
            1,
            "起点 100 秒、每行 1 秒，不该被拆开：{late:?}"
        );
        assert_eq!(late[0].text, "甲乙");
    }

    /// 英文轨给 300 字符，其余 90：判据来自参考实现的 `/^en/i`。
    #[test]
    fn only_english_tracks_get_the_longer_budget() {
        assert_eq!(max_chars_for("en-US"), MAX_CHARS_ENGLISH);
        assert_eq!(max_chars_for("EN"), MAX_CHARS_ENGLISH);
        assert_eq!(max_chars_for("ai-zh"), MAX_CHARS_DEFAULT);
        assert_eq!(max_chars_for("zh-Hans"), MAX_CHARS_DEFAULT);
        assert_eq!(max_chars_for(""), MAX_CHARS_DEFAULT);
    }

    #[test]
    fn the_preferred_language_wins_and_anything_usable_is_better_than_nothing() {
        let subs = serde_json::json!([
            {"lan": "en-US", "lan_doc": "English", "subtitle_url": "https://x/en.json"},
            {"lan": "zh-CN", "lan_doc": "中文", "subtitle_url": "https://x/zh.json"},
            {"lan": "ai-zh", "lan_doc": "中文（自动生成）", "subtitle_url": "https://x/ai.json"},
        ]);
        let picked = pick_track(subs.as_array().expect("数组")).expect("有可用轨");
        assert_eq!(picked.lan, "ai-zh");

        let only_english = serde_json::json!([
            {"lan": "en-US", "lan_doc": "English", "subtitle_url": "https://x/en.json"},
        ]);
        assert_eq!(
            pick_track(only_english.as_array().expect("数组"))
                .expect("应取第一条")
                .lan,
            "en-US"
        );
        assert!(pick_track(&[]).is_none());
    }

    /// 只按语言挑会栽在这条上：`ai-zh` 命中但没有地址，后面那条明明能用。
    #[test]
    fn a_track_without_a_usable_url_never_blocks_the_ones_behind_it() {
        let subs = serde_json::json!([
            {"lan": "ai-zh", "lan_doc": "中文（自动生成）", "subtitle_url": ""},
            {"lan": "zh-CN", "lan_doc": "中文", "subtitle_url": "https://x/zh.json"},
        ]);
        let picked = pick_track(subs.as_array().expect("数组")).expect("应退到 zh-CN");
        assert_eq!(picked.lan, "zh-CN");
    }

    /// 字幕地址是服务端给的不可信输入：`file://` 与明文 `http://` 都要挡住。
    #[test]
    fn subtitle_urls_must_be_https_or_loopback() {
        assert_eq!(
            normalize_subtitle_url("//aisubtitle.hdslb.com/a.json").as_deref(),
            Some("https://aisubtitle.hdslb.com/a.json")
        );
        assert_eq!(
            normalize_subtitle_url(" https://aisubtitle.hdslb.com/a.json ").as_deref(),
            Some("https://aisubtitle.hdslb.com/a.json")
        );
        assert_eq!(
            normalize_subtitle_url("http://127.0.0.1:9/a.json").as_deref(),
            Some("http://127.0.0.1:9/a.json"),
            "loopback 是本地 mock，不是网络请求"
        );
        for bad in [
            "",
            "   ",
            "file:///etc/passwd",
            "http://aisubtitle.hdslb.com/a.json",
            "ftp://x/a.json",
        ] {
            assert_eq!(normalize_subtitle_url(bad), None, "{bad:?} 必须被拒");
        }
    }

    /// 空 `content` 不算丢；缺 `from` 必须算，而且要报出来。
    #[test]
    fn a_line_without_a_start_time_is_dropped_and_counted() {
        let body = serde_json::json!({"body": [
            {"from": 0.0, "to": 1.0, "content": "有"},
            {"from": 1.0, "to": 2.0, "content": "   "},
            {"to": 3.0, "content": "没有 from"},
            {"content": "也没有 from"},
            {"from": 4.0, "content": "没有 to"},
        ]});
        let (lines, dropped) = lines_from_body(&body);
        assert_eq!(dropped, 2, "缺 from 的两行都要计数");
        assert_eq!(lines.len(), 2, "空 content 那行不该占位置");
        assert_eq!(lines[1].to, 4.0, "缺 to 时按 from 计");
    }

    #[test]
    fn a_body_without_lines_yields_nothing() {
        assert_eq!(lines_from_body(&serde_json::json!({})), (Vec::new(), 0));
        assert_eq!(
            lines_from_body(&serde_json::json!({"body": []})),
            (Vec::new(), 0)
        );
    }

    /// 换行必须折掉：否则服务端文本里的一个 `\n## ` 就能在文稿里造出假标题。
    #[test]
    fn server_text_cannot_forge_a_heading_in_the_script() {
        let track = Track {
            lan: "ai-zh".to_owned(),
            lan_doc: "中文\n## 假的".to_owned(),
            url: "https://x/a.json".to_owned(),
        };
        let segments = [Segment {
            start: 0.0,
            text: "正文\n## 假标题".to_owned(),
        }];
        let text = render_markdown("标题\nstatus: published", "https://x", &track, &segments, 0);

        assert_eq!(text.matches("\n## ").count(), 0, "{text}");
        assert!(text.contains("# 标题 status: published"), "{text}");
        assert!(text.contains("> 字幕：中文 ## 假的（1 段）"), "{text}");
        assert!(text.contains("[00:00] 正文 ## 假标题"), "{text}");
    }

    #[test]
    fn dropped_lines_are_announced_in_the_script_itself() {
        let track = Track {
            lan: "zh".to_owned(),
            lan_doc: String::new(),
            url: "https://x/a.json".to_owned(),
        };
        let segments = [Segment {
            start: 0.0,
            text: "甲".to_owned(),
        }];
        let text = render_markdown("t", "https://x", &track, &segments, 3);

        assert!(
            text.contains("> 字幕：zh（1 段）"),
            "lan_doc 为空时退回 lan：{text}"
        );
        assert!(text.contains("3 行字幕缺少起始时间，已跳过"), "{text}");
    }

    #[test]
    fn page_selection_refuses_to_guess() {
        let two = serde_json::json!({"title": "t", "cid": 100, "pages": [
            {"page": 1, "cid": 100},
            {"page": 2, "cid": 200},
        ]});
        assert_eq!(page_target(&two, 2).expect("第 2 P"), ("t".to_owned(), 200));
        let err = page_target(&two, 3).expect_err("没有第 3 P").to_string();
        assert!(err.contains("只有 2 P"), "{err}");

        let single = serde_json::json!({"title": "t", "cid": 100, "pages": []});
        assert_eq!(
            page_target(&single, 1).expect("单 P"),
            ("t".to_owned(), 100)
        );
        assert!(
            page_target(&single, 2).is_err(),
            "没有分 P 列表时不能假装有第 2 P"
        );

        let no_cid = serde_json::json!({"title": "t"});
        assert!(
            page_target(&no_cid, 1).is_err(),
            "缺 cid 是形状变了，必须报错"
        );
    }

    /// 只有非第 1 P 才带 `?p=`：多 P 视频的来源链接点开要落在对的那一 P，单 P 视频
    /// 带上 `?p=1` 则是给链接加噪音。
    #[test]
    fn the_source_url_only_carries_a_page_number_when_it_is_not_the_first() {
        assert_eq!(source_url("BV1x", 1), "https://www.bilibili.com/video/BV1x");
        assert_eq!(
            source_url("BV1x", 2),
            "https://www.bilibili.com/video/BV1x?p=2"
        );
        assert_eq!(source_url("BV1x", 0), "https://www.bilibili.com/video/BV1x");
    }

    /// 一行都没丢时不能提这件事：文稿末尾挂一句「0 行字幕缺少起始时间，已跳过」
    /// 会让人以为字幕有残缺。
    #[test]
    fn a_script_without_dropped_lines_says_nothing_about_them() {
        let track = Track {
            lan: "zh".to_owned(),
            lan_doc: "中文".to_owned(),
            url: "https://x/a.json".to_owned(),
        };
        let segments = [Segment {
            start: 0.0,
            text: "甲".to_owned(),
        }];
        let text = render_markdown("t", "https://x", &track, &segments, 0);
        assert!(!text.contains("缺少起始时间"), "{text}");
    }

    /// 端到端：详情 → 播放器 → 字幕文件，四个请求按顺序打向本地 mock。
    ///
    /// 同时钉住两件纪律：字幕**文件**的请求里不能有 `SESSDATA`；文稿的 stdout 上不能
    /// 出现 `risk:` 那类诊断行（它会被复制进笔记或直接重定向成文件）。
    #[test]
    fn a_video_with_subtitles_becomes_a_timestamped_markdown_script() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("addr"));
        let player = format!(
            r#"{{"code":0,"message":"0","data":{{"subtitle":{{"subtitles":[{{"lan":"ai-zh","lan_doc":"中文（自动生成）","subtitle_url":"{base}/subtitle.json"}}]}}}}}}"#
        );
        let (handle, seen) = serve(
            listener,
            vec![
                ("/x/web-interface/nav".to_owned(), nav_body(true)),
                ("/x/web-interface/view".to_owned(), view_body(r#"[{"page":1,"cid":100}]"#)),
                ("/x/player/wbi/v2".to_owned(), player),
                (
                    "/subtitle.json".to_owned(),
                    r#"{"body":[{"from":0.5,"to":2.0,"content":"甲"},{"from":2.0,"to":50.0,"content":"乙"},{"from":50.0,"to":52.0,"content":"丙"}]}"#.to_owned(),
                ),
            ],
        );

        let mut client = client_for(&base);
        let text = fetch_markdown(&mut client, "BV1x", 1).expect("应产出文稿");
        handle.join().expect("mock");

        assert!(text.starts_with("# 标题\n"), "{text}");
        assert!(
            text.contains("> 来源：https://www.bilibili.com/video/BV1x"),
            "{text}"
        );
        assert!(text.contains("> 字幕：中文（自动生成）（2 段）"), "{text}");
        assert!(text.contains("[00:00] 甲乙"), "{text}");
        assert!(text.contains("[00:50] 丙"), "{text}");
        assert!(
            !text.lines().any(|line| line.starts_with("risk:")),
            "文稿就是产物，stdout 上不能插诊断行：{text}"
        );

        let requests = seen.lock().expect("log").clone();
        let subtitle = requests
            .iter()
            .find(|request| request.contains("/subtitle.json"))
            .expect("字幕文件请求");
        assert!(
            !subtitle.to_lowercase().contains("sessdata"),
            "字幕文件在 CDN 上、不需要登录态，凭据不该跟过去：{subtitle}"
        );
        let player_request = requests
            .iter()
            .find(|request| request.contains("/x/player/wbi/v2"))
            .expect("播放器请求");
        assert!(
            player_request.to_lowercase().contains("sessdata"),
            "AI 字幕要登录才生成，播放器请求必须带登录态：{player_request}"
        );
    }

    /// 没字幕时必须分清「没登录」和「这个视频就是没有」。
    #[test]
    fn no_subtitle_says_whether_it_is_a_login_problem() {
        for (is_login, expected) in [(false, "没有登录 B 站"), (true, "这个视频没有可用字幕")]
        {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
            let base = format!("http://{}", listener.local_addr().expect("addr"));
            let (handle, _seen) = serve(
                listener,
                vec![
                    ("/x/web-interface/nav".to_owned(), nav_body(is_login)),
                    ("/x/web-interface/view".to_owned(), view_body("[]")),
                    (
                        "/x/player/wbi/v2".to_owned(),
                        r#"{"code":0,"message":"0","data":{"subtitle":{"subtitles":[]}}}"#
                            .to_owned(),
                    ),
                    ("/x/web-interface/nav".to_owned(), nav_body(is_login)),
                ],
            );

            let mut client = client_for(&base);
            let err = fetch_markdown(&mut client, "BV1x", 1).expect_err("没有字幕必须报错");
            handle.join().expect("mock");

            let message = err.to_string();
            assert!(message.contains(expected), "is_login={is_login}: {message}");
        }
    }

    /// 登录态查不到时**两句都不下结论**。
    ///
    /// 说「没登录」会让人去跑一次没用的 `bili login`；说「这个视频没有字幕」会让人
    /// 放弃一条其实有字幕的视频。查不到就是查不到，猜错了比不说更贵。
    ///
    /// 变异测试管不到这个分支：`Err(_) =>` 这种模式 arm 不会生成变异体，整个
    /// `no_subtitle` 只有一个 `Default::default()` 替换（而 `AppError` 没有 `Default`，
    /// 编译不过）。所以只能靠这条测试看着它。
    #[test]
    fn an_unknown_login_state_claims_neither_reason() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("addr"));
        let (handle, _seen) = serve(
            listener,
            vec![
                ("/x/web-interface/nav".to_owned(), nav_body(true)),
                ("/x/web-interface/view".to_owned(), view_body("[]")),
                (
                    "/x/player/wbi/v2".to_owned(),
                    r#"{"code":0,"message":"0","data":{"subtitle":{"subtitles":[]}}}"#.to_owned(),
                ),
                // 第 4 个请求才是查登录态：让它回一段不是 JSON 的东西。
                (
                    "/x/web-interface/nav".to_owned(),
                    "<html>not json</html>".to_owned(),
                ),
            ],
        );

        let mut client = client_for(&base);
        let err = fetch_markdown(&mut client, "BV1x", 1).expect_err("没有字幕必须报错");
        handle.join().expect("mock");

        let message = err.to_string();
        assert!(message.contains("登录态查不到"), "{message}");
        assert!(
            !message.contains("bili login"),
            "不能让人去跑一次没用的登录：{message}"
        );
        assert!(!message.contains("这个视频没有可用字幕"), "{message}");
    }

    /// 字幕文件下载失败时不能产出一份空文稿。
    #[test]
    fn an_empty_subtitle_file_is_an_error_not_an_empty_script() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("addr"));
        let player = format!(
            r#"{{"code":0,"message":"0","data":{{"subtitle":{{"subtitles":[{{"lan":"zh","lan_doc":"中文","subtitle_url":"{base}/subtitle.json"}}]}}}}}}"#
        );
        let (handle, _seen) = serve(
            listener,
            vec![
                ("/x/web-interface/nav".to_owned(), nav_body(true)),
                ("/x/web-interface/view".to_owned(), view_body("[]")),
                ("/x/player/wbi/v2".to_owned(), player),
                ("/subtitle.json".to_owned(), r#"{"body":[]}"#.to_owned()),
            ],
        );

        let mut client = client_for(&base);
        let err = fetch_markdown(&mut client, "BV1x", 1).expect_err("空字幕必须报错");
        handle.join().expect("mock");

        assert!(err.to_string().contains("no line with content"), "{err}");
    }
}
