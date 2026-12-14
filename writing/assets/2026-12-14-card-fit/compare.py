#!/usr/bin/env python3
"""把模型（wrapped_lines / available_height）逐条对到 Chrome 实测上，直出 Rust 断言。

用法: python3 compare.py <card.html> ...
"""

import sys
from pathlib import Path

import lines
from fit import line_count

TEXT_W = 840.0
LIST_W = 840.0 - 44.0


def rust_str(s: str) -> str:
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n") + '"'


out_dir = lines.out_dir
bad = 0
for arg in sys.argv[1:]:
    p = Path(arg).resolve()
    data = lines.measure(p, out_dir)
    print(f"\n## {p.parent.name}/{p.name}  over={data['over']} main={data['main']}")
    for e in data["els"]:
        width = LIST_W if e["tag"] == "li" else TEXT_W
        cap = width / e["font"]
        pred = line_count(e["text"], cap)
        mark = "OK " if pred == e["lines"] else "DIFF"
        if pred != e["lines"]:
            bad += 1
        print(
            f"  {mark} {e['tag']:>2} real={e['lines']} pred={pred} font={e['font']:.0f} "
            f"len={len(e['text'])} h={e['height']}"
        )
        print(f"      ({rust_str(e['text'])}, {e['font']:.0f}.0, {e['lines']}),")
print(f"\n# 不一致元素数: {bad}")
