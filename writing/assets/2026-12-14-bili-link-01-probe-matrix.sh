#!/usr/bin/env bash
# 对照矩阵：同一批 URL，带/不带浏览器 UA × 真实 dyn_id / 编造 id，看状态码与标题。
set -uo pipefail
UA='Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36'
out=/tmp/probe-body.html
probe() { # $1=UA $2=url
  local code
  code=$(curl -sS -o "$out" -w '%{http_code}' -A "$1" --max-time 25 "$2" 2>/dev/null) || code=ERR
  python3 - "$code" "$out" <<'PY'
import re, sys
code, path = sys.argv[1], sys.argv[2]
h = open(path, encoding='utf-8', errors='ignore').read()
m = re.search(r'<title[^>]*>(.*?)</title>', h, re.S)
print(f"{code:>4} | {len(h):>6}B | {(m.group(1).strip() if m else '(no title)')[:30]}")
PY
}
for id in 1281542344802304017 9999999999999999999; do
  for shape in "t.bilibili.com" "www.bilibili.com/opus"; do
    printf '%-26s %-22s UA=chrome : ' "$shape" "$id"
    probe "$UA" "https://$shape/$id"
    printf '%-26s %-22s UA=curl   : ' "$shape" "$id"
    probe 'curl/8.7.0' "https://$shape/$id"
  done
done
