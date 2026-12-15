//! 封面 HTML → PNG：调本地 Chrome 截图，再把临时文件原子替换到目标路径。

use super::*;

/// 单张封面：900×500（微信首图的常用画布），1:1 像素。
pub fn capture_cover_png(html_path: &Path, png_path: &Path) -> Option<String> {
    capture_html(html_path, png_path, 900, 500, 1.0)
}

/// 按任意画布尺寸截图，并顺带量一次排版：返回 `(失败原因, 溢出 px)`。
///
/// 溢出像素是 `None` 表示「没量到」（页面里没有 `.card`、或 Chrome 没吐出 DOM），
/// 调用方必须当成「未复核」，不能当成「没裁切」。
///
/// 两个 flag 合一次 launch 是有意的：`--dump-dom` 单跑一张要 1.3-2.4 秒，而它量的
/// 布局与 `--screenshot` 截的是同一份（2026-12-14 实测同一次 launch 两个 flag 同时
/// 生效：PNG 落盘且 stdout 带 `data-moonpub="over=…"`）。竖版卡片动辄七八张，每条
/// 判据多开一次进程，「一次输入多平台快发」就被自己的复核拖垮了。
pub fn capture_html_png_measured(
    html_path: &Path,
    png_path: &Path,
    width: u32,
    height: u32,
) -> (Option<String>, Option<i64>) {
    // 不再让调用方各写一份 `Command::new(chrome)`：截图失败怎么处理、临时文件怎么
    // 原子替换，这些已经在 `capture_html` 里趟过一轮，重复一份就是一份会漂移的副本。
    capture_html_inner(html_path, png_path, width, height, 1.0, true)
}

/// 自测钩子：把「正文压过 `.card` 内容盒底边多少像素」写成元素属性，等 `--dump-dom` 读回来。
///
/// 量 `.card` 而不是 `documentElement`：实测卡片没溢出时文档仍有 87px 的固定溢出
/// （`.frame` 的 `inset` 与画布高的差），拿文档高度当判据会把每张好卡都报成裁切
/// （2026-12-14 实测：好卡 `card=0 doc=87`，坏卡 `card=424`、`card=677`）。
///
/// 但 `scrollHeight - clientHeight` 只看得到越过**边框盒**的溢出：`.card` 是
/// `box-sizing: border-box` 的固定高，正文吃进 120px 下内边距时 scrollHeight 仍等于
/// clientHeight，门禁一路绿灯，而页脚已经被推到 `footer.bottom=1422`（画布 1440），
/// 压穿 `.frame` 的 56px 内缩线，看上去像图被裁了一半（2026-12-15 实测 06 卡
/// `over=0 main=899 footBot=1422`，同批 05 卡 `main=792 footBot=1320`）。所以改成量
/// 直接子元素的最低底边对内容盒底边（`box.bottom - padding-bottom`）；绝对定位的装饰
/// 层（`.frame`）不算正文，否则每张好卡都会因为它 `inset: 56` 报 64px 假溢出。
const MEASURE_SCRIPT: &str = r#"<script>
addEventListener('load', function () {
  var c = document.querySelector('.card');
  if (!c) return;
  var box = c.getBoundingClientRect();
  var cs = getComputedStyle(c);
  var limit = box.bottom - (parseFloat(cs.paddingBottom) || 0);
  var deep = null;
  Array.prototype.forEach.call(c.children, function (el) {
    if (getComputedStyle(el).position === 'absolute') return;
    var b = el.getBoundingClientRect().bottom;
    if (deep === null || b > deep) deep = b;
  });
  var over = deep === null
    ? Math.max(0, c.scrollHeight - c.clientHeight)
    : Math.max(0, Math.round(deep - limit));
  c.setAttribute('data-moonpub', 'over=' + over);
});
</script>"#;

/// `--dump-dom` 里读数的锚点。结尾的 `="` 是判据的一部分：注入的脚本源码里也出现
/// `data-moonpub`，但它后面跟的是 `'`，靠这个区别才不会把源码读成读数。
const MEASURE_ATTR: &str = "data-moonpub=\"";

/// 把钩子插在最后一个 `</body>` 之前；没有 `</body>` 就返回 `None`。
///
/// 不猜插入位置：塞进 `<style>` 或 `<head>` 的脚本会在布局完成前跑完，永远量到 0，
/// 于是这道门禁变成一个每次都亮绿灯的摆设。
fn with_measure_script(html: &str) -> Option<String> {
    let at = html.rfind("</body>")?;
    let mut out = String::with_capacity(html.len() + MEASURE_SCRIPT.len() + 1);
    out.push_str(&html[..at]);
    out.push_str(MEASURE_SCRIPT);
    out.push('\n');
    out.push_str(&html[at..]);
    Some(out)
}

/// 从 `--dump-dom` 的输出里读溢出像素。取第一次出现，也就是真正被写进元素的那个。
fn measured_overflow_px(dom: &str) -> Option<i64> {
    let rest = dom.split(MEASURE_ATTR).nth(1)?;
    let value = &rest[..rest.find('"')?];
    value
        .split_whitespace()
        .find_map(|pair| pair.strip_prefix("over="))
        .and_then(|px| px.parse::<i64>().ok())
}

/// 截图用的那份 HTML 写到同目录的隐藏临时文件里，产物目录里的 `NN.html` 一个字都不改：
/// 它是给人打开看的，不该带一行只为门禁服务的脚本。
fn write_measured_html(html_path: &Path) -> Result<PathBuf, String> {
    let html = fs::read_to_string(html_path).map_err(|error| {
        format!(
            "layout measure skipped: cannot read {}: {error}",
            html_path.display()
        )
    })?;
    let injected = with_measure_script(&html).ok_or_else(|| {
        format!(
            "layout measure skipped: {} has no </body> to hook into",
            html_path.display()
        )
    })?;
    let path = temporary_html_path(html_path);
    fs::write(&path, injected).map_err(|error| {
        format!(
            "layout measure skipped: cannot write {}: {error}",
            path.display()
        )
    })?;
    Ok(path)
}

fn temporary_html_path(html_path: &Path) -> PathBuf {
    let file_name = html_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("card.html");
    html_path.with_file_name(format!(
        ".{file_name}.moonpub-{}.tmp.html",
        std::process::id()
    ))
}

/// 按指定视口与设备缩放截图。
///
/// `scale` 走 Chrome 的 `--force-device-scale-factor`：总览图要放二十多张缩略图，
/// 与其截完再用 `image` 缩一遍（缩出来一样糊），不如让 Chrome 直接按半分辨率
/// 排版渲染——小尺寸下的文字反而更清楚。
pub(super) fn capture_html(
    html_path: &Path,
    png_path: &Path,
    width: u32,
    height: u32,
    scale: f64,
) -> Option<String> {
    capture_html_inner(html_path, png_path, width, height, scale, false).0
}

fn capture_html_inner(
    html_path: &Path,
    png_path: &Path,
    width: u32,
    height: u32,
    scale: f64,
    measure: bool,
) -> (Option<String>, Option<i64>) {
    let Some(bin) = find_chrome() else {
        return (
            Some("screenshot skipped: Chrome/Chromium not found".to_owned()),
            None,
        );
    };

    let injected = if measure {
        match write_measured_html(html_path) {
            Ok(path) => Some(path),
            Err(reason) => return (Some(reason), None),
        }
    } else {
        None
    };
    let source = injected.as_deref().unwrap_or(html_path);

    let abs_html = fs::canonicalize(source).unwrap_or_else(|e| {
        eprintln!(
            "moonpub: cannot resolve absolute path for {}: {e}",
            source.display()
        );
        source.to_path_buf()
    });
    let capture_path = temporary_capture_path(png_path);
    let mut args: Vec<String> = vec![
        "--headless".to_owned(),
        "--disable-gpu".to_owned(),
        "--no-sandbox".to_owned(),
        format!("--window-size={width},{height}"),
    ];
    // 1.0 是默认值，显式传等于白多一个和 Chrome 版本相关的行为面。
    if (scale - 1.0).abs() > f64::EPSILON {
        args.push(format!("--force-device-scale-factor={scale}"));
    }
    // 先声明要读什么、再声明要写什么；实测过顺序不影响结果，这里只为读得顺。
    if measure {
        args.push("--dump-dom".to_owned());
    }
    args.push(format!("--screenshot={}", capture_path.display()));
    args.push(format!("file://{}", abs_html.display()));

    let output = std::process::Command::new(&bin).args(&args).output();
    if let Some(path) = &injected {
        // 临时 HTML 只服务于这一次 launch，留在目录里就是下一次截图的错素材。
        let _ = fs::remove_file(path);
    }

    match output {
        Ok(out) if capture_path.exists() => match replace_cover_png(&capture_path, png_path) {
            Ok(()) => (
                None,
                if measure {
                    measured_overflow_px(&String::from_utf8_lossy(&out.stdout))
                } else {
                    None
                },
            ),
            Err(error) => (
                Some(format!(
                    "screenshot failed: cannot replace {}: {error}",
                    png_path.display()
                )),
                None,
            ),
        },
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            let detail = stderr.trim();
            let detail = if detail.is_empty() {
                format!("Chrome exited with {}", out.status)
            } else {
                detail.to_owned()
            };
            (Some(format!("screenshot failed: {detail}")), None)
        }
        Err(error) => (Some(format!("screenshot failed: {error}")), None),
    }
}

pub(super) fn temporary_capture_path(png_path: &Path) -> PathBuf {
    let file_name = png_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("cover.png");
    png_path.with_file_name(format!(
        ".{file_name}.moonpub-{}.tmp.png",
        std::process::id()
    ))
}

pub(super) fn replace_cover_png(capture_path: &Path, png_path: &Path) -> std::io::Result<()> {
    fs::copy(capture_path, png_path)?;
    fs::remove_file(capture_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measure_script_is_injected_before_the_body_closes() {
        let html = "<html><body><div class=\"card\"></div></body></html>";
        let injected = with_measure_script(html).expect("has a </body>");
        let at = injected.find(MEASURE_SCRIPT).expect("script present");
        let body = injected.rfind("</body>").expect("body still closes");
        assert!(at < body, "{injected}");
        assert_eq!(injected.matches("</body>").count(), 1, "{injected}");
    }

    #[test]
    fn injection_refuses_html_without_a_body_tag() {
        // 猜位置等于把脚本塞进 <style>：跑在布局完成之前，永远量到 0，
        // 于是门禁变成一个每次都亮绿灯的摆设。
        assert!(with_measure_script("<html><div class=\"card\"></div></html>").is_none());
    }

    #[test]
    fn overflow_is_read_from_the_attribute_not_the_script_source() {
        // dump-dom 里同时有注入的 <script> 源码和它写下的属性；源码里的
        // `'data-moonpub', 'over='` 不能被当成读数。
        let dom = format!("<div class=\"card\" data-moonpub=\"over=424\"></div>\n{MEASURE_SCRIPT}");
        assert_eq!(measured_overflow_px(&dom), Some(424));
        assert_eq!(
            measured_overflow_px(MEASURE_SCRIPT),
            None,
            "script source alone must not read as a measurement"
        );
    }

    #[test]
    fn zero_is_a_measurement_and_absence_is_not() {
        // 把「没量到」当成 0 等于把复核失败当成复核通过，两者必须能分开。
        assert_eq!(
            measured_overflow_px("<div data-moonpub=\"over=0\"></div>"),
            Some(0)
        );
        assert_eq!(measured_overflow_px("<div></div>"), None);
        assert_eq!(
            measured_overflow_px("<div data-moonpub=\"over=abc\"></div>"),
            None
        );
        assert_eq!(
            measured_overflow_px("<div data-moonpub=\"ds=1440\"></div>"),
            None
        );
        // 属性值被截断（没有收尾的 `"`）时不报错也不给数，调用方当未复核。
        assert_eq!(measured_overflow_px("<div data-moonpub=\"over=12"), None);
    }

    #[test]
    fn temporary_html_is_hidden_and_next_to_the_source() {
        let path = temporary_html_path(Path::new("/tmp/cards-run/02.html"));
        assert_eq!(
            path.parent().map(Path::to_path_buf),
            Some(PathBuf::from("/tmp/cards-run"))
        );
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        assert!(name.starts_with('.'), "{name}");
        assert!(name.ends_with(".tmp.html"), "{name}");
        assert!(name.contains("02.html"), "{name}");
    }
}
