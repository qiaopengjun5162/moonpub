---
name: moonpub-wechat-publish
description:
  This skill should be used when publishing a WeChat Official Account article through
  the moonpub Rust CLI — turning a source link (X/Twitter, web article, or pasted text)
  into a drafted, covered, rendered, pushed, and phone-previewed WeChat post. It also
  covers evaluating external GitHub repos for good practices worth porting into moonpub
  (e.g. validation checks, CI gates). Trigger on requests like "把这条链接转成公众号草稿",
  "推送并手机预览", "发到公众号", or "看看这个仓库能不能借鉴".
agent_created: true
---

# MoonPub → WeChat 公众号发布

Two reusable workflows bundled here:

1. **Publish from a source link** — full moonpub pipeline: draft → cover → render → push → phone preview → user publishes.
2. **Evaluate & port external repo practices** — research a GitHub repo, keep only genuinely transferable generic bits, port them into moonpub correctly.

Detailed command catalog and exact error codes live in `references/command-reference.md`. Read it before running commands.

**Execution layer (MCP):** the same commands are exposed as 21 callable MCP tools by `mcp/server.py` (fastmcp over stdio). Wire it into Claude Desktop / Cursor per `mcp/README.md` — each tool maps 1:1 to a command below, all calls auto-append `--json`. This skill is the *knowledge* layer; the MCP server is the *execution* layer. Prefer the MCP tools when an agent/client can call them directly; fall back to the bash commands here otherwise.

---

## Part A — Publish from a source link

### Step 1: Capture the source

Use `WebFetch` on the link to extract text/author/date. If the user pastes text directly, skip this.

### Step 2: Confirm intent

Do **not** assume "publish to WeChat". Ask (one `AskUserQuestion`):

- 转成公众号草稿 (draft, stop at local editable + HTML preview, no push)
- 收进 Inbox 素材 (material only)
- 仅整理成笔记
- 就看看内容

For the common "链接 → 草稿 → 推送 → 手机预览 → 群发" path, proceed through Steps 3–7.

### Step 3: Write the draft

Check for AI keys first: `echo "${DEEPSEEK_API_KEY:+yes}${OPENAI_API_KEY:+yes}"`. If empty, `moonpub write` (AI generation) cannot run — write the Markdown draft manually with moonpub frontmatter:

```markdown
---
title: <标题，≤64 字符>
theme: <见下方主题选择>
digest: <摘要，≤120 字符；留空微信自动提取>
tags: [工具, 效率]
date: 2026-08-12
author: <作者>
cover: <slug>.cover.png
---

正文用 intro / :::card / :::summary 等块组织。
```

**配色红线（用户 2026-11-22 明确要求，优先级高于任何美观偏好）：正文与封面都禁止出现黄色 / 琥珀色 / 奶油米黄底 / 橙色。** 用户原话：「以后排版的时候，千万不要用黄色，黄色太难看了」。这条来自 `newsletter` 主题（`heading_border`/`accent` = `#f59e0b`，`code_bg` = `#fef3c7`，`code_color` = `#78350f`）实测触雷。

- **禁用主题**：`newsletter`、`paper`、`gallery`、`editorial`、`letter`、`fieldnote`、`warm`、`sunset`、`zen`（暖橙 / 琥珀 / 米黄底）。**清单唯一来源是 `src/theme.rs::YELLOWISH_THEMES`**：安装向导拿它标「偏黄」，`moonpub layout-recipes` 打印的是过滤后的推荐，`docs/LAYOUT_RECIPES_ZH.md` 有测试守着不再推荐它们。本节只是提醒，别在外面另抄一份新清单。
- **封面也跟着这条走**：`warm` / `serif` / `editorial` 三套封面是米黄/暖褐底；只写 `theme:` 不写 `cover_style:` 时封面会回落到 `editorial`，`cover` / `ship` 现在会当场在 stderr 提示一句。
- **慎用**：`zen`（米白底 + 橄榄绿）、`gruvbox` / `monokai` / `one_dark`（代码高亮里带黄色 token）。
- **推荐主题**（冷色 / 中性，已按色相筛过）：`mist`（灰绿低饱和，**教程正文默认**，纯白底）、`porcelain`（灰蓝）、`notebook` / `ocean` / `academic`（蓝系）、`classic`（暗红，最接近公众号传统观感）、`mono`（纯黑白极简）、`nord`、`geek-black`（深色，**封面默认**）。
- **`blueprint` 已降级**：浅蓝工程图风，用户 2026-11-26 两次表示不喜欢（第 14 篇封面、第 10 篇正文）。只在用户明确要「系统设计图纸感」时用，**不再作为技术长文默认**。
- **封面同样适用**：不要用奶油色 / 米白底 + 橙色色块的组合（那篇封面的奶油底 + 橙徽标正是被吐槽的一部分），优先冷灰 / 蓝 / 靛，或纯白底 + 深色字。教程篇固定 `theme: mist` + `cover_style: geek-black`，且 `cover_style` 必须写进 frontmatter（只靠 `--style` 下次会回落）。

Theme choices: future/tech/anime feel → `geek-black` (dark + neon green) or `cyber`; tutorial/clean → `mist` / `porcelain`; minimal → `mono`; 需要图纸感且用户点名 → `blueprint`。选完主题后**必须**确认配色清单里没有 yellow/amber/cream，再往下走。

Standard footer (固定结尾模板) is configured globally via `[footer]` in `moonpub.toml` (auto-read from the `--articles` root). If missing, copy it from `moonpub-data/moonpub.toml` (e.g. the 寻月阁 template + `qrcode.png`) — do not hand-inject footer into body.

**Footer QR codes expire — verify before every publish.** The `[footer]` qrcode image is a WeChat group invite with a printed validity date ("X月X日前有效"). Check the actual image with a quick view: an expired code makes readers unable to join. Replace by converting the fresh JPEG to PNG at the SAME configured path (e.g. `sips -s format png "<new>.JPG" --out moonpub-data/qrcode.png`) so every article picks it up with zero config change; back up the old one first. Footer has only two image slots (group code + follow image) — do not try to cram in more. Red line: a yellow/green-gradient promo card (e.g. 抖音名片) violates the no-yellow rule and must not be used as a footer image.

### Step 4: Render + preflight

```bash
moonpub --articles . render <slug>.md
moonpub --articles . preflight <slug>.md
```

Use **relative** paths (relative to `--articles`). Preflight validates WeChat hard limits (title/digest length, H1↔title match) and image integrity (broken refs → fail, orphan images → warn).

### Step 5: Cover

```bash
moonpub --articles . cover <slug>.md --style geek-black --screenshot
```

`--screenshot` is **required** to emit a PNG (without it only HTML is produced). Chrome is found at `/Applications/Google Chrome.app`.

Unsure which style suits the article? Render the whole set once and look at it:

```bash
moonpub --articles . cover-gallery <slug>.md --out /tmp/gallery.png
```

One contact sheet, 21 cells (every style except `ai-art`), each labelled `01 editorial` / `02 swiss` / … in reading order; the terminal prints the same legend. It writes only that PNG, so you can try it before committing any style. Then run the single-style `cover` above with the one you picked.

Before pushing, check the crop safe zone (a cover that looks fine at 900×500 can lose its title when WeChat crops it to 900×383 or 500×500):

```bash
moonpub --articles . cover-safe-zone <slug>.md
```

It writes `<slug>.cover-safe-zone.png` with the crop boxes drawn on the cover and reports which view clips content. If any view is `WARN`, open the preview and decide whether to move the title into the central safe zone or pick another style. This is a pixel heuristic, not OCR — gradient covers may warn falsely, so trust your eyes on the preview. It never blocks publishing by itself.

**CRITICAL:** the `cover` command does **not** write `cover:` back to frontmatter. After generating, ensure `cover: <slug>.cover.png` is in the frontmatter, or `push` fails with `40007 invalid media_id`.

### Step 6: Push

```bash
moonpub --articles . push <slug>.md --render
```

Needs `WECHAT_APPID` / `WECHAT_SECRET` (or `[wechat].auth_method = "cookie"` reusing a `moonpub login` session).

**Preflight before push — check the binary version.** Run `moonpub --version` and compare with `grep -m1 '^version' Cargo.toml`. An installed binary older than the source lacks later fixes — notably v0.4.32 and earlier have **no automatic image compression**, so a photo article with 2–9 MB originals fails at push with a bare "<file>: N bytes exceeds 1 MB" error (WeChat's per-image cap). v0.4.41+ auto-compresses via `image_prep::prepare_image` and `preflight` reports `image_upload_ready`. If they differ, upgrade with `cargo install --path . --force` before pushing a photo-heavy article. (`cargo install` installs release mode to `~/.cargo/bin`; a debug binary in `target/debug/` also has the fix but Lanczos3 downscaling of 23 large JPEGs is slow enough to time out — prefer the release install.)

Known failures:

- `40164 invalid ip` — machine egress IP not in mp.weixin.qq.com IP whitelist. Fix egress (disable proxy so IP is stable), then add the **exact** `current IP` WeChat reports to 公众号后台 → 开发 → 基本配置 → IP白名单. (Proxy rotation makes a single added IP useless — stabilize egress first.)
- `40007 invalid media_id` — cover not linked (see Step 5).
- `N bytes exceeds 1 MB` at push — either upgrade to v0.4.41+ (auto-compress) or pre-shrink originals with `sips -Z 2000 -s format jpeg -s formatOptions 60 <file> --out <file>` (backup first; EXIF facts live in the Markdown alt text, so compressing the image file does not falsify the caption). `preflight` on v0.4.41+ lists which images will be converted via the `image_upload_ready` check.
- Cookie session expired (push redirects to login page, "already logged out") — the WeChat web-session cookies `data_ticket` / `slave_sid` expire; `moonpub login` opens a headed Chrome QR window for the user to scan. Key cookies may have different expiries — check `session.json` and treat the earliest critical one as the effective expiry. Only the user can scan; never auto-publish.
- `⚠ HTML no longer matches the render record ... edited by hand` — expected when a post-processing script (e.g. `apply_style.py`) edits the rendered HTML. It is a **warning, not a blocker**; `source` (Markdown) mismatch is the only stale condition that hard-fails. Keep the Markdown untouched after render so the source hash still matches.

After a successful push the article moves `drafts/` → `ready/`. **All subsequent commands must use `ready/<slug>.md`**, not the old `drafts/` path.

### Step 7: Phone preview (optional, before user publishes)

```bash
moonpub --articles . test-yulan --title "<标题>"
```

Sends to the wxid in `.moonpub/preview_to`. Requires a **persistent** Chrome session from `moonpub login` (headed QR scan on the Mac). After scanning, **close the automation Chrome window** or you get "persistent Chrome profile is already in use". `--temporary-profile` does NOT reuse the saved session and will demand a rescan (unusable headless). Note: `push --render` already auto-sends the preview (ret=0); `test-yulan` reads whatever draft is already in WeChat, so it can show a *stale* version if push failed — treat `push` media_id return, not `test-yulan` success, as the source of truth.

The user publishes manually from 公众号后台 → 草稿箱. Nothing auto-sends publicly.

---

## Part B — Evaluate & port external repo practices

### Step 1: Map the repo

```bash
gh api repos/<owner>/<repo>/git/trees/<branch>?recursive=1   # full tree
gh api repos/<owner>/<repo>/contents/<path> --jq '.content' | base64 -d   # read file
```

Read README + engineering/CI docs first.

### Step 2: Classify portability

Decide if the repo shares moonpub's domain (a Rust publishing CLI). If it is divergent infra (agent orchestration, content-workflow monorepos), **most code is not portable** — only look for *generic* transferable practices: validation checks, CI gates, hygiene rules.

### Step 3: Port only generic bits, correctly adapted

- wx-cli `check-public-draft-style.mjs` WeChat hard limits → added as `preflight` checks (title/digest length by **char count**, not UTF-8 bytes; use `wechat_title()` for the real sent title).
- qintopia-agent-os secret-scan gate → added `secret-scan` job (`gitleaks/gitleaks-action@v2`) to `build.yml`.
Do **not** copy coupling-specific code (manifest/local_id structures, server deploy scripts).

### Step 4: Verify before commit

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features --tests --benches -- -D warnings
cargo nextest run --all-features
```

If a tool can't be installed locally (this environment kills network egress), substitute a **targeted static grep** for secret patterns instead of claiming unverified success. Then sync `AGENTS.md` / `docs/ENGINEERING_AGENT_GUARDAILS_ZH.md`.

---

## Key gotchas (read before every run)

- **Binary version drift:** installed `moonpub` may lag the repo source by several minor versions; check `moonpub --version` vs `Cargo.toml`. Old binary = missing fixes (no image auto-compression, no `image_upload_ready` preflight check) that only show up at push. Upgrade with `cargo install --path . --force`.
- **Footer QR expiry:** the `[footer]` group-invite image has a printed validity date — view it before publishing; replace by converting the fresh JPEG to PNG at the same configured path (backup first).
- **Path mode:** `moonpub --articles <dir> <cmd> <file.md>` — `<file.md>` is relative to `--articles`. Absolute paths cause "path duplication" errors.
- **Post-push relocation:** article moves `drafts/` → `ready/`; update the path in every later command.
- **Cover must be linked in frontmatter** or push returns `40007`.
- **IP whitelist must be the exact IP WeChat reports**, after stabilizing egress (proxy off).
- **`test-yulan` ≠ push success** — it previews the existing WeChat draft, possibly stale.
- **`present_files` is not a valid tool** — show rendered HTML via the `Read` tool on the `.html` file, not a dedicated present command.
