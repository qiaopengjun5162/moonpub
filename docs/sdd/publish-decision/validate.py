#!/usr/bin/env python3
"""Validate publish-decision/v1 input/output JSON. Stdlib only."""
import json, sys

def check(doc):
    errs = []
    inp, out = doc.get("input", {}), doc.get("output", {})
    for f in ("region", "form", "entity", "qualifications"):
        if f not in inp:
            errs.append(f"input missing {f}")
    channels = out.get("channels", [])
    if not channels:
        errs.append("output.channels empty")
    orders = [c.get("order") for c in channels]
    if len(orders) != len(set(orders)):
        errs.append("duplicate order")
    for c in channels:
        if c.get("tier") not in (1, 2, 3):
            errs.append(f"tier out of range: {c.get('name')}")
        if "risks" not in c:
            errs.append(f"risks missing: {c.get('name')}")
    seq = out.get("sequence", [])
    expect = [c["name"] for c in sorted(channels, key=lambda x: x["order"])]
    if seq != expect:
        errs.append("sequence does not match order")
    for v in out.get("verification_required", []):
        if not v.get("item") or "checked_at" not in v:
            errs.append("verification entry incomplete")
    return errs

GOOD = {"input": {"region": "CN", "form": "image-post",
        "entity": "individual", "qualifications": []},
        "output": {"channels": [
            {"name": "wechat", "tier": 1, "order": 1,
             "cycle_days_estimate": 1, "risks": ["ai-label"]},
            {"name": "douyin", "tier": 2, "order": 2,
             "cycle_days_estimate": 3, "risks": ["music-copyright"]}],
            "sequence": ["wechat", "douyin"],
            "total_cycle_days_estimate": 3,
            "verification_required": [
                {"item": "douyin cycle", "source": "author-claim",
                 "checked_at": None}],
            "irreversible_flags": []}}

def self_test():
    assert check(GOOD) == [], check(GOOD)
    bad = json.loads(json.dumps(GOOD)); del bad["input"]["region"]
    assert check(bad), "missing field must fail"
    bad = json.loads(json.dumps(GOOD)); bad["output"]["channels"][0]["tier"] = 9
    assert check(bad), "tier must fail"
    bad = json.loads(json.dumps(GOOD)); bad["output"]["channels"][1]["order"] = 1
    assert check(bad), "duplicate order must fail"
    print("self-test PASS (1 good, 3 bad correctly rejected)")

if __name__ == "__main__":
    if len(sys.argv) > 1:
        errs = check(json.load(open(sys.argv[1])))
        print("\n".join(errs) if errs else "VALID")
        sys.exit(1 if errs else 0)
    self_test()
