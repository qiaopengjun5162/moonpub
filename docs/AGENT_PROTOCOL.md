# MoonPub Agent / App Entry Protocol

This document answers one question only:

**If you are not exposing the CLI directly to humans, but wiring MoonPub into an Obsidian plugin, local app, agent, or automation script, which commands should you read first and in what layers?**

The goal is not to relist all commands, but to converge the currently stable high-level entries into a clearer protocol.

## One-sentence principle

If all you need is "which commands are available", start with Layer 0 `help --json`. It is a capability list, not runtime state.

Priority from high to low:

1. `doctor --json`
2. `workflow-registry --json`
3. `evidence-status --json`
4. `release-check --json`
5. `workspace --json`
6. `layout-recipes --json`
7. `status --json`
8. `check <article.md> --json`
9. `preflight <article.md> --json`
10. Concrete action commands: `preview` / `push` / `draft-from-inbox` / `intake feishu ... --draft`
11. `capabilities --json`

That means:

- Check whether the local environment can start, especially on plugin homepage or first open
- Read MoonPub's built-in workflow contracts before guessing paths from README or terminal text
- Read release / first-run evidence gaps before writing "implemented" as "verified"
- Judge which entry the whole workspace should take
- Read layout recipes and theme groups before duplicating theme metadata in upper layers
- Judge what is in the current pool
- Judge what a specific article is missing
- Run a read-only pre-publish quality gate
- Finally execute concrete actions

## Success payloads (`schema_version`)

Every command's structured JSON output carries a top-level `schema_version`
string, so a caller can branch before reading the rest of the fields:

- `check/v1`, `preflight/v1`, `preview/v1`, `push/v1`, `draft-from-inbox/v1`
- `intake-feishu/v1`, `intake-photos/v1`, `intake-video/v1`
- `evidence-status/v1`, `release-check/v1`, `workflow-registry/v1`
- `wechat-checklist/v1`, `layout-recipes/v1`, `layout-audit/v1`
- `doctor/v1`, `wechat-health/v1`, `channels-doctor/v1`, `channels-package/v1`, `channels-image-post/v1`, `workspace/v1`, `status/v1`
- `help/v1` (registry pages) and `capabilities/v1` (target metadata)

A version bump means the payload shape may have changed; treat an unknown
`schema_version` the same way you treat an unknown `error.code`.

## Failure contract (`error/v1`)

Every command keeps two invariants on failure: a non-zero exit code and a
human-readable message on stderr. The exit code is not just "non-zero": it
follows sysexits semantics per failure class (see `error.exit_code` below), and
text mode and `--json` mode exit with the same number. What stdout carries
depends on how the command was called:

- Without `--json`: stdout stays empty (unchanged text-mode behavior).
- With `--json` (leading or trailing): stdout carries exactly one `error/v1`
  object, so an agent can branch on a stable code instead of parsing stderr.

```json
{"schema_version":"error/v1","ok":false,"command":"preflight","error":{"code":"preflight_gate_failed","message":"preflight gate failed: 1 check(s) failed","exit_code":1,"first_check":"先读门禁报告里失败的具体项，按 next_step 补证据/产物，不要跳过门禁。","lesson":{"doc":"docs/ENGINEERING_LESSONS_ZH.md","heading":"微信摘要 120 字上限被当成 120 字节：preflight 报 pass，draft.json 只剩 40 字"}},"cause_chain":[],"next_step":"moonpub render a.md"}
```

- `error.code` is the stable discriminator (`unknown_command`, `missing_value`,
  `preflight_gate_failed`, `push_failed`, `io_error`, `internal_error`, ...).
  Rename a code only with a schema version bump. **Do not hard-code a list of
  codes**: the complete vocabulary is published at runtime by
  `moonpub --json help errors` (and as `error_codes[]` in Layer 0 `help --json`),
  so a new code never requires guessing or re-reading prose docs. There are 42
  codes today, including the 40164-specific `wechat_ip_whitelist_blocked` and the
  config-validation `invalid_config` (both exit `78`).
- `error.message` is the same human text printed to stderr.
- `error.exit_code` is the number the process actually exits with, from the same
  source as `$?` (`ErrorCode::exit_code()`). Semantics follow sysexits: `2` usage
  error (fix the command line or the flag value), `65` data error (fix the file
  contents), `66` no input (produce the missing artifact first), `69` service or
  environment unavailable (local Chrome missing, and so on), `77` permission /
  login state (log in again), `78` configuration (fix `.env` / `moonpub.toml`),
  `cookie_auth_unsupported`, and the 40164-specific
  `wechat_ip_whitelist_blocked` (`retryable=false`, never auto-retried);
  everything else is `1`. **A specific code is only assigned when the class is
  unambiguous**: `io_error` / `push_failed` / `bili_api` each cover several causes
  (missing file vs permission denied, rate limit vs rejected signature) and stay
  at `1` — a specific code there would tell callers to retry or to change
  configuration when neither is the right move. Adding a field does not bump the
  schema version; renaming or removing one does.
- `error.first_check` is **mandatory**: what to rule out before touching code,
  always in the order "measurement method → environment/config → the system
  itself". It complements `next_step` rather than duplicating it — `next_step`
  says which command to run next, `first_check` says what to eliminate first.
  Without it, callers jump straight from a failure to editing code, which is
  exactly how the same class of bug keeps coming back. (The text is Chinese; it
  is written for the humans and agents working on this repo.)
- `error.lesson` is an optional pointer: codes with a recorded post-mortem carry
  `doc` + `heading` (the exact heading in `docs/ENGINEERING_LESSONS_ZH.md`).
  Codes without one **omit the key entirely** — never emit `null`, because
  `null` reads as "checked, no lesson exists".
- `cause_chain[]` holds underlying causes (for example the OS error behind an
  `io_error`); it is empty when there is none.
- `next_step` is always an executable `moonpub` command, never prose. Gate
  failures reuse the report's suggested next command only when it is one;
  otherwise `next_step` falls back to that code's `example_next_step` from
  `error_codes[]`. The original human hint stays in `error.message`.
- A WeChat 40164 (`invalid ip`) on the appsecret channel fails as
  `wechat_ip_whitelist_blocked`; **only that error** adds 7 optional fields to
  the `error` object: `errcode` (40164), `current_ip` (from that WeChat error
  text only, never host probing or config), `channel` (currently
  `"appsecret"`), `configured_auth_method` (the toml/default channel, without
  env overrides), `retryable` (always `false`), `drift_detected`, and
  `suggested_actions[]`. Other errors keep their existing shape, and the
  `error/v1` version does not change. `suggested_actions[].kind` follows a fixed
  order: `stabilize_egress` (first, only when `drift_detected=true`) →
  `add_to_whitelist` (2nd) → `rerun_command` (3rd, only when the original
  command can be safely rebuilt) → `switch_channel` (4th); each item has
  `description` and an optional `command`. In that case `next_step` prefers the
  safely rebuilt original command and otherwise falls back to `moonpub doctor`,
  never only `moonpub wechat-health`. Phase 1 adds no `wechat-whitelist` command
  (on a TTY, `m` only records the marked-added timestamp without unblocking; see
  the README for clearing local state). `wechat-image` has no cookie
  implementation before Phase 3: when it resolves to cookie mode it fails with
  `cookie_auth_unsupported` (exit 78) before `/cgi-bin/token` and never silently
  falls back to appsecret.
- `command` is best-effort: the first non-flag argument, or `null` when no
  command was parsed (for example `moonpub --json` with no command).

Callers must still check the exit code / `ok`; a parseable stdout object does
**not** mean the command succeeded. `preflight --strict` fails through this
path: it emits `error/v1`, not the `checks[]` report. Use the plain `--json`
form (without `--strict`) when the full report is needed.

## Layer 0: Command registry (self-describing)

### `moonpub --json help`

Upper layers that need "which commands exist and what are their arguments" should read this JSON instead of parsing `moonpub help` prose.

It answers:

- Which commands exist, grouped by the task they serve
- Each command's usage line, one-line summary and notes
- The global options (`--articles` / `--config` / `--json`), with meaning and defaults
- Every `error/v1` code, with a summary and an example `next_step`

Key fields:

- `schema_version`: `help/v1`
- `moonpub_version`
- `global_options[]`: `flag` / `value` / `summary`
- `groups[]`: `id` / `title` (`id` is stable, `title` may be reworded)
- `commands[]`: `name` / `group` / `usage` / `summary` / `notes`
- `error_codes[]`: `code` / `summary` / `example_next_step` / `exit_code` / `first_check` / `lesson` (optional)

### `moonpub --json help <command>`

Returns exactly one command:

```json
{"schema_version":"help/v1","moonpub_version":"<version>","command":{"name":"render","group":"render","usage":"render <article.md> [--author <name>] [--thumb <media_id>]","summary":"Generate <slug>.html and <slug>.draft.json from Markdown","notes":["--thumb sets the cover image media_id for the draft.","Flags may come before or after <article.md>; unknown flags and extra arguments are errors."]}}
```

Constraints:

- An unknown command still exits non-zero; with `--json` it returns the shared `error/v1` failure object (see "Failure contract"), while text mode keeps stdout empty
- This is a **capability list**, not runtime state; for "can I run this now" read Layer 1 `doctor --json`

### `moonpub --json help errors`

`errors` is a help topic, not a command. It returns the same `error_codes[]`
slice as the overview without repeating all 74+ commands:

```json
{"schema_version":"help/v1","moonpub_version":"<version>","error_schema_version":"error/v1","error_codes":[{"code":"unknown_command","summary":"The command name is not in the registry.","example_next_step":"moonpub help"}]}
```

Each entry carries `code` (the stable `error/v1` discriminator), a one-line
`summary`, and `example_next_step`. `next_step` in a real failure is computed at
runtime; when a report supplies a concrete `moonpub` command it is reused, and
when it supplies prose (as `release-check` does) `example_next_step` becomes the
fallback, so it is documentation **and** a guaranteed executable lower bound.
`moonpub help errors` prints the same list as text. Tests enumerate every
failure path and assert that no code is emitted without being registered, none
is registered without being reachable, and every `next_step` is executable.

## Layer 1: Local diagnostics entry

### `moonpub doctor --json`

This is the local diagnostics entry for first use and the plugin homepage.

It answers:

- What is the current MoonPub CLI version?
- What is the current Articles root directory?
- Can the local config be found?
- Which WeChat credential channel will `push` actually use?
- Is the AI writing channel usable — which provider, model, and where the key comes from?
- What warnings remain for first use?
- Should the next step be initialize, create an article, or enter the workspace homepage?

Suitable for:

- "Can we start?" area at the top of the Obsidian plugin homepage
- Local app first-launch checks
- Agent confirming local environment before actions

Current key fields:

- `moonpub_version`
- `articles_root`
- `config_status`
- `capabilities_summary`
- `wechat_auth`
- `ai_status`
- `warnings`
- `next_command`
- `next_step`

Constraints:

- Does not trigger the WeChat API
- Does not open or control Chrome
- Does not read, print, or return real secrets
- `ai_status` names the key **source** (config file or variable name), never the value

## Layer 2: Workspace entry

### `moonpub workspace --json`

This is the workspace-level entry.

It answers:

- What kind of workspace is this?
- Which entry path fits best right now?
- How many articles are in drafts / ready / published stages?
- What risk boundaries do built-in targets have?
- What is the most recommended next command now?

Suitable for:

- Obsidian plugin homepage
- Local app dashboard
- Agent first taking over a vault
- Automation script "look at the big picture first"

Current key fields:

- `workspace_kind`
- `entry_path`
- `entry_path_label`
- `total_articles`
- `stage_counts`
- `stages`
- `capabilities`
- `next_command`
- `next_step`
- `skipped_dataless` (iCloud dataless placeholders skipped; each stage carries its own count)

Recommended practice:

- Show `entry_path_label` to the user
- Treat `next_command` as the smallest next action
- Use `requires_network` / `requires_browser` from `capabilities` as risk hints

## Layer 3: Formal workflow catalog

### `moonpub workflow-registry --json`

This is MoonPub's built-in workflow contract catalog.

It answers:

- Which main paths are officially supported
- Which package / owner each path belongs to
- Which command is the safe starting point
- Which command moves to the next stage
- Whether a path needs network or browser
- What the current evidence status and docs entry are

Suitable for:

- Path selection area of the Obsidian plugin homepage
- Workflow picker in a local app
- Agent capability discovery before taking a task
- Avoiding reverse-parsing commands from README text

Current key fields:

- `id`
- `package`
- `status`
- `owner`
- `entry_command`
- `safe_start_command`
- `next_command`
- `requires_network`
- `requires_browser`
- `production_boundary`
- `evidence_status`
- `docs`

Constraints:

- Does not trigger the WeChat API
- Does not open or control Chrome
- Does not read, print, or return real secrets
- Built-in static contracts only; does not download content from an external registry

## Layer 4: Evidence status

### `moonpub evidence-status --json`

This is the read-only local interface for release gates and first-run evidence.

It answers:

- Whether the required evidence files for v0.4.2 are already in the fixed directory
- How many files are required
- How many are archived
- How many are missing and which paths
- Whether the next step is to add evidence or proceed to manual de-sensitization review

Suitable for:

- Release evidence hint area on the Obsidian plugin homepage
- Release gate panel in a local app
- Agent closeout confirming "code complete" and "real user evidence" are not conflated

For release scripts or CI gates, use `moonpub evidence-status --strict`. The default mode only reports status; `--strict` exits non-zero when required evidence files are missing. Neither mode opens images, reads image content, or replaces manual de-sensitization review.

Current key fields:

- `base_dir`
- `passed`
- `required_count`
- `present_count`
- `missing_count`
- `missing_paths`

## Layer 5: Release gate status

### `moonpub release-check --json`

This is the read-only overall release gate interface before v0.4.2 release.

It answers:

- Whether release gate docs exist
- Whether local release smoke, CI / Windows smoke are recorded as done
- Whether real WeChat regression, evidence files, doc consistency, and privacy review are still incomplete
- Which gate should be filled next

Suitable for:

- Release scripts or CI gates
- Agent closeout judging the gap between "code is done" and "v0.4.2 is releasable"
- Plugin / app pre-release status panel

`release-check` only reports status by default; `release-check --strict` exits non-zero if any gate is incomplete. It does not trigger the WeChat API, open a browser, scan image content, or replace manual de-sensitization review.

Current key fields:

- `release_version`
- `repo_root`
- `passed`
- `checks`
- `next_command`
- `next_step`

Constraints:

- Does not open images
- Does not read image content
- Does not trigger the WeChat API
- Does not replace manual de-sensitization review

## Layer 6: Layout and theme discovery

### `moonpub layout-recipes --json`

This is the read-only discovery interface for article layout and theme selection.

It answers:

- Which theme groups exist for a compact theme picker
- Which themes should be highlighted first, such as `geek-black`, `blueprint`, and `ai-lab`
- Which themes and blocks fit each article type
- Which full layout recipe guide the user should read

Suitable for:

- Theme selection areas in the Obsidian plugin
- Layout wizards in a local app
- Agents choosing the visual tone before drafting for a user
- Avoiding stale copied theme tables in plugins or apps

Current key fields:

- `guide`
- `theme_groups`
- `theme_spotlights`
- `recipes`

Constraints:

- Does not trigger the WeChat API
- Does not open or control Chrome
- Does not read article content
- Only returns built-in static layout metadata

## Layer 7: Article pool status

### `moonpub status --json`

This is the "article pool" status interface.

It answers:

- Which articles are in drafts / ready / published stages
- What the latest status record is for each article
- Which article is recommended to handle next if only looking at the pool

Suitable for:

- List views
- Stage filter pages
- Article pool statistics views

If you have already called `workspace --json`, usually only continue to `status --json` when you need to show a finer file list.

## Layer 8: Single-article status

### `moonpub check <article.md> --json`

This is the "single article" status interface.

It answers:

- Whether the article has markdown
- Whether it has html
- Whether it has draft.json
- Whether it has media_id
- Whether it is ready for the next step
- What command is most recommended next

Suitable for:

- Current-file detail panel
- Single-article status check button
- Pre-publish self-check

### `moonpub preflight <article.md> --json`

This is the "pre-publish local quality gate".

It answers:

- Whether the article bundle markdown / html / draft.json are complete
- Whether the rendered HTML passes the WeChat typography audit
- Whether `.media_id` already exists
- Whether it is okay to continue reaching the WeChat API
- Whether the next step should be render, fix HTML, push, or first check browser login state

Suitable for:

- "Pre-publish check" button in the current-article workspace
- Mandatory read-only check for an agent before `push`
- Local artifact quality gate in CI or scripts

Exit code contract (important for automation):

- The plain `--json` form exits 0 **even when `passed` is false**. Agents must
  read `passed` and `checks[]`; treating a zero exit code as "gate passed" is
  wrong. This keeps the report advisory for plugin callers.
- `moonpub preflight <article.md> --strict` exits non-zero when any check fails,
  which is the form to use for shell/CI chaining. On failure the failing checks
  and the suggested next command are printed to stderr; stdout carries no
  `checks[]` report (with `--json` it carries an `error/v1` object instead, and
  is empty in text mode). `--strict` is for gating, not for reading the report.

Constraints:

- Does not trigger the WeChat API
- Does not open or control Chrome
- Missing `.media_id` is only a warning, because it means the draft has not been pushed to WeChat yet, not that local artifacts failed

## Layer 9: Action commands

These commands are for "actually moving the flow forward", not for "judging first".

### `moonpub preview <article.md> --json`

Suitable for:

- Local HTML preview
- Opening or emitting the local preview path

### `moonpub push <article.md> --json`

Suitable for:

- Pushing the article to a WeChat draft
- Returning `media_id`, `stage`, and next-step advice

### `moonpub draft-from-inbox <inbox.md> --json`

Suitable for:

- Generating an editable draft from an existing Inbox text

### `moonpub intake feishu ... --draft --json`

Suitable for:

- Importing from Feishu Minutes and continuing to generate a draft

Both "generate draft" commands support:

- `action: created | updated`
- Optional `html_path`
- `next_command`

When `--push` is explicitly added, they additionally return:

- `pushed`
- `media_id`
- `stage`
- `next_step`

## Layer 10: Capability metadata

### `moonpub capabilities --json`

This command does not tell you "how the current workspace is", but tells you:

- Which built-in targets exist
- Whether each target uses the network
- Whether it may open a browser
- Which env / config it depends on
- Where the credential actually comes from (`credential`, one sentence; env vars are only one of the shapes — some targets take "either of two" or "scan once, cached on disk")
- What the platform's content limits are (`content_limits[]`: `name` / `max` / `unit` / `source` / `note`)
- What risks and follow-up manual steps it has

`content_limits` exists so an agent asks **before** generating content ("can this go out today, and how long may the title be") instead of hardcoding a guessed parameter set. Two rules when reading it:

- `max` is a JSON number taken from the same constant the executing code compares against, so it is the number that will actually refuse — but it is **not** a claim about who set it. That is what `source` is for: `platform` (platform docs or our own device evidence), `platform_unverified` (implemented from a known rule, not checked with this account), `local` (our own protective threshold). Treating a `local` limit as a platform rule makes you explain to the user why the platform "refused" something the platform never checked; treating a `platform` limit as `local` makes you suggest shrinking our own constant to get past it.
- `command` templates are dry-run by construction (publish-style ones never carry `--execute`). Copying a template is side-effect free; an actual publish requires you to add that flag yourself.

Suitable for:

- Pre-publish hints
- App button permission descriptions
- Risk dialogs before executing an action

## Recommended integration order

If you are building a new user entry, wire in this order:

1. `doctor --json`
2. `workflow-registry --json`
3. `evidence-status --json`
4. `workspace --json`
5. `check --json`
6. `preflight --json`
7. `preview --json`
8. `push --json`

If you are building the Feishu flow:

1. `doctor --json`
2. `workflow-registry --json`
3. `evidence-status --json`
4. `workspace --json`
5. `intake feishu ... --draft --json`
6. Back to `check --json`
7. After confirming, `preflight --json`
8. Finally `push --json`

## Not recommended

Currently not recommended:

- Reverse-parsing state from plain text output
- The plugin inventing its own "current workspace entry semantics"
- Skipping `workspace` and directly assuming the user wants to publish
- Using `capabilities --json` as a substitute for workspace state judgment

Because these approaches make the entry layer diverge again and eventually return to "capabilities exist, but users don't know how to use them".

## What this protocol means now

This protocol shows that MoonPub is no longer just a "collection of commands".

It already has:

- A local-first multi-platform publishing workbench
- Input workflows
- A user entry protocol

The next step, whether continuing the Obsidian plugin, the Feishu path, or future local app / agent, is not to reinvent logic, but to keep reusing and stabilizing this entry protocol.
