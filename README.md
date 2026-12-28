# MoonPub

![Build](https://github.com/qiaopengjun5162/moonpub/actions/workflows/build.yml/badge.svg)
![Release](https://img.shields.io/github/v/release/qiaopengjun5162/moonpub?label=release)
![All Contributors](https://img.shields.io/badge/all_contributors-1-orange.svg?style=flat-square)
![Rust Version](https://img.shields.io/badge/rust-%3E%3D1.88-blue)
![License](https://img.shields.io/badge/license-MIT-green)

**A local-first multi-platform publishing workbench: write once, ship everywhere you own.**

One Rust binary on your own machine takes Markdown, Feishu Minutes, photo sets, or video and
turns them into finished posts for WeChat Official Account, Xiaohongshu, WeChat Channels,
Douyin, Kuaishou, bilibili, YouTube, X (Twitter), and your Zola blog — covers, cards, compliance
packages, receipts included. It will not publish for you: the last click stays yours.

**Built for the agent era, for technical users and serious creators.** AI can draft and
format, but publishing still needs a deterministic control plane: dry-run previews before
any write, per-platform compliance packages and AI-content declaration gates, receipts you
can audit, a stable error contract, and MCP / JSON surfaces agents can call safely.
Verification gates can fail — that is the point. MoonPub is that control plane, local-first.

## What MoonPub Is (And Isn't)

MoonPub is a **local-first multi-platform publishing workbench** — not a hosted SaaS, and not
another content platform. Everything runs on your machine: drafts, configuration, cookies and
tokens stay local; there is no server, no account, no upload.

- **Not a "self-media platform"**: those are the places content ends up (WeChat, Xiaohongshu,
  Douyin, …). MoonPub sits upstream of them, on your side of the publish button.
- **Not an unattended publish bot**: writes are dry-run by default; browser automation stops
  before the final publish button unless you explicitly opt in, and the last click is yours.
- **A workbench**: one content pipeline — input → draft → format (themes, covers, card images,
  platform compliance packages) → publish or hand off → receipt — shared across platforms
  through one publishing protocol, one error contract, and one JSON surface for plugins,
  scripts, and agents.

Supported destinations today (each with its own documented risk level — see
[docs/COMMANDS.md](docs/COMMANDS.md)):

| Destination | What MoonPub does |
| --- | --- |
| WeChat Official Account | Render, cover, API draft push, assisted backend settings (original / reward / comments / source), mobile preview send, image-post messages |
| Xiaohongshu | Card split + `--png` screenshots, offline compliance package, `--probe` DOM check, opt-in `--execute` post, read-only account diagnosis and keyword suggestions |
| WeChat Channels (视频号) | Offline upload / image-post packages, login doctor, `--probe` / offline plan / opt-in `--execute` publish |
| Douyin | Offline image-text package; `douyin-publish --probe` / `--execute` fills the creator form and stops before publish |
| Kuaishou | Offline compliance package (EXIF/GPS stripped, SHA-256 manifest); `kuaishou-publish --probe` / `--execute` fills the creator form and stops before publish (image-text flow calibrated on a real account 2026-12-16; video selectors still from third-party implementations, run `--probe` first) |
| bilibili | Search / popular / video detail / creator stats; `bili submit` and `bili images` dry-run by default |
| YouTube | Official Data API v3 when OAuth credentials exist; Studio upload automation otherwise — dry-run by default |
| X (Twitter) | Text + up to 4 images or 1 video posted through the x.com composer in a dedicated Chrome profile (`twitter-publish`); dry-run / `--probe` / `--execute` |
| Zola blog | Local file export |

Also in the box: intake from Feishu Minutes, photo sets and video; `radar` / `wiki` / `fetch`
for sourcing and research; optional AI writing commands (`write` / `expand` / `polish` /
`humanize`); an Obsidian plugin and an MCP server; 31 themes, 22 cover styles and 20 block
templates.

## See It Work (30 Seconds, No WeChat Account)

```bash
moonpub init --yes
moonpub new "Why I started reading every day"
moonpub new "Tutorial demo" --template tutorial  # Tutorial skeleton: steps + expected result + troubleshooting table
moonpub status      # copy the path it prints
moonpub render Articles/drafts/Why-I-started-reading-every-day.md
moonpub preview Articles/drafts/Why-I-started-reading-every-day.md
```

`preview` opens the finished article in your browser. These commands only read and
write local files — they never call the WeChat API and never publish anything.
Not installed yet? [Install](#install) first; it is one command.

## Install

**Pre-built binary (recommended, no Rust):** download the latest
`moonpub-<platform>` archive from the
[Releases](https://github.com/qiaopengjun5162/moonpub/releases) page (macOS Apple
Silicon / x86_64, Linux x86_64 / ARM64, Windows x86_64; each archive ships a
`.sha256` checksum), unpack, and drop the binary on your `PATH`:

```bash
# example: macOS Apple Silicon
curl -L https://github.com/qiaopengjun5162/moonpub/releases/latest/download/moonpub-macos-arm64.tar.gz | tar xz
sudo mv moonpub /usr/local/bin/
```

Windows: download `moonpub-windows-amd64.zip`, unpack `moonpub.exe`, add it to
PATH (extra manual checks: [docs/WINDOWS_SMOKE_CHECKLIST_ZH.md](docs/WINDOWS_SMOKE_CHECKLIST_ZH.md)).

Each archive also bundles `moonpub-guard` and `moonpub-mcp` next to `moonpub` (see [mcp/README.md](mcp/README.md)).

**From source (requires Rust):**

```bash
cargo install --git https://github.com/qiaopengjun5162/moonpub
```

**Docker (no Rust, includes Chromium):**

```bash
docker build -t moonpub https://github.com/qiaopengjun5162/moonpub.git
docker run -v ~/.config/moonpub:/root/.config/moonpub -v $(pwd):/articles moonpub status

# Convenience alias
alias moonpub='docker run -v ~/.config/moonpub:/root/.config/moonpub -v $(pwd):/articles moonpub'
```

Homebrew support is planned, but no public tap is available yet. For the longer-term plugin, multi-platform, app, and commercialization direction, see [ROADMAP.md](ROADMAP.md).

## How It Works

```mermaid
flowchart LR
    A[Markdown / Feishu Minutes / Photos / Video] --> B[Draft & Intake]
    B --> C[Render, covers, cards, compliance packages]
    C --> D[Local preview & dry-run]
    D --> E{Which destination?}
    E -->|WeChat credentials| F[Push WeChat draft]
    E -->|Other platforms| G[Compliance package / preview plan / explicit execute]
    F --> H[Backend assist / mobile preview]
    G --> H
    H --> I[User confirms publish]
```

## Then Publish (Optional)

Before the publish command, sort out these prerequisites to avoid the usual "why won't my first post go out" traps:

- **Credentials**: by default `ship` uses the official WeChat API via `WECHAT_APPID` + `WECHAT_SECRET`, found under your account's Development → Basic Configuration.
- **IP whitelist**: in the default mode the machine calling the API must be on the account's IP whitelist, or you get `40164 invalid ip`. If your outbound IP moves around (home broadband, proxy, mobile hotspot), do not keep adding IPs — switch to cookie session mode below instead. MoonPub reports `40164` as its own `wechat_ip_whitelist_blocked` error (exit 78, never auto-retried) with a local diagnosis shown by `moonpub doctor`.
- **QR login**: after pushing the draft, `ship` runs assisted backend setup and sends a mobile preview, which needs Chrome and one prior `moonpub login` scan (the session usually lasts days to weeks).
- **Preview recipient**: the mobile preview needs a WeChat ID via `--to <wxid>`, `WECHAT_PREVIEW_TO`, or the `.moonpub/preview_to` file remembered after the first run. Not ready yet? The preview step asks once and skips; the draft is unaffected.

Configure credentials and push to the WeChat drafts box:

```bash
export WECHAT_APPID=wx***
export WECHAT_SECRET=your_secret
moonpub ship Articles/drafts/Why-I-started-reading-every-day.md --style literary
```

`ship` covers: cover → render → push to WeChat draft → assisted backend settings → mobile preview send. Final publishing still requires you to click confirm in the WeChat backend.

To skip the IP whitelist, switch to cookie session mode (reuses the browser session from `moonpub login`, never calls `api.weixin.qq.com`, so no whitelist check):

```toml
[wechat]
auth_method = "cookie"   # appsecret (default, needs IP whitelist) | cookie (browser session, skips whitelist)
```

```bash
moonpub login
moonpub push Articles/drafts/Why-I-started-reading-every-day.md --render   # no WECHAT_SECRET needed in cookie mode
```

Cookie sessions expire; when you see `session not ready`, just run `moonpub login` again. See the cookie-mode note under "Push Or Assisted Ship" below for details.

### IP whitelist diagnosis and local state

On the default appsecret channel, a WeChat `40164 invalid ip` reply is reported as its own `wechat_ip_whitelist_blocked` error (exit code 78, `retryable=false`) instead of the generic `push_failed`. The `error/v1` object then adds `errcode`, `current_ip`, `channel`, `configured_auth_method`, `retryable`, `drift_detected` and `suggested_actions[]` (ordered `stabilize_egress` → `add_to_whitelist` → `rerun_command` → `switch_channel`, omitted when not applicable). `current_ip` comes only from that WeChat error text — never from host probing or `expected_egress_ip`. `40164` is never retried automatically: only on an interactive TTY without `--json`, when the failure happened before any side effect (the token call), MoonPub asks once — `y` retries the same operation at most once, `m` only records the marked-added timestamp (`user_marked_added_at`) without unblocking, `n` / Enter / EOF declines. Non-TTY and `--json` runs never prompt, wait or retry.

Optional diagnosis settings live under `[wechat]` (or `WECHAT_EXPECTED_EGRESS_IP` / `WECHAT_WHITELIST_POLICY`): `expected_egress_ip` is the stable egress IP literal (IPv4/IPv6) used only to detect drift, and `whitelist_policy` is `guide` (default, manual guidance only) or `browser_assist` (reserved for the later assist entry; it never starts a browser by itself). Invalid values fail as `invalid_config` (exit 78).

`moonpub doctor` and `moonpub wechat-health` both append the same local diagnosis: a channel matrix for the 8 WeChat commands plus the current whitelist state. Both are read-only by default — local files only, no WeChat API call and no browser; only `wechat-health --headed` runs the existing browser probe.

Phase 1 adds no `wechat-whitelist` command. Local state is stored in `.moonpub/wechat-whitelist-state.json` and browser-assist receipts in `.moonpub/wechat-whitelist-receipts.jsonl` (latest 50 kept). To clear the whitelist diagnosis, delete `.moonpub/wechat-whitelist-state.json` and keep `.moonpub/wechat-whitelist-receipts.jsonl`; `moonpub doctor` then returns to the unobserved state. Neither file affects the remote account or its IP whitelist.

In `wechat-image`, cookie mode has no newspic implementation yet (Phase 1/2): with `[wechat].auth_method = "cookie"` or `WECHAT_AUTH_METHOD=cookie` it fails with `cookie_auth_unsupported` (exit 78, zero HTTP requests, no silent fallback to appsecret) before any `/cgi-bin/token` call and points at `moonpub test-yulan --tupian --title <title>` or `moonpub publish-tupian --title <title>`.

## Project Status

MoonPub is currently **Beta / early adopter ready**.

It is ready for technical users who can configure platform credentials and are comfortable checking generated drafts before publishing. The local Markdown → HTML preview path works without any credentials, so you can try the renderer first. Real `push` / `ship` commands call the WeChat API and may open or control Chrome for backend draft configuration; the other destinations are API-first or offline-package-first with explicit opt-in before any write.

MoonPub is **not** positioned as an unattended publishing bot. The stable core is local rendering, offline compliance packages / dry-run plans, and API-first WeChat draft creation; browser automation is an assisted mode that reduces repeated clicks in platform backends while keeping final publishing under user control. Beyond WeChat, Xiaohongshu, WeChat Channels, Douyin, Kuaishou, bilibili, YouTube, X (Twitter) and Zola export are wired in — see [docs/COMMANDS.md](docs/COMMANDS.md) for each destination's capabilities and risk level.

## Pick Your Entry Path

If you do not want to read the full command surface first, choose the path that matches how you work:

### 1. You already have a Markdown article

Use:

- `existing Markdown article -> local preview -> WeChat draft`

This is the best fit if your article is already written in Obsidian or Markdown and you mainly need rendering plus publishing.

### 2. You only have Feishu Minutes or raw transcript material

Use:

- `Feishu Minutes transcript -> editable draft -> preview -> WeChat draft`

This is the best fit if your content starts as raw spoken notes and should become a draft before publishing.

### 3. You mainly work inside Obsidian and want less terminal usage

Use:

- `Obsidian plugin homepage -> context-aware entry -> preview / assisted publish`

This is the best fit if you want to start from the MoonPub homepage inside Obsidian, see workspace-level guidance first, and then continue into the right workflow for the current article, Feishu material, or photos.

### 4. You mainly want to turn a batch of photos into a draft

Use:

- `photos -> editable draft -> preview -> WeChat draft`

This is the best fit if your content starts as a small set of real-life photos that you want to preserve as a factual note before deciding whether to publish.

See:

- [docs/USER_ONBOARDING.md](docs/USER_ONBOARDING.md) for the English 10-minute onboarding guide
- [docs/USER_ONBOARDING_ZH.md](docs/USER_ONBOARDING_ZH.md) for the Chinese version
- [docs/RECOMMENDED_WORKFLOWS.md](docs/RECOMMENDED_WORKFLOWS.md) (English) / [docs/RECOMMENDED_WORKFLOWS_ZH.md](docs/RECOMMENDED_WORKFLOWS_ZH.md) (Chinese)
- [docs/FIRST_RUN_WALKTHROUGH.md](docs/FIRST_RUN_WALKTHROUGH.md) (English) / [docs/FIRST_RUN_WALKTHROUGH_ZH.md](docs/FIRST_RUN_WALKTHROUGH_ZH.md) (Chinese)
- [docs/FIRST_RUN_AUDIT_ZH.md](docs/FIRST_RUN_AUDIT_ZH.md)
- [docs/PRODUCT_WRAP.md](docs/PRODUCT_WRAP.md) (English) / [docs/PRODUCT_WRAP_ZH.md](docs/PRODUCT_WRAP_ZH.md) (Chinese)
- [docs/SPONSORSHIP.md](docs/SPONSORSHIP.md) (English) / [docs/SPONSORSHIP_ZH.md](docs/SPONSORSHIP_ZH.md) (Chinese) — free core, optional support, and the boundaries we will not cross
- [docs/EXECUTION_PLAN.md](docs/EXECUTION_PLAN.md) (English) / [docs/EXECUTION_PLAN_ZH.md](docs/EXECUTION_PLAN_ZH.md) (Chinese)
- [docs/KNOWN_LIMITS.md](docs/KNOWN_LIMITS.md) (English) / [docs/KNOWN_LIMITS_ZH.md](docs/KNOWN_LIMITS_ZH.md) (Chinese)
- [docs/PLATFORM_RULES_ZH.md](docs/PLATFORM_RULES_ZH.md) — platform content rules, limits, compliance gates and verified publish states
- [docs/PLATFORM_ADAPTER_CONFORMANCE_ZH.md](docs/PLATFORM_ADAPTER_CONFORMANCE_ZH.md) — platform adapter conformance: unified southbound interface, self-test suite and consistency levels (Chinese)
- [docs/PLATFORM_ADAPTER_REGISTRY_ZH.md](docs/PLATFORM_ADAPTER_REGISTRY_ZH.md) — stock platform adapter descriptors and provisional L0-L3 levels, machine-readable in [docs/platform-adapters.json](docs/platform-adapters.json) (Chinese)
- [docs/PLATFORM_PROBE_REPORT_ZH.md](docs/PLATFORM_PROBE_REPORT_ZH.md) — SB-PROBE real-device classification report spec for raising X / YouTube from L0 to L1, machine-readable in [docs/platform-probe-report.schema.json](docs/platform-probe-report.schema.json) (Chinese)
- [docs/RELEASE_PREP_ZH.md](docs/RELEASE_PREP_ZH.md) — next-release preparation checklist: scope since 0.4.78, pre-release gates, real-device retest status and honest limits (Chinese)
- [docs/AGENT_PROTOCOL.md](docs/AGENT_PROTOCOL.md) (English) / [docs/AGENT_PROTOCOL_ZH.md](docs/AGENT_PROTOCOL_ZH.md) (Chinese)
- [obsidian-plugin/README.md](obsidian-plugin/README.md)

Current limits:

- Browser automation depends on the live WeChat backend UI and may soft-fail when WeChat changes DOM or wording.
- Browser automation does not bypass QR login, captcha, platform review, or final human confirmation.
- Homebrew support is planned, but no public tap is available yet.
- `write` / `expand` / `polish` / `ship --ai` are optional AI-powered commands (configurable provider: DeepSeek, OpenAI); the core render/push pipeline does not call AI APIs.

## What It Does

Write an article in Markdown, render it locally, then ship it to the destinations you own — WeChat drafts with assisted backend settings, or per-platform compliance packages and opt-in publishes:

```bash
moonpub render article.md
moonpub preview article.md
moonpub ship article.md --style literary
moonpub cards article.md --png --style sunset    # ... render 1080x1440 cards with local Chrome (--style classic|sunset|ocean|midnight)
moonpub photo-article --src <photos/> --out <articles/> --group night --dry-run  # group photos by capture time (facts-only)
moonpub xhs-package <archive-dir> --out <pkg> --tags '夜拍|星空'  # build a compliance package from photos (no login)
moonpub xhs-package <dir> --cards <slug>.cards --out <pkg> --article article.md  # ... or from rendered cards
moonpub kuaishou-package <assets-dir> --out <pkg> --title '标题' --tags '生活记录|随手拍'  # offline Kuaishou package; human publishes
moonpub kuaishou-publish <pkg> --probe                        # read-only login/layout check: no fill, no click, no publish
moonpub kuaishou-publish <pkg> --execute                      # fill the creator form, STOP before publish (headless; add --headed for first scan-login or to watch)
moonpub kuaishou-publish <pkg> --execute --confirm-publish    # public action: click publish, wait for SMS/verify, check video manager
moonpub douyin-package <assets-dir> --out <pkg> --title '标题' --tags '城市漫步|随手拍' --music '春节'  # offline Douyin image-text package; human publishes
moonpub package-all article.md --out <pkg> --tags '写作|工具'  # one article + cards --png + publish-copy -> xhs/douyin/kuaishou/channels-image-post/bili offline packages + manifest.json
moonpub douyin-publish <pkg> --probe                        # read-only login/layout check: no fill, no click, no publish (headless)
moonpub douyin-publish <pkg> --execute                      # fill the creator form, STOP before publish (headless; add --headed for first scan-login or to watch)
moonpub douyin-publish <pkg> --execute --confirm-publish    # public action: click publish, wait for SMS/verify, check content manager
moonpub xhs-publish <pkg> --probe --headed                 # read-only DOM check: no fill, no click, no publish
moonpub xhs-publish <pkg> --note note-01 --execute --headed  # auto-post (RISK; dry-run without --execute)
moonpub xhs-analyze --limit 20                            # read-only account diagnosis: your own notes' metrics, no publish control touched
moonpub xhs-keywords <seed> --depth 1                      # read-only search suggestions for a seed keyword; never logs in
moonpub xhs-skill-upload <skill-dir> --tag 编程开发          # dry-run RedSkill upload plan; add --execute to publish for real
moonpub douyin-article article.md --tags '#AI,#形式化验证' --head-image hero.jpg --music auto  # dry-run Douyin Article (long-form) plan; add --execute to fill (picks reading-friendly popular music, stops before publish), --confirm-publish to post
moonpub xhs-longform article.md --tags '#AI编程,#Rust'      # dry-run Xiaohongshu long-form plan; add --execute to import and publish
moonpub twitter-publish tweet.txt-cover.png --text-file tweet.txt  # dry-run X plan: 280-weighted check + media rules, no browser
moonpub twitter-publish tweet.txt-cover.png --text-file tweet.txt --probe    # read-only X composer DOM snapshot (headless)
moonpub twitter-publish tweet.txt-cover.png --text-file tweet.txt --execute  # post one tweet to X in a dedicated profile (headless; add --headed for first login or to watch)
```

### v0.4.1 Demo Output

The screenshots below were generated from the v0.4.1 release binary without WeChat credentials.

![MoonPub rendered article preview](docs/assets/launch/01-preview.png)

![MoonPub literary cover card](docs/assets/launch/02-cover.png)

### Pipeline Flowchart

```mermaid
flowchart LR
    A[article.md<br/>+ frontmatter] --> B[cover]
    B --> C[render]
    C --> D[push<br/>WeChat API]
    D --> E[configure<br/>CDP headless]
    E --> F[export<br/>Zola blog]
    F --> G((Ready for<br/>manual publish))

    style A fill:#1a1a2e,stroke:#64b5f6,color:#fff
    style G fill:#1a1a2e,stroke:#4caf50,color:#fff
```

### Architecture

```mermaid
graph TB
    subgraph CLI["moonpub CLI"]
        ship["ship"]
        cover["cover"]
        render["render"]
        push["push"]
        configure["configure"]
        export["export"]
    end

    subgraph Core["Core Engine"]
        Block["Block Templates<br/>20 layout blocks"]
        Humanize["De-AI Pipeline<br/>6-stage rules"]
        WechatAPI["WeChat API<br/>ureq HTTP client"]
        CDP["CDP Automation<br/>chromiumoxide"]
    end

    subgraph External["External"]
        WX["WeChat Backend<br/>draft/add API"]
        Chrome["Chrome/Chromium<br/>headless browser"]
        Blog["Zola Blog<br/>file export"]
    end

    ship --> cover --> Block
    ship --> render --> Block --> Humanize
    ship --> push --> WechatAPI --> WX
    ship --> configure --> CDP --> Chrome --> WX
    ship --> export --> Blog

    style CLI fill:#16213e,stroke:#64b5f6,color:#fff
    style Core fill:#0a0a0a,stroke:#ff9800,color:#fff
    style External fill:#1a1a1a,stroke:#9e9e9e,color:#fff
```

Core rendering is local and deterministic. Optional AI commands call an AI provider only when you explicitly use them.

## Try Locally First

Start with the smallest guide that matches what you need:

- First-run walkthrough: [docs/FIRST_RUN_WALKTHROUGH.md](docs/FIRST_RUN_WALKTHROUGH.md) (English) / [docs/FIRST_RUN_WALKTHROUGH_ZH.md](docs/FIRST_RUN_WALKTHROUGH_ZH.md) (Chinese)
- Three workflow paths: [docs/RECOMMENDED_WORKFLOWS.md](docs/RECOMMENDED_WORKFLOWS.md) (English) / [docs/RECOMMENDED_WORKFLOWS_ZH.md](docs/RECOMMENDED_WORKFLOWS_ZH.md) (Chinese)
- Product framing: [docs/PRODUCT_WRAP.md](docs/PRODUCT_WRAP.md) (English) / [docs/PRODUCT_WRAP_ZH.md](docs/PRODUCT_WRAP_ZH.md) (Chinese)
- Agent / app integration protocol: [docs/AGENT_PROTOCOL.md](docs/AGENT_PROTOCOL.md) (English) / [docs/AGENT_PROTOCOL_ZH.md](docs/AGENT_PROTOCOL_ZH.md) (Chinese)
- Full command reference: [docs/COMMANDS.md](docs/COMMANDS.md) (English) / [docs/COMMANDS_ZH.md](docs/COMMANDS_ZH.md) (Chinese)
- Release evidence and proof gaps: [docs/FIRST_RUN_AUDIT_ZH.md](docs/FIRST_RUN_AUDIT_ZH.md), [docs/FIRST_RUN_EVIDENCE_CHECKLIST_ZH.md](docs/FIRST_RUN_EVIDENCE_CHECKLIST_ZH.md), [docs/first-run-evidence/README.md](docs/first-run-evidence/README.md), [docs/RELEASE_GATE_v0.4.2_ZH.md](docs/RELEASE_GATE_v0.4.2_ZH.md)

The main entry paths:

- existing Markdown article -> local preview -> WeChat draft
- Feishu Minutes transcript -> editable draft -> preview -> WeChat draft
- photos -> editable draft -> preview -> WeChat draft

If you mainly work inside Obsidian, the plugin homepage (left Ribbon MoonPub icon) runs the same discovery commands — `doctor`, `workflow-registry`, `layout-recipes`, `evidence-status`, `release-check`, `workspace` — and maps safe-start contracts to buttons. It requires a CLI that supports `moonpub --json doctor` (v0.4.2+). See [obsidian-plugin/README.md](obsidian-plugin/README.md) for the workbench tour.

Agents, plugins, and app shells can call `moonpub workflow-registry --json` to discover the built-in workflow contracts for current articles, Feishu Minutes, photo memories, WeChat content review, and WeChat draft handoff without scraping README text.

The 30-second path above needs no WeChat credentials; use the path printed by `moonpub new` if your title contains spaces.

## Real Publish Workflow

### 1. Write

Markdown file with YAML frontmatter:

```markdown
---
title: Why I Left Everything to Paint
digest: He was 40, had a wife, kids, a good job. Then he walked away.
author: Your Name
cover: https://example.com/my-cover.png
---

:::intro
A 1-3 sentence hook to grab the reader.
:::

Your article content here...

:::summary
Closing thoughts.
:::
```

### 2. Preview

```bash
moonpub render article.md    # Generate HTML
moonpub preview article.md   # Open in browser to check
moonpub preflight article.md # Local read-only quality gate before WeChat
moonpub health                # Sweep every article at once; list drafts waiting to publish
```

### 3. Configure WeChat Credentials

```bash
export WECHAT_APPID=wx***
export WECHAT_SECRET=your_secret
moonpub login
```

`moonpub login` opens Chrome once for WeChat backend login and stores the browser session for later CDP automation.

If you want an isolated one-off browser environment instead of MoonPub's default persistent profile, add `--temporary-profile`. This uses a temporary Chrome profile, does not read or write the saved session, and usually requires scanning the QR code again. `push` / `publish --target wechat-draft` also accept this flag; in that case the WeChat API draft upload stays the same, while the post-push backend automation uses the isolated profile.

### 4. Push Or Assisted Ship

```bash
moonpub ship article.md --style literary
```

The article is pushed to WeChat drafts, then MoonPub automatically runs `configure` through Chrome automation, which includes sending a WeChat backend phone preview.

Check the draft in WeChat and publish manually when everything looks right.

The first time `ship` / `configure` sends a backend preview, it needs a recipient WeChat id. Provide it once via:

- `moonpub ship article.md --to <your-wechat-id>`
- `moonpub configure --to <your-wechat-id>`
- `WECHAT_PREVIEW_TO=<your-wechat-id>` environment variable
- or run `moonpub test-yulan --to <your-wechat-id>` once

After a successful preview-send, MoonPub saves the recipient to `.moonpub/preview_to`, so later `ship` / `configure` / `test-yulan` runs need no arguments. If no recipient is configured, the preview-send step prints a one-time setup hint and is skipped; the rest of the flow still completes.

When `[wechat].auth_method = "cookie"` is set (or `WECHAT_AUTH_METHOD=cookie`), `ship` bypasses the WeChat IP whitelist entirely by reusing the browser session saved by `moonpub login`. In cookie mode `ship` does not need `WECHAT_APPID` / `WECHAT_SECRET`; cover and body images are uploaded through the cookie-authenticated backend.

When `push` creates a new WeChat draft for an article bundle that already has a local `.media_id`, MoonPub updates the `.media_id` file and then tries to delete the previous WeChat draft. Cleanup is best-effort and keyed by the recorded `media_id`, not by title, so same-title drafts are not removed accidentally.

### 5. Or Step by Step

Each step runs independently:

```bash
moonpub cover article.md --style gradient --screenshot   # Just cover image
moonpub cover article.md --square --screenshot           # Also emit a 1080x1080 share card from cover_title
moonpub render article.md                                 # Just HTML render
moonpub push article.md                                   # Upload draft, then move bundle to ready/
moonpub preflight article.md                              # Local read-only quality gate
moonpub configure                                         # Just draft config + preview-send
moonpub export article.md --target zola                   # Blog export
```

Discovery commands (`doctor`, `workspace`, `workflow-registry`, `capabilities`, `mcp-config`, `layout-recipes`, `layout-audit`, `evidence-status`, `release-check`, `wechat-checklist`) all support `--json` for plugins and agents. Full list: [docs/COMMANDS.md](docs/COMMANDS.md).

### Quote Layout (`layout: quote`)

A one-sentence quote or a book excerpt is content you must not rewrite — you only want it laid out. Pure-text articles from `moonpub quote` carry `layout: quote` automatically. The layout lives in the renderer instead of the theme: 20px body at 1.8 line-height, dark grey `rgb(62,62,62)`, justified; 24px blue book line centred, 20px subtitle beneath it; a 23%-wide ink-branch ornament above the body; 16px grey source line. It **ignores the `theme` palette and appends no footer** — that is what these reading accounts look like.

Frontmatter fields (only meaningful in this layout):

```yaml
layout: quote                           # enable it; the value must be exactly quote
heading: 人生智慧录                      # large line (usually the book title); empty = omitted
subheading: ［德］叔本华　著　胡百华　译      # second line (author/translator); empty = omitted
header_image: head-book.png             # header image (path relative to the article); push uploads it automatically
ornament: my-branch.png                 # ornament override; empty = built-in branch (written out as quote-ornament.png)
```

Three boundaries: `heading` / `subheading` are never back-filled from `title` (the book name comes from you, it is not derived); a body containing images **falls back to the normal theme with a printed warning** (this layout has no place for photo sections); and only the exact value `quote` enables it — a typo renders with the normal theme instead of silently changing the layout.

The everyday path needs two things only — the text and one cover picture:

```bash
moonpub quote '<verbatim text>' --source '<source>' --cover book.jpg \
  --heading '<book>' --subheading '<author/translator>'
moonpub render Articles/drafts/<slug>.md
moonpub push   Articles/drafts/<slug>.md
```

`--cover` derives two artifacts from that one picture: `<slug>.cover.png` (1175×500, used by `push` as the draft thumbnail) and `<slug>.头图.png` (480×480, the header image above the book line, written into `header_image:` automatically). The derivation does the one deterministic thing — scale to cover the target box, then crop from the centre. Which part of the frame that keeps is decided by the picture you hand in; swap the picture, or re-run `moonpub cover`, if you want a different crop.

### Feishu Publishing Flow

For Feishu content that already enters the draft-generation path, there are two recommended follow-up modes:

- Default conservative path: `moonpub intake feishu ... --draft --preview`
- Explicit fast-forward path: `moonpub intake feishu ... --draft --push`

The recommended default is to stop at an editable draft plus local HTML review first. Only add `--push` when you intentionally want to continue into WeChat draft creation right away.

There are also two different preview stages:

- Local preview: `moonpub preview <article.md>` or `intake feishu ... --draft --preview`. This is purely local and needs no WeChat credentials.
- WeChat backend preview-send: part of `moonpub configure` after the article is already in WeChat drafts (or `moonpub test-yulan` in isolation). It needs a one-time recipient (`--to <wxid>`, `WECHAT_PREVIEW_TO`, or a saved `.moonpub/preview_to`); after the first successful send, later runs are automatic.

```bash
moonpub test-yulan --to <your-wechat-id>          # send preview for the most recent draft
moonpub test-yulan --title "Draft Title" --to <your-wechat-id>
```

Once a Feishu-derived article reaches WeChat drafts, the rest of the flow is the same as any other article: `configure` / `ship` -> WeChat backend preview-send -> manual publish.

For agent or app integration, the workflow/discovery commands return command-specific JSON objects with `--json` instead of the legacy `{"output":"..."}` wrapper (recommended form: `moonpub --json <command>`). Field-by-field contracts for every structured command live in [docs/COMMANDS.md](docs/COMMANDS.md) (English) / [docs/COMMANDS_ZH.md](docs/COMMANDS_ZH.md) (Chinese); `capabilities --json` ships `schema_version` / `moonpub_version` plus per-target risk metadata, prerequisites, a one-line `credential`, the platform's `content_limits[]` (each with `unit` and an evidence-grade `source`) and argv-style `command` templates — replace the `"{article}"` placeholder and pass the array to the process runner instead of building a shell string.

## Cover Image

MoonPub handles covers in three ways, in priority order:

### 1. Frontmatter `cover` field (easiest)

Put a local image path in your article's frontmatter:

```markdown
---
title: Why I Left Everything to Paint
digest: He was 40. He walked away.
cover: ./assets/my-cover.png     # relative to article, or absolute path
---
```

During `push` or `ship`, the image is **automatically uploaded** to WeChat permanent material and set as the draft cover. URLs (`http://...`) are downloaded first, then uploaded to WeChat.

### 2. Built-in cover generator (default)

If no `cover` field is set, MoonPub generates a cover card from frontmatter fields — title, digest, and author are typeset into a styled HTML card:

```bash
moonpub cover article.md --style editorial|swiss|swiss-dark|aurora|riso|noir|bauhaus|dark|geek-black|blueprint|ai-lab|clean|minimal|warm|serif|gradient|literary|ink|sunset|forest|workflow|ai-art --screenshot
```

Cover title fallback is shared by `cover` and `ship`: frontmatter `title` → first `#` heading → first meaningful body line → normalized file name. When title is still empty, the digest is promoted to the primary title line instead of rendering a placeholder like `无标题`.

Default style is **literary** — a dark, book-review aesthetic with gold accents. Use `geek-black` for terminal-like AI / Rust / Web3 covers, `blueprint` for architecture reviews, or `ai-lab` for experiment notes. Export to PNG with `--screenshot` (requires Chrome).
Can't pick a style by name? `moonpub cover-gallery article.md` renders the article in **every** style, half-size, into one contact sheet (`*.cover-gallery.png`) with each cell labelled `01 editorial` / `02 swiss` / …; the terminal prints the same legend. `--styles swiss,noir` narrows it, `--cols 2` enlarges the cells. `ai-art` is excluded because it calls the image API. The sheet is the only file written — no `.cover.html` clutter while you compare.

A 900×500 cover that looks fine on disk can lose its title after WeChat crops it to 900×383 (list view) or 500×500 (share view). `moonpub cover-safe-zone article.md` checks the existing cover, writes `*.cover-safe-zone.png` with the crop boxes drawn on it, and reports which view clips content. It's a pixel heuristic, not OCR — eyeball the preview for gradient covers. Warn only; it never blocks publishing. `--json` gives a structured verdict.
Use `ai-art` for unique anime-futuristic covers generated per-article via OpenAI image API (dall-e-3). Requires `[ai] provider = "openai"` and `OPENAI_API_KEY`. The cover contains only the article title, rendered as a stylish text overlay over a custom illustration.

### 3. Config `thumb_media_id`

Pre-upload an image to WeChat material library manually, put the resulting `media_id` in `moonpub.toml`:

```toml
[wechat]
thumb_media_id = "EmukC2rjB9X3nj6feGSEr..."     # from WeChat material library
```

**Priority:** frontmatter `cover` > config `thumb_media_id` > auto-generated cover. Once `cover` is set on an article, `ship` keeps using that image and does not replace it with a newly generated cover.

## Configuration

MoonPub reads credentials and settings from three sources, in priority order:
**environment variables > .env file > moonpub.toml**

### .env (recommended for API keys)

```env
WECHAT_APPID=wx***
WECHAT_SECRET=your_secret
MOONPUB_VAULT=/path/to/your/articles
```

Docker:

```bash
docker run --env-file .env -v ~/.config/moonpub:/root/.config/moonpub -v $(pwd):/articles moonpub ship article.md
```

### moonpub.toml

```bash
moonpub init
```

```toml
[articles]
root = "/path/to/your/articles"

[wechat]
appid = "wx..."
author = "Your Name"
theme = "geek"                 # default | warm | dark | geek | geek-black | blueprint | ai-lab | paper | magazine | notebook | classic | forest | sunset | ocean | mono | editorial | zen | newsletter | academic | cyber | letter | mist | gallery | moonlit | porcelain | fieldnote | monokai | dracula | nord | one-dark | gruvbox
account_type = "personal"     # personal | verified | service | wecom
auto_publish = false           # keep false for assisted/manual publish workflow
thumb_media_id = ""            # pre-uploaded cover image media_id (optional)

[footer]
enabled = true
variant = "community"          # community | minimal
title = "Join My Community"
description = "Welcome to all friends passionate about tech and curiosity."
rules = "· Introduce yourself with your real identity\n· Focus on tech, speak with substance\n· Respect every member, agree to disagree\n· No ads, keep it clean"
qrcode = "Context/assets/qrcode.png"
qrcode_note = "Follow my WeChat Official Account first, then scan the QR code to join.\nIf expired, reply \"join\" to get the latest."
follow_image = ""
follow_text = "Tap 👍 if you like this, tap 👆 to share with more readers."
divider = "— · —"

# `Context/assets/qrcode.png` is a non-scannable placeholder in this repo.
# Keep real QR images outside Git, point this value to a local untracked file,
# or leave `qrcode` empty to hide only the QR image.
# `variant = "minimal"` keeps only `follow_image` and `follow_text`.
# Empty `qrcode` only skips the QR image; community title/description/rules/QR note can still render.
#
# You can override the footer per article in frontmatter:
#   footer_variant: community
#   footer_qrcode: Context/assets/qrcode-group.png
#   footer_qrcode_note: "Follow my WeChat Official Account first, then scan the QR code to join.\nIf expired, reply \"join\" to get the latest."
# `footer_qrcode` is resolved relative to the articles root. Only point to a
# real local QR image outside this repo; the placeholder must not be used for
# an actual community ending.
# `footer_qrcode_note` can override the copy above the QR image per article;
# `\n` in a double-quoted value renders as a line break.

[blog]
kind = "zola"
root = "/path/to/blog"
# category = "Essays"  # optional; written as the blog category, omitted when unset

[template]
name = "Xunyue Pavilion Ending"  # optional; used by configure moban / ship

[ai]
provider = "deepseek"      # deepseek | openai
model = "deepseek-chat"    # optional, defaults per provider
# api_key = "sk-..."       # optional; prefer DEEPSEEK_API_KEY / OPENAI_API_KEY
```

### Article Typography Themes

`moonpub render` and `moonpub ship` use `[wechat].theme`, or per-article frontmatter `theme`, to style the rendered body. Current article themes:

| Theme | Best for |
|-------|----------|
| `default` | Clean general-purpose articles |
| `warm` | Essays and softer reading |
| `dark` | Short dark-accent pieces |
| `geek` | Technical posts and code |
| `geek-black` | Terminal-like dark technical posts and AI engineering notes |
| `blueprint` | Architecture reviews, system design, and protocol explainers |
| `ai-lab` | AI experiments, agent workflows, and product engineering notes |
| `paper` | Book notes and long-form reading |
| `magazine` | Opinion columns with stronger hierarchy |
| `notebook` | Notes, tutorials, and learning logs |
| `classic` | Serif book reviews and classic essays |
| `forest` | Calm long-form essays |
| `sunset` | Warm opinion pieces |
| `ocean` | Clear tutorials and explainers |
| `mono` | Focused black-and-white posts |
| `editorial` | Serif editorial essays with stronger openings |
| `zen` | Quiet reflective essays and slow reading |
| `newsletter` | Digest-style updates and weekly notes |
| `academic` | Research notes and structured arguments |
| `cyber` | High-contrast tech essays and launch posts |
| `letter` | Personal letters, opening notes, reflective prose |
| `mist` | Quiet life notes and subtle long-form reflections |
| `gallery` | Photo essays, life records, and visual posts |
| `moonlit` | Low-saturation moonlit openings and private collections |
| `porcelain` | Clean blue-gray long-form reading |
| `fieldnote` | Field notes, photo memories, walks, and factual life fragments |
| `monokai` | Monokai code palette for technical and geek-flavored posts |
| `dracula` | Dracula night palette for dark technical long-form |
| `nord` | Nord cool palette for restrained engineering notes |
| `one-dark` | One Dark editor feel for code-heavy articles |
| `gruvbox` | Gruvbox retro warm palette with terminal nostalgia |

Standard Markdown headings, lead paragraphs, paragraphs, inline highlight / strikethrough, blockquotes, dividers, figures with captions, tables, unordered / ordered / task lists, and triple-backtick code blocks are rendered with WeChat-compatible inline CSS.

You do not have to convert body images yourself: WeChat accepts jpg/png only, at most 1 MB per image. Before upload, `push` / `ship` rasterize SVG/SVGZ to 2x PNG (Mermaid diagrams, flowcharts and vector icons just work), take the first frame of gif/webp, and downscale + re-encode anything over 1 MB until it fits. Source files are never modified — conversion happens in a temporary file at push time, and `preflight` tells you which images will be converted.

## Browser Automation (CDP)

After `push`, WeChat drafts need manual settings: originality, tips, comments, source, preview. MoonPub assists with these repetitive steps via Chrome DevTools Protocol.

This is an assisted local workflow, not a bypass:

- You scan QR login yourself; MoonPub reuses your local browser session.
- MoonPub does not bypass captcha, review, permissions, or account restrictions.
- Final publishing remains a human decision in the WeChat backend.
- If WeChat changes the editor UI, automation steps are expected to soft-fail instead of blocking API draft creation.

First time — scan QR code once (opens browser):

```bash
moonpub login
```

Thereafter, when the saved session is still reusable, daily backend configuration runs headless. If the session is no longer reusable, headless commands fail fast with a recovery hint instead of waiting for an invisible QR code:

```bash
moonpub configure                    # All steps
moonpub configure zanshang chuangzuo # Specific steps
moonpub configure moban --headed     # Debug template insertion only
moonpub configure --headed           # Debug: visible browser + screenshots
moonpub configure --temporary-profile --headed  # Debug with an isolated one-off profile
moonpub step-test --temporary-profile --headed  # Full interactive test with an isolated profile
moonpub test-zanshang --headed       # Debug single step
```

If `[template].name` is configured in `moonpub.toml`, `configure` / `ship` will also try to insert that saved WeChat backend template before preview. If it is missing, the step is soft-skipped.

Docker: login on host, configure in container.

```bash
moonpub login   # On host
docker run --env-file .env -v ~/.config/moonpub:/root/.config/moonpub -v $(pwd):/articles moonpub configure
```

## Block Templates

Use `:::blockname` in Markdown for WeChat-optimized layout:

```markdown
:::book-info
title: Book Title
author: Author
cover: https://...
publisher: Publisher
rating: 8.1
:::

:::callout
label: Key Idea
The one thing you want readers to take away.
:::

:::steps
1. Step one description
2. Step two description
3. Step three description
:::

:::key-points
- Lead with the conclusion
- Support it with evidence
:::

:::pull-quote
source: Author or book

A sentence worth slowing down for.
:::

:::scene-card
label: On the Road
place: Under the trees
One honest moment from the day, before the longer reflection begins.
:::

:::meta-strip
date: 2026-07-03
place: Riverside trail
weather: Evening breeze
mood: Quiet
One factual note before the photos and reflection.
:::

:::photo-grid
- /photos/run-1.jpg | Trees after the rain
- /photos/run-2.jpg | The road back home
:::

:::closing-card
label: Until Next Time
Let the article land softly instead of ending abruptly.
:::

:::compact-links
- 01 | Short source title | Source｜short note | https://example.com/source
:::
```

20 blocks: `book-info` / `intro` / `callout` / `steps` / `summary` / `figure` / `checklist` / `key-points` / `pull-quote` / `cover` / `letter-card` / `scene-card` / `closing-card` / `compact-links` / `photo-grid` / `meta-strip` / `quote-card` / `divider` / `concept-card` / `emotion-card`

## De-AI (humanize)

Strips common AI writing patterns from your article:

```bash
moonpub humanize article.md
moonpub render --humanize article.md   # Combined
```

7-stage rule pipeline: filler phrases → AI vocabulary (cliché transitions deleted, not swapped) → parallelism breaking → modifier simplification → generic conclusions (removed with their punctuation) → em-dash cleanup → per-line punctuation cleanup

## All Commands

One line per command. Run `moonpub help <command>` for flags,
`moonpub help errors` for the full `error/v1` code list, or see
[docs/COMMANDS.md](docs/COMMANDS.md) (English) / [docs/COMMANDS_ZH.md](docs/COMMANDS_ZH.md)
for the full reference, behavior notes and `--json` output contracts.

### Getting started

| Command | What it does |
| --- | --- |
| `moonpub init` | Create a sample moonpub.toml |
| `moonpub doctor` | Check local readiness for first use |
| `moonpub workspace` | Summarize the workspace and suggest the next command |
| `moonpub status` | List articles in drafts, ready and published |
| `moonpub help` | Show the command list, one command's usage, or the error codes |
| `moonpub version` | Print the moonpub version |

### Writing

| Command | What it does |
| --- | --- |
| `moonpub new` | Scaffold an article with frontmatter and body template |
| `moonpub quote` | Turn one quote into a short article; add `--photos <dir>` for a facts-only photo collection (verbatim, no invented source) |
| `moonpub memoir` | Build a photo memoir article from a folder of images (EXIF time, facts-only captions) |
| `moonpub write` | Generate an article from an idea; the saved file always gets `ai_generated: true` in its frontmatter |
| `moonpub expand` | Expand reading notes into a full article; keeps the original frontmatter and writes `ai_generated: true`; `--suggest` writes a reviewable suggestion and diff instead of overwriting |
| `moonpub polish` | AI polish and de-AI-ify an existing article; the rewritten file gets `ai_generated: true`; `--suggest` writes a reviewable suggestion and diff instead of overwriting |
| `moonpub apply-suggestion` | Review a suggestion diff offline and optionally write it back with `--confirm` after base-hash verification |
| `moonpub humanize` | Strip AI writing patterns offline |
| `moonpub draft-from-inbox` | Turn Inbox source material into an editable draft; the generated draft gets `ai_generated: true` and minimal Inbox provenance (`draft_from`, `draft_action`, source locators) |

### Render & review

| Command | What it does |
| --- | --- |
| `moonpub render` | Generate HTML and draft.json from Markdown |
| `moonpub check` | Check that an article bundle has md / html / draft.json |
| `moonpub draft-audit` | Read-only draft review: source provenance, human `ai_reviewed` marker for AI-generated drafts and pre-publish bundle (no API, browser or write) |
| `moonpub preflight` | Read-only publish gate; `--strict` makes a failed check exit non-zero, `--links` additionally probes outbound links (warn only; off by default so the gate stays offline) |
| `moonpub health` | Sweep every article through preflight and list drafts waiting to publish; `--strict` fails on a hard error |
| `moonpub layout-audit` | Flag WeChat editor compatibility risks in rendered HTML |
| `moonpub layout-recipes` | List layout recipes and recommended themes |
| `moonpub preview` | Open the rendered HTML in your browser |
| `moonpub cover` | Generate a cover from article frontmatter |
| `moonpub cards` | Split an article into Xiaohongshu-style vertical cards + publish copy; `--png` screenshots them at 1080x1440 with the local Chrome; `--style classic/sunset/ocean/midnight` picks the card palette (three built-in gradient themes, colours only) |
| `moonpub photo-article` | Build Markdown photo articles grouped by EXIF capture time; facts-only captions with provenance manifest |
| `moonpub xhs-package` | Build a Xiaohongshu compliance package locally from a photo archive or from `cards --png` output (`--cards`); jpeg/png/webp → jpg, date/tag guards, off-platform link guards including bare domains (no scheme / `www.`), `--allow-terms` for context-dependent words, `--ai` (or `ai_generated: true` in the `--article` frontmatter, written automatically by the AI writing commands) marks AI-generated content and makes `xhs-publish --execute` refuse it (governance notice: no auto-publishing AI content; publish manually in the app with the AI declaration ticked); ad-law high-risk `copy_risk` hits also make `xhs-publish --execute` refuse (notice-level hits only warn), no login |
| `moonpub channels-package` | Build an offline WeChat Channels upload package from an existing video via ffprobe (spec + copy red-line checks, including bare domains; compliance.json records a non-blocking `copy_risk` block, and `channels-publish --execute` refuses any high-risk `copy_risk` hit before opening the browser); `--ai` writes `compliance.json.ai_declaration_required=true` and adds an AI-declaration step to the README SOP, and `channels-publish --execute` hard-refuses such a package before opening the browser (previews plan and print a warning; legacy packages default to false); never logs in, uploads or publishes |
| `moonpub channels-image-post` | Build an offline WeChat Channels image-post package from `cards --png` output or an image dir (count/aspect/GIF + copy red-line checks, including bare domains; compliance.json records a non-blocking `copy_risk` block for copy + short title, and `channels-publish --execute` refuses any high-risk hit before opening the browser); `--ai` writes `compliance.json.ai_declaration_required=true` and adds an AI-declaration item to the manual review checklist, and `channels-publish --execute` hard-refuses such a package before opening the browser; never logs in, uploads or publishes |
| `moonpub kuaishou-package` | Build a Kuaishou compliance package from local images/video: EXIF/GPS stripped, SHA-256 manifest, link (including bare domains)/contact/coordinate guard, AI-declaration mark; checks.json records a non-blocking `copy_risk` block, and `kuaishou-publish --execute` refuses any high-risk `copy_risk` hit before opening the browser (recorded hits merged with a fresh rescan of the filled description); `--ai` or `--article` frontmatter `ai_generated: true` writes `checks.json.ai_declaration_required=true` and `kuaishou-publish --execute` hard-refuses such a package before opening the browser (preview and `--probe` still run and print an extra warning line); fully offline, human publishes |
| `moonpub douyin-package` | Build a Douyin image-text compliance package from local assets: EXIF/GPS stripped, SHA-256 manifest, official image count/size spec + title max 20 chars hard gate (editor prompt) + content-chosen --music query + third-party-labelled caption/tag guards (links including bare domains); checks.json records a non-blocking `copy_risk` block, and `douyin-publish --execute` refuses any high-risk `copy_risk` hit before opening the browser (recorded hits merged with a fresh rescan of the title and caption.txt); `--ai` or `--article` frontmatter `ai_generated: true` writes `checks.json.ai_declaration_required=true` and `douyin-publish --execute` hard-refuses such a package before opening the browser (preview and `--probe` still run and print an extra warning line); fully offline, human publishes on creator.douyin.com |
| `moonpub package-all` | Build five offline platform packages (overall plan: `xhs` / `douyin` / `kuaishou` / `channels-image-post` / `bili`) from one article's `cards --png` directory and optional `publish-copy.md`; explicit flags win and sources are recorded, no title/body/tag fabrication, per-platform gates unchanged (`--allow-terms` only forwarded to xhs / channels); `--ai` or the article frontmatter `ai_generated: true` marks every package and records `manifest.json` `inputs.ai_generated`; writes `<out>/manifest.json` (`package-all/v1`) and a next-step `publish-all --material <out>` preview command (xhs/douyin/kuaishou/channels/bili; Kuaishou fills the form and stops before the manual publish click unless `--kuaishou-confirm-publish` is added; Bilibili posts a `bili images` dynamic from `--bili-package` whose receipt stays PackageReady until `mark-published`; bili packages record a non-blocking `copy_risk` block and `--bili-package --execute` refuses any high-risk ad-law hit (recorded hits merged with a fresh rescan of text.txt) before uploading; `--ai` / frontmatter `ai_generated: true` packages carry `ai_declaration_required=true` and the Douyin / Kuaishou / Bilibili publish lanes likewise refuse `--execute` before opening a browser or uploading, previews still plan and warn) |
| `moonpub douyin-publish` | Fill a `douyin-package` into the creator form in an independent browser profile: default plan-only, `--probe` read-only DOM check, `--execute` fills plus post settings (declaration, music from manifest.music or first default/popular item, hot topic derived from title/tags/caption with up to 3 queries preferring matches against the visible platform hot board, collection, topic tags; cover stays the default first image) but STOPS before publish; `--confirm-publish` posts for real (button hard-gate, waits for SMS/device verification, checks content manager) yet never claims Published without platform proof (selectors calibrated from a real-device run; see `help douyin-publish`). Runs headless by default; `--headed` shows the window to watch the run or scan the QR login once. `--execute` refuses any high-risk ad-law `copy_risk` hit (merges recorded hits with a fresh rescan of the title and caption.txt) before opening the browser. `checks.json.ai_declaration_required=true` AI-declared packages are refused the same way before the browser opens (the AI refusal precedes copy-risk; preview and `--probe` still run and print an extra warning line; publish manually on creator.douyin.com with the platform AI declaration ticked). Pass `--article` to gate on and record the unified publish ledger |
| `moonpub kuaishou-publish` | Fill a `kuaishou-package` into the creator form in an independent browser profile: default plan-only, `--probe` read-only DOM check, `--execute` uploads images/single video and fills title/body/up to 3 topics plus post settings that default to automatic when omitted — `--music <keyword\|auto\|none>` (adds the first search result; omitted/`auto`/`根据内容` tries up to 3 content-derived keywords, then falls back to the first default/popular track; `none`/`off` disables music), `--hotspot <keyword\|auto\|none>` (links the first match; omitted/`auto`/`根据内容` tries up to 3 content-derived keywords against the current platform hot board and links nothing when all miss, printing the board; `none`/`off` disables hot topics) and `--declare <text>` (e.g. `个人观点` → `个人观点，仅供参考`) — but STOPS before publish; `--confirm-publish` posts for real (button hard-gate, waits for SMS/device verification, confirms the modal if present, checks the video manager) yet never claims Published without platform proof. Runs headless by default; `--headed` shows the window to watch the run or scan the QR login once. The image-text flow (upload, description, publish click, manager-page check, music/hot-topic/declaration settings) was calibrated on a real Kuaishou account on 2026-12-16; selectors come from third-party open-source implementations (dreammis/social-auto-upload, huiguyy/kuaishou-fill) plus that calibration, and the video flow is not yet calibrated on a real account — run `--probe` first; see `help kuaishou-publish`. `--execute` refuses any high-risk ad-law `copy_risk` hit (merges recorded hits with a fresh rescan of the filled description) before opening the browser. `checks.json.ai_declaration_required=true` AI-declared packages are refused the same way before the browser opens (the AI refusal precedes copy-risk and `--declare` does not waive it; preview and `--probe` still run and print an extra warning line; publish manually on cp.kuaishou.com with the platform AI declaration ticked). Pass `--article` to gate on and record the unified publish ledger |
| `moonpub xhs-publish` | Auto-publish a compliance-checked Xiaohongshu note; `--probe` is a read-only DOM check (RISK: see `help xhs-publish`; verified-vs-unverified list in `docs/XHS_PUBLISH_ZH.md`). `--execute` refuses `--ai` packages and high-risk ad-law copy (re-scanned from each `note.md`, not only `checks.json`). Pass `--article` to gate on and record the unified publish ledger |
| `moonpub xhs-analyze` | Read-only diagnosis of your own Xiaohongshu account: note metrics (views / likes / collects / comments / shares), publish-hour and title-length buckets, top notes; never clicks a publish control |
| `moonpub xhs-skill-upload` | Upload a local Agent Skill (a directory with `SKILL.md`, or a `.zip`) to Xiaohongshu RedSkill; dry-run by default (local validation + deterministic zip, no browser), `--execute` drives the real two-step upload page and clicks publish; success is only the page toast and never claims review approval; skill name / intro / details are rescanned for high-risk ad-law wording (`copy_risk_high`), and name / intro / details / tags for off-platform diversion and contact details (`diversion_hits`, same shared scanner as `xhs-longform`): dry run warns, `--execute` refuses before opening the browser |
| `moonpub douyin-article` | Fill a Markdown article into the Douyin creator centre Article (long-form) editor: dry-run by default (renders Markdown to tiptap HTML, checks title 30 / summary 30 / body 20000 characters / up to 5 topics and local image + cover files), `--execute` opens the Article page, writes title/summary/body, inserts body card images through the toolbar image picker, uploads the cover and optional head image, confirms each exact `#topic` tag, picks reading-friendly popular music by default (`--music auto`: article-theme queries, high-tempo styles excluded, ranked by calm keywords + Douyin usage count + 1-3 min duration; `--music <keywords>` for custom terms, `--music none` to skip; a failed music step fails the run) and re-reads the form, then STOPS before publish; `--confirm-publish` (only with `--execute`) clicks the real publish button and checks the content-manage page; the receipt never claims Published (unified ledger records at most PackageReady); uses the Douyin profile `~/.config/moonpub/douyin-chrome-profile` (set `MOONPUB_DOUYIN_PROFILE_DIR` for a second Douyin account); every preview rescans the title/summary/body/topics for ad-law wording and lists high-risk hits in `copy_risk_high`, and `--execute` refuses any remaining high-risk hit before opening the browser (notice-level hits only warn); article frontmatter `ai_generated: true` (written automatically by the AI writing commands) still previews with a warning and reports `ai_generated=true`, and `--execute` refuses before opening the browser (checked before the copy-risk refusal) — publish manually in the Douyin creator centre and tick the platform AI declaration; the same fields are also rescanned for off-platform diversion and contact details (`plan.diversion_hits`, shared `src/diversion.rs` word list + bare domains), refused on `--execute` after the copy-risk check and before opening the browser |
| `moonpub xhs-longform` | Publish a Markdown article to Xiaohongshu as a long-form note through the write-long-form file import editor; dry-run by default (cleans Markdown, checks title/description limits, warns on high-risk ad-law copy and lists it as `copy_risk_high`, warns and reports `ai_generated=true` when `--ai` or frontmatter `ai_generated: true` declares AI-generated content — the AI writing commands write that flag automatically, warns and lists off-site diversion / contact info (links, bare domains, WeChat / QR-code / phone wording) as `diversion_hits`), `--execute` refuses declared AI content, high-risk copy and diversion hits before the ledger or browser, passes the Xiaohongshu ledger, imports the cleaned `.md` via CDP and clicks publish; success is only positive page evidence and the unified ledger keeps an earlier Xiaohongshu URL while putting the long-form URL in detail |

### Publish & platform backends

| Command | What it does |
| --- | --- |
| `moonpub login` | One-time WeChat backend login by QR scan |
| `moonpub wechat-health` | Check whether the saved browser session is reusable; read-only local session metadata by default, `--headed` runs the browser probe; also prints the local whitelist diagnosis |
| `moonpub channels-doctor` | Read-only check of WeChat Channels login state (no auto-publish) |
| `moonpub channels-publish` | Channels: `--probe` read-only DOM probe; `<package-dir>` offline plan (carries `ai_declaration_required` and warns when the package is AI-declared); `<package-dir> --execute` opt-in auto-publish (calibration gate + publish-button safety; `--execute` refuses before opening the browser on `ai_declaration_required=true` — ordered before the copy-risk refusal — or on any high-risk `copy_risk` hit, from compliance.json or a fresh rescan of copy.txt/title.txt). Pass `--article` to gate on and record the unified publish ledger |
| `moonpub push` | Push a draft, write .media_id, move the bundle to ready/; AI-generated/assisted articles (`ai_content: generated\|assisted`, legacy `ai_generated: true` counts as generated) without `wechat` in `ai_declared` are hard-refused before render/token/browser (AI refusal ordered before copy-risk; other platforms' declarations do not substitute); declared AI content pushes as a draft with a warning to tick the platform declaration manually, auto_publish on a non-personal account still refuses AI content and high-risk ad-law copy, `ai_content: human` is never blocked and unmarked articles only get a reminder |
| `moonpub publish` | Generic publish entrypoint |
| `moonpub wechat-image` | Post local images as a WeChat image message (贴图), draft + phone preview by default; cookie mode currently fails clearly with `cookie_auth_unsupported` before any token call; `--title` and `--text` are rescanned for high-risk ad-law wording before any token call — `--publish` refuses, draft-only warns and `--json` reports `copy_risk_high[]` (notice-level hits only warn); `--ai` declares AI-generated content: `--publish` refuses before any token call (ordered before copy_risk), while draft-only runs succeed, print a warning, report `ai_declaration_required` in `--json` and write a `.draft.meta.json` sidecar |
| `moonpub update-draft` | Re-push updated HTML to an existing WeChat draft; never refuses on wording, but reports high-risk ad-law hits in title / digest / body and frontmatter `ai_generated: true` as a warning (never mass-publishes) |
| `moonpub ship` | Cover + render + push + configure + export in one go; `--ai` polishes first and writes the article back with `ai_generated: true` in its frontmatter; AI-generated/assisted articles without `wechat` in `ai_declared` refuse before cover generation or any network call (AI refusal ordered before copy-risk; `ship --ai` needs `ai_declared: wechat` in frontmatter first), declared AI content ships as a draft with a manual-declaration warning and auto-publish still refuses it |
| `moonpub configure` | Configure 原创 / 赞赏 / 留言 / 创作来源 and preview-send |
| `moonpub step-test` | Interactive browser automation test |
| `moonpub test-zanshang` | Test the 赞赏 (reward) step only |
| `moonpub test-chuangzuo` | Test the 创作来源 (creation source) step only |
| `moonpub test-yulan` | Test the backend preview-send step only |
| `moonpub publish-tupian` | Publish one newspic draft from the backend 贴图 tab; refuses before opening the browser when `--title` or a local same-title `.moonpub/wechat-image` draft has high-risk ad-law wording (notice-level hits only warn), or when a same-title `.draft.meta.json` sidecar declares `ai_declaration_required` (`wechat-image --ai`; `--force` does not bypass it, ordered before copy_risk) |
| `moonpub inspect-tupian` | Inspect one newspic draft (read-only: settings, images, preview receipt) |
| `moonpub list-drafts` | List all drafts with media_id and title |
| `moonpub delete-draft` | Delete a draft by media_id |
| `moonpub mark-ready` | Move a bundle to Articles/ready |
| `moonpub mark-published` | Mark an article as published on a platform (default `wechat`, which also moves the bundle to Articles/published) and record it in the unified publish ledger |
| `moonpub publish-status` | Cross-platform publish matrix for every article or one article: what is published, package-ready, previewed, or not published yet; WeChat falls back to Articles/published when the ledger is empty (`--json` for publish-status/v1) |
| `moonpub publish-all` | Unified publish across platforms: skips already-published and package-ready entries, plans or runs (`--execute`) the rest, and reports per-platform results and ledger states; `--material <dir>` derives package inputs from `package-all`'s `manifest.json`, `--xhs-longform` / `--douyin-article` import the article directly (`--xhs-longform` refuses `--execute` when the article frontmatter declares `ai_generated: true` or the title/description/tags/body trips the diversion or copy-risk gates; `--douyin-article` likewise refuses `--execute` on frontmatter `ai_generated: true`, copy-risk hits or diversion hits, with the AI refusal checked first), `--twitter-media` with `--twitter-text` / `--twitter-text-file` runs the X lane (inheriting its copy-risk gate), and `--youtube-video` with `--youtube-title` / `--youtube-desc` / `--youtube-privacy` runs the YouTube upload lane (inheriting its copy-risk gate); `--explain` prints the per-platform plan (action, rule code, reason) without executing even with `--execute` (`--json` for publish-plan/v1, otherwise publish-all/v1) |
| `moonpub feedback` | Post-publish loop: `add` records metrics, `list` shows the latest snapshot per article and platform, `report` reviews platform averages and top articles (`--window 7d\|30d` adds growth between the first and last snapshot inside the window), `brief` checks an article before publishing, and `sync-xhs <report.json>` imports an `xhs-analyze --json` report by ledger note id (`--match-title` opts into title fallback, `--apply` writes, same UTC day is skipped; no browser, no platform write) |
| `moonpub archive` | Archive handoff to an Obsidian vault: `plan` scans source-traceable entries, validates frontmatter and broken links, and writes a sealed plan to `<articles>/.moonpub/archive-plan-*.json`; `apply --plan <file> --yes` re-verifies the seal, writes marker-delimited archive copies (`lifecycle: 存档` + `archived_from`) and records idempotency keys in `_archive_manifest.json` so re-applying never grows it or overwrites existing targets (without `--yes` it exits 2 with an `action: refused_needs_confirmation` envelope and writes nothing); `verify` is read-only and reports missing fields, broken links and duplicates (`--json` for archive-plan/v1, archive-result/v1, archive-verify/v1; every knowledge JSON envelope carries `schema`/`version`/`action`/`next_command`/`requires_confirmation`/`redacted`). Target directories follow the built-in category map, overridable with `MOONPUB_KNOWLEDGE_VAULT` / `MOONPUB_KNOWLEDGE_MAP` |
| `moonpub retention` | Source-vs-derived retention triage: `scan` classifies local artifacts into git / obsidian / discard / manual from one ordered policy table (each keep carries a closed-set reason), protects anything referenced by markdown links, the publish ledger or feedback records, hints at credential files without ever deleting them, skips dataless cloud placeholders, and writes a sealed report to `<articles>/.moonpub/retention-report-*.json`; when the publish ledger is untrusted (legacy format / broken chain / unreadable) scan fails closed by recording `ledger_warning` and downgrading every discard candidate to `manual` (`basis: manual.ledger-untrusted`) instead of failing the whole scan; `apply --report <file> --yes` re-verifies the seal, re-checks references and deletes only due discard items (without `--yes` it exits 2 with `action: refused_needs_confirmation` and writes nothing; `--json` for retention-report/v1, retention-result/v1) |
| `moonpub loop` | Input→output→archive→review→optimize→refactor lifecycle loop: `status` computes six stage records plus breaks (`published_without_feedback`, `lesson_without_guard`) from the local ledger, feedback, archive manifest and vault lessons; `review --window 7d\|30d` previews a feedback review (each record carries `observed_at` and `missing`; `--write` saves it under the vault review dir); `advice` lists candidates graded `suggested` or `watch` (`--json` for loop/v1, loop-review/v1, loop-advice/v1) |
| `moonpub export` | Generic export entrypoint |
| `moonpub youtube` | Publish a video to YouTube: the official Data API v3 when the OAuth credentials exist, the Studio upload page on a dedicated Chrome profile otherwise (DRY RUN by default; high-risk ad-law wording in the title / description / tags warns on the dry run and refuses `--execute` before credentials are read or a browser opens; `--article` frontmatter `ai_generated: true` warns on the dry run and refuses `--execute` before credentials or browser, ordered before copy-risk) |
| `moonpub twitter-publish` | Post text plus up to 4 images or 1 video to X (Twitter) through x.com/compose/post in a dedicated Chrome profile: dry-run by default, `--probe` read-only DOM snapshot, `--execute` posts for real; runs headless by default and `--headed` shows the window for the first login, to watch, or to hold it open for manual review; text capped at 280 weighted characters, images and video cannot be mixed; receipt records Published only when the `CreateTweet` response carried a tweet id and the readback matched. Pass `--article` to gate on and record the unified publish ledger, and to carry frontmatter `ai_generated: true` (dry-run warns and sets `ai_generated=true`, `--execute` refuses before ledger or browser, ordered before copy-risk); high-risk ad-law wording in the text is reported as `copy_risk_high` on the dry-run and refuses `--execute` before the browser opens |

`moonpub youtube` picks its own route: with `YOUTUBE_CLIENT_ID` +
`YOUTUBE_CLIENT_SECRET` + a refresh token it uses the official YouTube Data API
v3, without them it falls back to the Studio upload page. `youtube status` makes
no request at all and never prints a credential value; `youtube auth` runs the
consent flow against a localhost callback and saves the refresh token to
`~/.config/moonpub/youtube-oauth.json` (mode 0600). `youtube upload` is a dry
run until `--execute`, and `--privacy` defaults to `private`. The browser lane
runs headless by default (`--headed` opens a visible window for the first login
or manual review) and fills title and description only — `--tag` values are
written by the API lane, not by the Studio automation yet. It never presses
Publish for `--privacy public`, even with `--execute` — the Studio page
structure has not been measured on a real account, so it fills the fields and
stops before the button. High-risk ad-law wording in the title, description or
tags (same scanner as `xhs-publish`) is listed in the dry run's `warnings:`
section; `--execute` (including `publish-all --youtube-video ... --execute`)
refuses with a local build failure before credentials are read or a browser
opens, while `notice`-level hits only warn.

`moonpub feedback` closes the loop between publishing and the next draft. Spotted
metrics are entered by hand after you check the platform backend: records are
append-only JSONL at `<articles>/.moonpub/feedback.jsonl`
(`MOONPUB_FEEDBACK_PATH` overrides it), keyed by `(slug, platform)` and linked to
the unified publish ledger — when `--url` is omitted, `add` inherits the ledger
URL. `list` and `report` use only the newest snapshot per article and platform.
Missing metrics stay unknown instead of counting as zero, so a record without
views does not inflate the engagement rate; interactions are likes + collects +
comments with shares tracked separately. Run
`moonpub feedback add <article.md> --platform xhs --views 1200 --likes 30 --comments 5`
after publishing, `moonpub feedback report` when planning the next round, and
`moonpub feedback brief <article.md>` before publishing again. Process
experience is recorded separately with `moonpub feedback lesson add`
(what changed / why / outcome / next-time rule, no metric required) into
append-only `<articles>/.moonpub/publish-lessons.jsonl`; `brief` reflows the
lessons applicable to the target platform (platform rules first, general
rules next) so rules like "Douyin image posts must carry music" show up
automatically next time.

### Import & research

| Command | What it does |
| --- | --- |
| `moonpub fetch` | Fetch a WeChat article (headless Chrome) or a public http/https page (cookie-free GET + offline extraction) and extract title, author and body; never logs in, sends cookies, bypasses access controls or executes JavaScript |
| `moonpub intake` | Import Feishu minutes, photos or an archived video transcript into the Obsidian Inbox |
| `moonpub radar` | Store and analyze platform trend samples (including low-follower burst ranking) |
| `moonpub extract` | Unpack a public link or local media into metadata, transcript, cover/video/audio, optional AI summary / hooks / script / translation / OCR, optional offline `--blueprint` beat-slot remake blueprint, `--check-blueprint` filled-copy validation, `--export-cards` cards-source export, `--export-brief` writing-brief export and `--contact-sheet` ffmpeg keyframe tile preview (no watermark removal or access-control bypass) |
| `moonpub bili` | Read bilibili search / popular / video detail, read your own creator stats, submit a video, post an image dynamic or a long-form article (dry-run by default); `--execute` hard-refuses high-risk ad-law copy hits (superlatives / effect promises), off-platform diversion / contact-detail hits on `bili article` (including `--draft-only`, shared diversion word list) and frontmatter `ai_generated: true` on `bili article` before reading credentials or touching the network (order: AI declaration, copy-risk, diversion) |
| `moonpub xhs-keywords` | Read Xiaohongshu search suggestions for a seed keyword; read-only, never logs in, opens a real browser window on a throwaway Chrome profile; tags each suggestion locally by sentence pattern, and a word that matches no pattern stays `unknown` |
| `moonpub wiki import` | Import the IDE repowiki export into `docs/wiki/` as committable Markdown |

`moonpub fetch <url>` reads one public article: WeChat links still go through headless Chrome, while ordinary http/https pages use a cookie-free GET and an offline HTML reader (`title` / `author` / `body`). It never logs in, sends cookies, bypasses paywalls/anti-bot checks or executes JavaScript; pages over 8 MiB, non-UTF-8 responses and JS-only apps fail with a clear error.

`moonpub extract` is a local-first unpacker inspired by DouSnap: remote links
go through a locally installed `yt-dlp` for public metadata, subtitles, cover,
video and audio; local inputs accept images, image folders, video/audio files
and `.srt` / `.vtt` / `.md` / `.txt` transcripts. Local ASR only starts when
`--whisper-model <path>` (or `WHISPER_MODEL`) is set; AI outputs (`--ai`,
`--summary`, `--hooks <n>`, `--script`, `--translate <lang>`, `--ocr`) are
opt-in and use the configured `[ai]` channel. Outputs go to `--out` or
`output/extract/<slug>/` (metadata / manifest `extract/v1` / README /
transcript / assets / AI files), AI copy is scanned for high-risk ad-law words
as warnings only, and the command never removes watermarks or bypasses access
controls. `--blueprint` runs pure offline rules (no AI call) to also write
`blueprint.json` / `blueprint.md` (`extract-blueprint/v1`): one beat slot per
transcript cue with estimated end time and suggested char budget, an empty
`new_text` that is never auto-filled from reference wording, explicit
`not_recovered` gaps and a review checklist. `--check-blueprint <blueprint.json>`
validates filled `new_text` slots offline (unfilled slots, high-risk ad-law words,
diversion terms are errors; char budget, context words and >=12-char reference overlap
are warnings; `--strict` exits non-zero on errors only). `--export-cards <blueprint.json>`
reuses that gate and exports a `moonpub cards` input Markdown with one beat per card
(first beat as intro/cover, remaining as `## 第 N 拍` sections); `--declare-ai` writes
`ai_generated: true` into frontmatter without calling AI, and `--title` overrides the
card title. `--export-brief <blueprint.json>` reuses the same gate to export a Markdown
writing brief (`<blueprint>.brief.md` by default) with each filled beat, its char budget
and reminders, without echoing `ref_text`; feed it to `moonpub draft-from-inbox` or copy
it into `moonpub write`. `--contact-sheet` uses local `ffmpeg` on a local video (or a remote link with
`--media video`) to write `contact-sheet.png` (tile grid, default 9 frames,
`--sheet-frames 1..=16`) and `contact-sheet.md` (approximate timestamp per tile) for human
review of visual gaps; it only samples frames and never removes watermarks or bypasses
access controls. Try:

```bash
moonpub extract https://v.douyin.com/abc --media cover --ai --out output/extract/demo
```

`moonpub wiki import` reads the Markdown half of the IDE's repository wiki (`.qoder/repowiki/zh/content`, gitignored because the export carries a managed
index and a `last_commit_id` that goes stale) and writes one page per export
page under `docs/wiki/`. Every page records the blake3 hash of each file it
cites, `file://` links are rewritten to repo-relative links, and anything you
write after the `<!-- wiki:end -->` marker survives the next import. Pass
`--from <dir>` / `--out <dir>` to move either side, `--dry-run` to print the
report without writing.

`moonpub bili` talks to bilibili's **web** endpoints, not the official open
platform: the official submission API needs a company account, and a third-party
bilibili API collection was taken down in 2026-01. Public reads need no
credentials; `whoami` / `stat` / `submit --execute` / `images --execute` read
`BILI_COOKIE`. `bili submit` and `bili images` send nothing unless you pass
`--execute`. `--execute` rescans the copy that would actually be sent (`submit`: title / desc /
tags; `images`: dynamic text; `article`: title + body Markdown) and hard-refuses any
`high-risk` advertising-law hit before reading credentials or touching the network, while
`notice`-level hits only warn. Account risk is yours.

WeChat publish paths share one ad-law `copy_risk` gate (`src/copy_risk.rs`): `push` /
`ship` rescan the effective title, non-empty digest and body Markdown, and when
`[wechat] auto_publish` is active on a non-personal account a `high-risk` hit refuses
with `AppError::BuildFailed` before any token call (`ship` refuses even before cover
generation); draft-only runs succeed and append a warning, and `update-draft` only
warns. `wechat-image` rescans `--title` and `--text` (`--publish` refuses, draft-only
warns and lists `copy_risk_high[]` in `--json`), while `publish-tupian` rescans
`--title` plus local same-title `.moonpub/wechat-image` drafts before opening the
browser. `notice`-level hits only warn. When `wechat-image --ai` declares the image message
contains AI-generated content, `--publish` refuses before any token call (ordered before
copy_risk), while draft-only runs succeed, print a warning and write a
`.moonpub/wechat-image/<stem>.draft.meta.json` sidecar; `publish-tupian` refuses before opening
the browser on a same-title AI sidecar (`--force` does not bypass it), so publish manually in the
WeChat backend and tick the platform AI declaration.

### Integration & release

| Command | What it does |
| --- | --- |
| `moonpub capabilities` | List built-in targets with risk and capability metadata |
| `moonpub mcp-config` | Print the local MCP client config and AI assistant setup prompt (read-only, offline) |
| `moonpub workflow-registry` | List workflow contracts for plugins, apps and agents |
| `moonpub wechat-checklist` | Read-only checklist for positioning, title and read-through |
| `moonpub evidence-status` | Check required release evidence files |
| `moonpub release-check` | Aggregate release gate status from docs and evidence |

Global flags (before the command): `--articles <path>` / `--config <moonpub.toml>` / `--json`.

## Development

```bash
cargo fmt
cargo clippy --all-targets --all-features --tests --benches -- -D warnings
cargo nextest run
```

Use `cargo nextest`, not `cargo test`.

## Architecture

- Zero AI dependencies — all transformations are deterministic
- CLI parsing: `src/cli.rs`
- Configuration: `src/config.rs`
- Article / frontmatter helpers: `src/article.rs`
- WeChat API client: `src/wechat.rs` (ureq, no SDK)
- Markdown → HTML: `src/markdown.rs`
- Block templates: `src/illustrate.rs`
- CDP automation primitives: `src/cdp.rs`
- Editor automation steps: `src/publish_steps.rs`
- Browser automation orchestration: `src/publish.rs`
- De-AI pipeline: `src/humanize.rs`
- Cover generation: `src/cover.rs`
- All styles inline CSS, WeChat-compatible

## Contributing

PR-first workflow. Branch from `main`, keep changes focused, run `cargo clippy && cargo nextest run`, push and open a PR. See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

MIT

## References

- Business model and boundaries: [docs/SPONSORSHIP.md](docs/SPONSORSHIP.md) (English) / [docs/SPONSORSHIP_ZH.md](docs/SPONSORSHIP_ZH.md) (Chinese)
- Engineering lessons from LoopForge (Chinese): [docs/LOOPFORGE_LESSONS_ZH.md](docs/LOOPFORGE_LESSONS_ZH.md) — what to borrow, what to refuse, what landed
- Launch narrative and progress: [docs/LAUNCH_READY_ZH.md](docs/LAUNCH_READY_ZH.md), [docs/LAUNCH_PLAN_ZH.md](docs/LAUNCH_PLAN_ZH.md), [docs/LAUNCH_ARTICLE_ZH.md](docs/LAUNCH_ARTICLE_ZH.md)
- Command-level behavior, JSON contracts and not-yet-command ideas: [docs/COMMANDS.md](docs/COMMANDS.md) / [docs/COMMANDS_ZH.md](docs/COMMANDS_ZH.md)
- External projects MoonPub draws principles from (Khoj, Identity Skill, hand-drawn PPT, AstrBot, Horizon, and more): see the "Documented ideas" section of [docs/COMMANDS.md](docs/COMMANDS.md)

## Contributors

<!-- ALL-CONTRIBUTORS-LIST:START - Do not remove or modify this section -->
<!-- prettier-ignore-start -->
<!-- markdownlint-disable -->
<table>
  <tbody>
    <tr>
      <td align="center" valign="top" width="14.28%"><a href="https://github.com/qiaopengjun5162"><img src="https://avatars.githubusercontent.com/u/124650229?v=4?s=100" width="100px;" alt="Paxon Qiao"/><br /><sub><b>Paxon Qiao</b></sub></a><br /><a href="https://github.com/qiaopengjun5162/moonpub/commits?author=qiaopengjun5162" title="Code">💻</a> <a href="#doc-qiaopengjun5162" title="Documentation">📖</a> <a href="#ideas-qiaopengjun5162" title="Ideas">🤔</a> <a href="#projectManagement-qiaopengjun5162" title="Project Management">📆</a></td>
    </tr>
  </tbody>
</table>
<!-- markdownlint-restore -->
<!-- prettier-ignore-end -->
<!-- ALL-CONTRIBUTORS-LIST:END -->
