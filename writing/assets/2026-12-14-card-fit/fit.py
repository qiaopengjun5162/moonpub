#!/usr/bin/env python3
"""卡片排版模型的 Python 镜像（对应 src/card_html.rs 的 wrapped_lines），供 compare.py 对账。

模型（CSS: word-break: keep-all + overflow-wrap: break-word）:
  * 断行机会 = 空白处、CJK 标点之后；两点之间是一个不可断单元
  * 单元宽度 = Σ(CJK/全角 1.0em, 其它 0.55em)
  * 逐单元装行：放不进下一行就换行；单元本身超宽则按容器宽硬切（break-word）

本文件只保留模型本身（compare.py 只 import line_count）。逐卡对账请跑
`bash verify-fit.sh`，它把两份夹具的每一张卡都喂给 Chrome 实测。
"""

CJK_PUNCT = "、。，．：；！？）］｝》〉”’·—…・「」『』【】"
BREAK_AFTER = set(CJK_PUNCT)


def em_of(ch):
    # 全角判定按码位区间（不用 unicodedata.east_asian_width：它对 ‘ … 这类标点给 ambiguous，
    # 而 Chrome 在中文 keep-all 下把它们当一整格）。
    if ch in BREAK_AFTER:
        return 1.0
    o = ord(ch)
    if o < 0x2E80:  # ASCII + latin-1 + 常见符号
        return 0.55
    return 1.0  # CJK 汉字、假名、全角标点


def units(text):
    """切成不可断行单元：标点归属前一段，空白是分隔符。"""
    out, cur = [], ""
    for ch in text:
        if ch.isspace():
            if cur:
                out.append(cur)
                cur = ""
            continue
        cur += ch
        if ch in BREAK_AFTER:
            out.append(cur)
            cur = ""
    if cur:
        out.append(cur)
    return out


def line_count(text, cap_em, unit_em=None):
    """cap_em: 一行能放多少个 1em。返回行数（与 Chrome 同一套折行规则）。"""
    if not text or cap_em <= 0:
        return 1
    lines, cur = 1, 0.0
    for u in units(text):
        w = sum(em_of(c) for c in u)
        if cur > 0 and cur + w > cap_em + 1e-9:
            lines += 1
            cur = 0.0
        while w > cap_em + 1e-9:  # 单元本身超宽：break-word 填满整行再换行
            w -= cap_em
            lines += 1
            cur = 0.0
        cur += w
    return lines
