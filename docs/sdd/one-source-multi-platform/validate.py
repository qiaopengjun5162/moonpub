#!/usr/bin/env python3
"""Validate one-source-multi-platform/v1 brief JSON. Stdlib only."""
import json, sys

REQUIRED = ("platform", "hook", "rhythm", "aspect_ratio",
            "safe_zone", "subtitles", "export_check",
            "music", "ai_label")

def check(doc):
    errs = []
    briefs = doc.get("briefs", [])
    if not briefs:
        errs.append("briefs empty")
    for a in doc.get("assets", []):
        if not a.get("source") or not a.get("license_status"):
            errs.append(f"asset missing source/license: {a.get('name')}")
    seen = set()
    for b in briefs:
        for f in REQUIRED:
            if f not in b or b[f] in ("", None):
                errs.append(f"brief missing {f}: {b.get('platform')}")
        key = (b.get("platform"), b.get("aspect_ratio"))
        if key in seen:
            errs.append(f"duplicate platform+ratio: {key}")
        seen.add(key)
        ec = b.get("export_check", {})
        if not isinstance(ec, dict) or not ec:
            errs.append(f"export_check empty: {b.get('platform')}")
        elif not all(isinstance(v, bool) for v in ec.values()):
            errs.append(f"export_check non-bool: {b.get('platform')}")
        m = b.get("music", {})
        if isinstance(m, dict) and not m.get("choice") and not m.get("none_reason"):
            errs.append(f"music empty without reason: {b.get('platform')}")
        if isinstance(m, dict) and m.get("choice") and not m.get("license_status"):
            errs.append(f"music license missing: {b.get('platform')}")
    return errs

GOOD = {"assets": [{"name": "style-v1", "source": "self",
                    "license_status": "owned"}],
        "briefs": [
            {"platform": "douyin", "hook": "先抛结论",
             "rhythm": "3s/镜头", "aspect_ratio": "9:16",
             "safe_zone": "上下各留12%", "subtitles": "中文底部",
             "export_check": {"resolution": True, "ai_label": True},
             "music": {"choice": "平台热门库", "license_status": "platform"},
             "ai_label": "标"},
            {"platform": "wechat", "hook": "标题即结论",
             "rhythm": "短段落", "aspect_ratio": "3:4",
             "safe_zone": "四边留5%", "subtitles": "无",
             "export_check": {"cover": True, "ai_label": True},
             "music": {"none_reason": "图文无配乐"},
             "ai_label": "标"}]}

def self_test():
    assert check(GOOD) == [], check(GOOD)
    for mutate in (
        lambda d: d["briefs"][0].pop("hook"),
        lambda d: d["briefs"][0].pop("safe_zone"),
        lambda d: d["assets"][0].pop("license_status"),
        lambda d: d["briefs"][1].update(music={}),
        lambda d: d["briefs"][0].update(export_check={}),
    ):
        bad = json.loads(json.dumps(GOOD)); mutate(bad)
        assert check(bad), "mutation must fail"
    print("self-test PASS (1 good, 5 bad correctly rejected)")

if __name__ == "__main__":
    if len(sys.argv) > 1:
        errs = check(json.load(open(sys.argv[1])))
        print("\n".join(errs) if errs else "VALID")
        sys.exit(1 if errs else 0)
    self_test()
