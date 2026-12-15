#!/usr/bin/env python3
"""Chrome 实测每张卡里各元素真实占几行，并把结果直出成 Rust 断言字面量。

量法：元素 getBoundingClientRect().height / computed line-height，四舍五入。
不用 Range.getClientRects().length —— 2026-12-14 实测它对 text-align: justify
的段落虚高（真 2 行报 5 行，真 5 行报 11 行）。

用法: python3 lines.py <card.html> ...

需要本机 Google Chrome，且不能在 sandbox 里跑（headless Chrome 在 sandbox 下拿不到
临时 user-data-dir，每张卡都会重复报 `Failed to create a unique user data directory`）。
"""

import atexit
import base64
import json
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

CHROME = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"

SCRIPT = """<script>
addEventListener('load', function () {
  function probe(el) {
    var cs = getComputedStyle(el);
    var lh = parseFloat(cs.lineHeight);
    var h = el.getBoundingClientRect().height;
    return {
      tag: el.tagName.toLowerCase(),
      text: el.textContent,
      font: parseFloat(cs.fontSize),
      lineHeight: lh,
      height: Math.round(h * 100) / 100,
      lines: Math.round(h / lh),
      rects: (function () {
        var r = document.createRange();
        r.selectNodeContents(el);
        return r.getClientRects().length;
      })()
    };
  }
  var out = [];
  var h1 = document.querySelector('h1');
  if (h1) out.push(probe(h1));
  [].forEach.call(document.querySelectorAll('main p, main li, main pre'), function (el) {
    out.push(probe(el));
  });
  var card = document.querySelector('.card');
  var main = document.querySelector('main');
  var blob = {
    over: Math.max(0, card.scrollHeight - card.clientHeight),
    main: Math.round(main.getBoundingClientRect().height * 100) / 100,
    els: out
  };
  var b64 = btoa(unescape(encodeURIComponent(JSON.stringify(blob))));
  card.setAttribute('data-moonpub', b64);
});
</script>"""


def measure(path: Path, out_dir: Path) -> dict:
    html = path.read_text(encoding="utf-8")
    i = html.rindex("</body>")
    dest = out_dir / path.name
    dest.write_text(html[:i] + SCRIPT + html[i:], encoding="utf-8")
    dom = subprocess.run(
        [
            CHROME,
            "--headless",
            "--disable-gpu",
            "--no-sandbox",
            "--window-size=1080,1440",
            "--virtual-time-budget=2000",
            "--dump-dom",
            f"file://{dest}",
        ],
        capture_output=True,
        text=True,
        check=False,
    ).stdout
    m = re.search(r'data-moonpub="([A-Za-z0-9+/=]*)"', dom)
    if not m:
        return {"error": "NONE", "file": str(path)}
    return json.loads(base64.b64decode(m.group(1)).decode("utf-8"))


def rust_str(s: str) -> str:
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n") + '"'


out_dir = Path(tempfile.mkdtemp(prefix="moonpub-lines."))
atexit.register(shutil.rmtree, out_dir, True)
if __name__ == "__main__":
    for arg in sys.argv[1:]:
        p = Path(arg).resolve()
        data = measure(p, out_dir)
        print(
            f"## {p.parent.name}/{p.name}  over={data.get('over', data.get('error'))} "
            f"main={data.get('main')}"
        )
        for e in data.get("els", []):
            print(
                f"  {e['tag']:>2} lines={e['lines']} font={e['font']} lh={e['lineHeight']} "
                f"h={e['height']} rects={e['rects']}"
            )
            print(f"     text = {rust_str(e['text'])}")
        Path(str(out_dir) + "/last.json").write_text(
            json.dumps(data, ensure_ascii=False), encoding="utf-8"
        )
