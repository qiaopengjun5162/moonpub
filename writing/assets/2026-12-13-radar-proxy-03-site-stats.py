#!/usr/bin/env python3
"""抓 5 个零样本/噪声站点的原始 HTML，报状态码、字节数、结构计数与 <title>。

只为把「为什么抓不到」说准：不是网络问题就是结构问题。
"""
import re
import subprocess
import sys

UA = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36"

SITES = [
    ("aihot", "https://aihot.news/"),
    ("tophub", "https://tophub.today/"),
    ("newsnow", "https://newsnow.busiyi.world/"),
    ("bluev", "https://bluev.fun/viral"),
    ("sopilot", "https://sopilot.net/zh/rank"),
    ("xhunt", "https://trends.xhunt.ai/zh/kol"),
    ("tl1", "https://tl1.com/"),
    ("xbangdan", "https://xbangdan.com/"),
    ("xfeed", "https://xfeed.ai/"),
    ("gtrends", "https://trends.google.com/trending/rss?geo=US"),
    ("tiktok", "https://ads.tiktok.com/creative/creativeCenter"),
    ("github", "https://github.com/trending"),
]


def fetch(url: str) -> tuple[str, str, int]:
    proc = subprocess.run(
        [
            "curl", "-sL", "--max-time", "20",
            "-H", f"User-Agent: {UA}",
            "-H", "Accept-Language: zh-CN,zh;q=0.9",
            "--compressed",
            "-w", "\n__META__%{http_code}__%{size_download}",
            url,
        ],
        capture_output=True,
    )
    body = proc.stdout.decode("utf-8", "replace")
    meta = body.rsplit("__META__", 1)
    if len(meta) == 2:
        code, size = meta[1].split("__")
        return meta[0], code, int(size)
    return body, "???", len(body)


for name, url in SITES:
    raw, code, size = fetch(url)
    title = re.search(r"<title[^>]*>(.*?)</title>", raw, re.S | re.I)
    h2 = len(re.findall(r"<h2", raw, re.I))
    h3 = len(re.findall(r"<h3", raw, re.I))
    anchors = len(re.findall(r"<a[\s>]", raw, re.I))
    scripts = len(re.findall(r"<script", raw, re.I))
    print(
        f"{name:9} http={code:4} bytes={size:7} h2={h2:3} h3={h3:3} a={anchors:4} "
        f"script={scripts:3} title={(title.group(1).strip()[:50] if title else 'NO_TITLE')!r}"
    )
    if len(sys.argv) > 1 and sys.argv[1] == "--dump":
        with open(f"target/proxy-html-{name}.html", "w", encoding="utf-8") as fh:
            fh.write(raw)
