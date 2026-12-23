# MoonPub Known Limits and Boundaries

This document is not a disclaimer. It writes down the real boundaries so that "thought it was a bug, but it was actually a design choice" feedback is reduced.

## WeChat-side limits

- No automatic final publish: `ship` / `push` / `configure` only push the article to a WeChat draft and assist with backend configuration. The final publish button must be clicked by the user.
- Does not bypass QR scan, captcha, or review: `moonpub login` saves a browser session, but sessions expire and WeChat may require re-scanning or verification.
- Browser automation may soft-fail when the WeChat backend UI changes: original statement, reward, comments, creation source, and preview-send steps are designed to soft-fail without blocking the main draft-creation flow.
- IP whitelist (AppID / AppSecret mode): the current public egress IP must be added to the WeChat Official Account IP whitelist; proxy / mobile network egress drift causes `invalid ip` errors.
- Cover / body image format: WeChat is sensitive to image MIME, dimensions, and content; non-real images, oversized or undersized files may be rejected.

## Plugin-side limits

- The Obsidian plugin is only a CLI entry point, not an independent publisher; the MoonPub CLI must be installed locally and its executable path configured.
- The plugin does not automatically sync Obsidian settings to the CLI config; `Articles root directory` and `WeChat preview recipient` must be filled in the plugin settings separately.
- The Community Marketplace release is pending; BRAT or manual install is recommended for now.

## Local-side limits

- AI writing is not the core path: `write` / `expand` / `polish` / `ship --ai` require a DeepSeek / OpenAI API key, and the result must be reviewed by a human.
- Photo visual analysis (`--analyze-images`) needs human verification: image analysis results are written back to Inbox with a "needs human verification" label and do not automatically advance to a WeChat draft.
- Markdown rendering is constrained by the WeChat editor: WeChat strips some HTML tags and styles; `layout-audit` helps check but cannot cover all editor behaviors.
- `preflight --links` is a heuristic, not an authoritative verdict: outbound reachability depends on the other side's rate limiting, its WAF and your own egress, so the same article can classify differently from run to run (the second run on this machine reported a live `https://example.com/` as `unreachable`). That is exactly why the check only ever **warns** — `--strict` never exits non-zero because of it. `x.com` / `twitter.com` / `t.co` and loopback hosts are skipped without being contacted (they answer scripted requests with challenge pages, so probing them manufactures fake dead links), at most 50 links are probed per article and the skipped count is reported — something never probed has no verdict.

## X (Twitter)-side limits

- Browser lane only: `twitter-publish` drives the x.com composer in a dedicated Chrome profile (`~/.config/moonpub/twitter-chrome-profile`); there is no official API lane and no offline package today.
- Login and captcha are not bypassed: the browser runs headless by default and fails fast when the session is missing; use `--headed` to sign in or watch the run. MoonPub never solves captchas or 2FA for you.
- Selectors track a 2026-12 DOM snapshot of x.com and have not been re-verified with a real `--execute` run: run `--probe` first (read-only, output under `MOONPUB_TWITTER_PROBE_DIR`, default `/tmp/moonpub-twitter-probe`), and expect breakage when x.com changes.
- One tweet per run: up to 280 weighted characters (CJK 2, Latin 1, URL 23), and either up to 4 images or exactly 1 video — mixed media is rejected.
- `published` is recorded only when a `CreateTweet` response returns a tweet id that read-back confirms; otherwise the ledger keeps `package_ready`. `publish-all` runs the same browser lane via `--twitter-media` plus `--twitter-text` / `--twitter-text-file`; `package-all` still produces no X package.

## Feedback-side limits

- `feedback sync-xhs` does not open a browser and does not write to any platform. It reads an already-exported `xhs-analyze --json` file, so stale numbers stay stale — run `xhs-analyze` first when you want fresh metrics.
- Matching is ledger-first: the note id in the xhs publish URL is the only strong key. `--match-title` opts into normalized-title fallback, which can be ambiguous when two articles share a title; every fallback match is labelled `title` in the output and JSON so it can be reviewed.
- Unmatched notes are reported, never guessed or written. A report with no ledger entries produces zero snapshots, not empty records.
- Growth (`feedback report --window`) needs at least two snapshots for the same (slug, platform) inside the window. One snapshot is not growth and is reported as insufficient sample, never as 0.
- Only xhs has a read-only metrics exporter today. Bili / YouTube / WeChat have no equivalent in `sync-xhs`; their feedback still goes in through `feedback add`.

## Feedback

When you hit a problem:

1. Run `moonpub doctor` and `moonpub preflight <article.md>` first (local: it does not reach WeChat, and without `--links` it makes no outbound request at all).
2. Check `docs/ENGINEERING_LESSONS.md` (English) / `docs/ENGINEERING_LESSONS_ZH.md` (Chinese) for a recorded similar issue.
3. Still have questions? Open a GitHub Discussion or Issue.
