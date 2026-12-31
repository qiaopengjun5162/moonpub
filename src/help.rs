//! Single source of truth for CLI help text.
//!
//! Before this module the help was one long prose string that repeated
//! `[--articles <path>] [--config <moonpub.toml>] [--json]` on all 40+ usage
//! lines, could not answer `moonpub help render`, and dumped ~90 lines even for
//! a typo. Here every command is declared once, and the overview, the
//! per-command page and the "did you mean" hint are all derived from it.

const NAME_WIDTH: usize = 19;

use crate::protocol::ErrorCode;

/// Special `help` topic that is a registry of its own, not a command.
pub const ERROR_TOPIC: &str = "errors";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Start,
    Write,
    Render,
    Publish,
    Import,
    Integrate,
    Archive,
}

impl Group {
    fn title(self) -> &'static str {
        match self {
            Group::Start => "Getting started",
            Group::Write => "Writing",
            Group::Render => "Render & review",
            Group::Publish => "Publish & platform backends",
            Group::Import => "Import & research",
            Group::Integrate => "Integration & release",
            Group::Archive => "Archive & knowledge loop",
        }
    }

    /// Stable id for `--json help`. The titles are prose and may be reworded;
    /// consumers should group on these instead.
    pub fn id(self) -> &'static str {
        match self {
            Group::Start => "start",
            Group::Write => "write",
            Group::Render => "render",
            Group::Publish => "publish",
            Group::Import => "import",
            Group::Integrate => "integrate",
            Group::Archive => "archive",
        }
    }

    const ALL: [Group; 7] = [
        Group::Start,
        Group::Write,
        Group::Render,
        Group::Publish,
        Group::Import,
        Group::Integrate,
        Group::Archive,
    ];
}

pub struct CommandSpec {
    pub name: &'static str,
    pub group: Group,
    /// Everything after the command name, without the global-option prefix.
    pub usage: &'static str,
    pub summary: &'static str,
    /// Extra lines shown on `moonpub help <command>`.
    pub notes: &'static [&'static str],
}

pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        name: "init",
        group: Group::Start,
        usage: "init [moonpub.toml] [--yes]",
        summary: "Create a sample moonpub.toml",
        notes: &[
            "Without --yes it runs an interactive wizard; --yes takes the defaults.",
            "Safe to re-run: it never overwrites an existing config.",
        ],
    },
    CommandSpec {
        name: "doctor",
        group: Group::Start,
        usage: "doctor",
        summary: "Check local readiness for first use",
        notes: &[
            "Read-only: no WeChat API call, no browser.",
            "Also prints the per-command WeChat channel matrix and the local IP-whitelist diagnosis; delete .moonpub/wechat-whitelist-state.json to clear local state (receipts stay).",
        ],
    },
    CommandSpec {
        name: "workspace",
        group: Group::Start,
        usage: "workspace",
        summary: "Summarize the workspace and suggest the next command",
        notes: &[],
    },
    CommandSpec {
        name: "status",
        group: Group::Start,
        usage: "status",
        summary: "List articles in drafts, ready and published",
        notes: &[],
    },
    CommandSpec {
        name: "help",
        group: Group::Start,
        usage: "help [<command> | errors]",
        summary: "Show the command list, one command's usage, or the error codes",
        notes: &[
            "help errors lists every error/v1 code with an example next step.",
            "At most one topic is accepted; extra arguments are errors.",
        ],
    },
    CommandSpec {
        name: "version",
        group: Group::Start,
        usage: "version",
        summary: "Print the moonpub version",
        notes: &[],
    },
    CommandSpec {
        name: "new",
        group: Group::Write,
        usage: "new <title> [--template tutorial]",
        summary: "Scaffold an article with frontmatter and body template",
        notes: &[
            "Words after the command are joined into one title; quoting a spaced title is optional.",
            "--template tutorial scaffolds the step-by-step tutorial skeleton: positioning line, prerequisites, numbered steps with expected result and fallback, a three-column troubleshooting table, FAQ and appendix.",
        ],
    },
    CommandSpec {
        name: "quote",
        group: Group::Write,
        usage: "quote <一句话> [--source <出处>] [--photos <文件夹>] [--cover <图片>] [--heading <书名>] [--subheading <作者>]",
        summary: "Turn one quote or thought into a short article",
        notes: &[
            "The quote is reproduced verbatim; nothing is expanded or polished.",
            "Title comes from the quote itself. --source is written only when you supply it.",
            "Without --source no book or author is invented. Local only; publish is manual.",
            "--cover takes the one image you already have and derives both the 1175x500 cover",
            "thumbnail and the 480x480 header image above the book name.",
            "--heading / --subheading are written verbatim as the in-article book line and",
            "author line; they are never derived from the title, and both may be omitted.",
            "--photos adds a facts-only photo collection (EXIF time, file time labelled)",
            "after the quote and writes a self-contained article directory.",
        ],
    },
    CommandSpec {
        name: "memoir",
        group: Group::Write,
        usage: "memoir <dir> --name <合集名> [--out <目录>]",
        summary: "Build a photo memoir article from a folder of images",
        notes: &[
            "Reads EXIF capture time; falls back to file time (labelled) or unknown.",
            "Captions state verifiable facts only. HEIC files are skipped with a warning.",
            "Local only: generates Markdown, does not touch WeChat. Preview with `moonpub preview`.",
        ],
    },
    CommandSpec {
        name: "write",
        group: Group::Write,
        usage: "write <idea>",
        summary: "Generate an article from an idea",
        notes: &[
            "Requires DEEPSEEK_API_KEY.",
            "Words after the command are joined into one idea; quoting is optional.",
            "`moonpub doctor` prints the resolved provider, model and where the key came from.",
            "The saved file always carries `ai_generated: true` in its frontmatter; the declaration is written by the command, never taken from the model reply.",
        ],
    },
    CommandSpec {
        name: "expand",
        group: Group::Write,
        usage: "expand <article.md> [--suggest]",
        summary: "Expand reading notes into a full article",
        notes: &[
            "Requires DEEPSEEK_API_KEY.",
            "Rewrites <article.md>; a provider reply that came back truncated fails before anything is written.",
            "Keeps the original frontmatter and always writes `ai_generated: true`; downstream publish gates (for example xhs-longform) read that declaration.",
            "With --suggest, writes <stem>.suggestion.md and <stem>.suggestion.diff instead of touching <article.md>; the suggestion carries suggestion_for, suggestion_action and suggestion_base_hash, and --json prints suggestion/v1.",
        ],
    },
    CommandSpec {
        name: "polish",
        group: Group::Write,
        usage: "polish <article.md> [--suggest]",
        summary: "AI polish and de-AI-ify an existing article",
        notes: &[
            "Requires DEEPSEEK_API_KEY.",
            "Rewrites <article.md>; a provider reply that came back truncated fails before anything is written.",
            "Always writes `ai_generated: true` into the rewritten file's frontmatter; downstream publish gates (for example xhs-longform) read that declaration.",
            "With --suggest, writes <stem>.suggestion.md and <stem>.suggestion.diff instead of touching <article.md>; the suggestion carries suggestion_for, suggestion_action and suggestion_base_hash, and --json prints suggestion/v1.",
        ],
    },
    CommandSpec {
        name: "apply-suggestion",
        group: Group::Write,
        usage: "apply-suggestion <suggestion.md> [--confirm]",
        summary: "Review a suggestion diff and optionally write it back with confirmation",
        notes: &[
            "Offline and read-only unless --confirm is given: checks the suggestion metadata and the SHA-256 base hash of the target article, then shows the diff without writing.",
            "With --confirm, refuses if the target article changed since the suggestion was generated; otherwise writes the reviewed body back and sets ai_reviewed: true as a human attestation, not a fact or compliance check.",
            "Suggestion and diff files are kept as evidence; platform AI declaration and phone preview with user confirmation still apply; --json prints suggestion-apply/v1.",
        ],
    },
    CommandSpec {
        name: "humanize",
        group: Group::Write,
        usage: "humanize <article.md>",
        summary: "Strip AI writing patterns offline",
        notes: &[
            "No API key needed. Deletes filler openings and stock AI transition phrases outright rather than swapping them for synonyms, removes bland-conclusion phrases together with their trailing punctuation, and runs a final per-line punctuation cleanup after em-dash reduction (preserving indentation, list markers and Markdown --- rules).",
        ],
    },
    CommandSpec {
        name: "draft-from-inbox",
        group: Group::Write,
        usage: "draft-from-inbox <inbox.md> [--preview] [--no-open] [--push]",
        summary: "Turn Inbox source material into an editable draft",
        notes: &[
            "Requires an AI API key.",
            "--preview is the recommended path; --push explicitly continues into a WeChat draft.",
            "The generated draft always carries `ai_generated: true` in its frontmatter; downstream publish gates (for example xhs-longform) read that declaration.",
        ],
    },
    CommandSpec {
        name: "render",
        group: Group::Render,
        usage: "render <article.md> [--author <name>] [--thumb <media_id>]",
        summary: "Generate <slug>.html and <slug>.draft.json from Markdown",
        notes: &[
            "--thumb sets the cover image media_id for the draft.",
            "Flags may come before or after <article.md>; unknown flags and extra arguments are errors.",
            "Theme names (in frontmatter or [wechat].theme) must be registered; typos are errors, never a silent fallback to `default`.",
        ],
    },
    CommandSpec {
        name: "check",
        group: Group::Render,
        usage: "check <article.md>",
        summary: "Check that an article bundle has md / html / draft.json",
        notes: &[
            "With --json, an unregistered theme in frontmatter or [wechat].theme is an error, not `publishable: true`.",
        ],
    },
    CommandSpec {
        name: "draft-audit",
        group: Group::Render,
        usage: "draft-audit <article.md>",
        summary: "Read-only draft review: source provenance, AI-review marker and pre-publish bundle",
        notes: &[
            "Offline and read-only: no config load, no file write, no AI call, no WeChat API, no browser, no publish.",
            "Checks frontmatter source provenance (source plus external_id / source_title / source_url / original_file) and reports whether an AI-generated draft has a human `ai_reviewed: true` marker.",
            "`ai_reviewed: true` is a human attestation, not a fact or compliance check; platform AI declaration and phone preview with user confirmation still apply.",
            "Reuses preflight's html / draft_json / cover / artifact_provenance / layout_audit / copy_risk / ai_flavor checks; advisory report always exits 0.",
            "Global --json prints draft-audit/v1 (`readonly`, `status`, `ai_generated`, `ai_reviewed`, `checks[]`, `next`).",
        ],
    },
    CommandSpec {
        name: "preflight",
        group: Group::Render,
        usage: "preflight <article.md> [--strict] [--links]",
        summary: "Read-only publish gate: bundle, layout audit, next action",
        notes: &[
            "Without --links it stays offline: no WeChat API, no browser, no outbound request.",
            "By default the report always exits 0; read `passed` from the output.",
            "--strict exits non-zero when any check fails, for shell/CI chaining.",
            "copy_risk scans title, digest and body for ad-law and platform wording risks; it only warns.",
            "tutorial_lint checks tutorial-style articles (title/tags mention tutorial, or the body uses numbered step headings or :::steps) for deterrent words, vague steps, ambiguous figure references, leftover placeholders, step numbering and missing expectation or troubleshooting sections; it only warns and skips non-tutorial articles.",
            "--links probes outbound http(s) links from the rendered HTML (HEAD, GET fallback); warn only, never fails the gate.",
            "--links skips x.com / twitter.com / t.co and loopback hosts, which answer scripted requests with challenge pages.",
        ],
    },
    CommandSpec {
        name: "health",
        group: Group::Render,
        usage: "health [<dir>] [--strict]",
        summary: "Sweep every article through preflight; list drafts waiting to be published",
        notes: &[
            "Read-only: renders nothing, calls no API, does not touch status.jsonl.",
            "Scans <dir> recursively, keeping only .md files that start with a `---` frontmatter block.",
            "Omitted <dir> means the configured articles root.",
            "Also lists articles that have a <slug>.media_id but never reached `published`.",
            "--strict exits non-zero on a hard failure or a waiting draft; warnings never fail it.",
        ],
    },
    CommandSpec {
        name: "layout-audit",
        group: Group::Render,
        usage: "layout-audit <html>",
        summary: "Flag WeChat editor compatibility risks in rendered HTML",
        notes: &[],
    },
    CommandSpec {
        name: "layout-recipes",
        group: Group::Render,
        usage: "layout-recipes",
        summary: "List layout recipes and recommended themes",
        notes: &[],
    },
    CommandSpec {
        name: "preview",
        group: Group::Render,
        usage: "preview <article.md> [--no-open]",
        summary: "Open the rendered HTML in your browser",
        notes: &[
            "This is a local HTML preview, not the WeChat backend preview-send.",
            "--no-open only prints the HTML path.",
            "Refuses to open stale HTML: run `moonpub render <article.md>` first.",
        ],
    },
    CommandSpec {
        name: "cover",
        group: Group::Render,
        usage: "cover <article.md> [--style <name>] [--screenshot] [--square]",
        summary: "Generate a cover from article frontmatter",
        notes: &[
            "Style order: --style > frontmatter cover_style > theme > editorial.",
            "ship uses the same order, so both commands render one article identically.",
            "Run `moonpub layout-recipes` for the full list of style names.",
            "Title: cover_title > title > first # heading > file stem. Subtitle: cover_subtitle > digest.",
            "--square writes a 1080x1080 share card using cover_title as the short title; it warns on long/question-form titles but never blocks the main cover.",
            "Flags may come before or after <article.md>; unknown flags and extra arguments are errors.",
        ],
    },
    CommandSpec {
        name: "cover-gallery",
        group: Group::Render,
        usage: "cover-gallery <article.md> [--out <png>] [--styles a,b] [--cols <n>]",
        summary: "Render every cover style into one contact sheet",
        notes: &[
            "One image, one cell per style, each cell labelled 01 editorial / 02 swiss / … in reading order.",
            "Uses the same title/subtitle/author chain as `cover`, so a style you pick here looks the same when you ship.",
            "Needs Chrome/Chromium for the screenshots; ai-art is excluded because it calls the image API.",
            "Writes only <slug>.cover-gallery.png (or --out); no .cover.html / .cover.png side effects.",
            "Default is 4 columns; --cols 2 gives bigger cells on a small screen.",
        ],
    },
    CommandSpec {
        name: "cover-safe-zone",
        group: Group::Render,
        usage: "cover-safe-zone <article.md> [--out <png>]",
        summary: "Check if the cover's content survives WeChat's crops",
        notes: &[
            "Reads the existing <slug>.cover.{png,jpg,jpeg} (run `moonpub cover <article> --screenshot` first).",
            "Checks three views: 900×383 landscape, 500×500 square, and the shrunk thumbnail.",
            "Writes <slug>.cover-safe-zone.png with the crop boxes drawn on the cover for eyeballing.",
            "Heuristic pixel analysis, not OCR: gradient-heavy covers may warn falsely — check the preview.",
            "Warn only: never blocks publishing. --json gives a structured verdict for agents.",
        ],
    },
    CommandSpec {
        name: "cards",
        group: Group::Render,
        usage: "cards <article.md> [--png] [--style <name>]",
        summary: "Split an article into Xiaohongshu-style vertical cards",
        notes: &[
            "Without --png this is a planning step only: it writes <slug>.card-plan.md (cover plus inner-card numbering) and <slug>.publish-copy.md (title, alt titles, body, tags). No HTML and no images are produced on that path.",
            "--style classic|sunset|ocean|midnight picks a built-in card palette: classic (default) keeps the light grid background and the accent mapped from the article theme, while sunset (warm orange/rose), ocean (cool blue/teal) and midnight (dark violet/cyan) are self-developed gradient surfaces with their own accent and ink. Only the HTML/PNG colours change; font sizes, padding and the browser overflow gate stay identical. An unknown style fails before reading the article, and the effective style + accent are recorded in the plan, text summary, JSON and manifest.json.",
            "--png typesets the same plan through the built-in card templates and screenshots every card at 1080x1440 with the local Chrome, writing <slug>.cards/NN.html, NN.png and manifest.json. It draws no artwork and calls no image API: the pixels come from text the article already has.",
            "Numbering is publish order and there is only one of it: 01 is the cover, 02 upward are inner cards, and the card-plan heading, the PNG file name and the manifest index are derived from the same counter. Downstream packaging must not renumber.",
            "Fitting is decided by the browser, not by the estimate: the same headless Chrome launch that screenshots each card reports how far its content spills past 1080x1440, and any card that spills fails the whole run (exit code 65) naming each card and how many pixels it is over. The text model only picks the font size and words the warning; it can no longer wave a clipped card through.",
            "On that hard failure the truncated card's PNG and the previous run's manifest.json are both removed, because `xhs-package --cards` reads manifest.json and ignores the exit code — leaving either behind hands a partial set to the next step.",
            "A missing Chrome or a single failed screenshot is reported per card, and asking for --png that yields no image at all exits non-zero.",
        ],
    },
    CommandSpec {
        name: "photo-article",
        group: Group::Render,
        usage: "photo-article --src <dir> [--src <dir2>] --out <dir> [--group day|night] [--night-cutoff N] [--gps-precision N] [--min-photos N] [--titles-file f.json] [--title text] [--name-time] [--dry-run]",
        summary: "Build Markdown photo articles grouped by capture time (facts-only captions)",
        notes: &[
            "Offline, no network. Groups photos by EXIF DateTimeOriginal (day=calendar date; night folds pre-dawn shots before the cutoff hour into the prior day). Photos with no EXIF clock use file mtime, explicitly labelled as file time, never disguised as capture time.",
            "Captions write facts only: time to the second, camera make/model, dimensions, exposure, ISO, GPS. Never describes the scene or reverse-geocodes. --gps-precision 0 disables GPS output.",
            "--titles-file / --photo-notes-file inject per-photo scene names and notes as JSON {group_key: [text per photo]}; these are human/agent visual judgements, kept visually distinct from the facts caption. --name-time appends each photo's capture clock to its scene name.",
            "Writes one directory per group with index.md, assets/ and index.sources.json (source folder, original filename, SHA-256 for provenance). --dry-run lists groups without writing. Next: moonpub render <group>/index.md.",
        ],
    },
    CommandSpec {
        name: "xhs-package",
        group: Group::Publish,
        usage: "xhs-package <archive-dir> --out <dir> [--article index.md] [--titles a|b] [--title-base 标题] [--copy-file note.txt] [--tags a|b] [--fit keep|fill|pad] [--max-images N] [--bg #rrggbb] [--cards <slug>.cards] [--allow-terms a|b] [--ai] [--confirm-inducement-risk]",
        summary: "Build a compliance-checked Xiaohongshu package from a photo archive or rendered cards (local only)",
        notes: &[
            "Offline, no login and no upload. Turns assets/ + index.md into note-NN/{note.md,checks.json,images/*.jpg}, compliance.json and README.md, consumable by `xhs-publish`.",
            "Accepts jpg/jpeg/png/webp input and transcodes every image to jpg (the only format the publish side reads). EXIF/GPS is stripped; --fit keep (default) scales within 1080x1440 without padding, fill crops, pad adds a solid matte.",
            "Hard guards at build time: note copy dates must come from index.md caption facts; topic tags are validated (default tags are generic ones; pass --tags for judgement calls); forbidden words and >20-char titles fail the checks.",
            "Use --titles and --tags for semantic choices the builder cannot infer. The builder never invents dates, places, scenery or stories; final visual review stays with a human. --json returns compliance.json.",
            "--copy-file <note.txt> replaces the body paragraph with human-written copy. The title and topic tags still come from --titles/--tags, and the copy still passes the same date/forbidden-word guards (a made-up date is rejected).",
            "checks.json also carries a non-blocking `copy_risk` block (advertising-law wording scan, same engine as preflight): it lists hits and never flips `passed` — photo notes legitimately use superlatives like \"first visit\" or \"best season\", so a hard block would only add noise — while FORBIDDEN off-platform steering stays a hard gate. `xhs-publish --execute` still hard-refuses a package whose `copy_risk` has any `high-risk` hit; notice-level hits only warn.",
            "--cards <dir> switches the image source from <archive>/assets to the output of `moonpub cards --png`: it reads manifest.json, keeps the manifest order as the publish order (01 is the cover, nothing is re-sorted) and needs no assets directory. Card packages carry no shutter time, so the date fact source becomes the article body given by --article: a card may restate a date the article already has and never a new one. Pass --article with --cards; without it every date in the copy is rejected.",
            "The forbidden-word scan is substring matching and cannot tell the product name \"WeChat\" from a sentence steering readers off-platform. When the red package is caused by such a name, the run prints which word hit and how to allow it; --allow-terms waives exactly those words for this package only, records them in compliance.json and per-note checks.json, and refuses to waive privacy or contact terms (phone numbers, coordinates, GPS, place names), which are never a matter of context.",
            "--ai marks the content as containing AI-generated material: it writes compliance.json.ai_generated and per-note checks.json.ai_declaration_required, and adds a mandatory \"AI declaration ticked\" item to the README checklist. `xhs-publish --execute` then hard-refuses the package before touching the browser (the platform governance notice forbids auto-publishing AI-generated content); preflight still runs and shows the warning. Publish such content manually in the Xiaohongshu app and tick the platform AI declaration. The --article file is read too: frontmatter `ai_generated: true` (written automatically by the AI writing commands) sets the same declaration without --ai, in both the photo and the video package.",
        ],
    },
    CommandSpec {
        name: "channels-package",
        group: Group::Publish,
        usage: "channels-package <video.mp4> --out <dir> [--copy-file note.txt] [--allow-terms a|b] [--ai]",
        summary: "Build an offline WeChat Channels upload package from an existing video (never publishes)",
        notes: &[
            "Offline and login-free: copies the video, writes copy.txt, compliance.json and README.md. Never uploads, never publishes; --json returns compliance.json.",
            "Runs ffprobe for real specs and checks them against official Channels limits (3s-8h, <=2GB, aspect 0.33-3.0, no GIF/HDR; H.265 and low resolution are warnings). Upload and publish stay manual on channels.weixin.qq.com.",
            "Scans the copy for off-platform steering / contact red lines (same rule family as xhs-package). Privacy and contact terms are never waivable; use --allow-terms only for contextual words, recorded in compliance.json.",
            "compliance.json carries a non-blocking `copy_risk` block (advertising-law wording scan, same engine as preflight) that lists hits and never flips overall_passed; `channels-publish --execute` hard-refuses any high-risk hit before opening the browser, while notice-level hits only warn.",
            "--ai marks the content as containing AI-generated material: it writes compliance.json.ai_declaration_required and adds a mandatory \"AI declaration ticked\" step to the README SOP; `channels-publish --execute` then hard-refuses the package before opening the browser. Publish such content manually on channels.weixin.qq.com and tick the platform AI declaration.",
            "Exit code 0 means only 'package ready', never 'published'. The README carries a manual upload SOP and the spec source date; review every field with your own account before publishing.",
        ],
    },
    CommandSpec {
        name: "channels-image-post",
        group: Group::Publish,
        usage: "channels-image-post <images-dir> --out <dir> [--copy-file note.txt] [--title-file title.txt] [--allow-terms a|b] [--ai]",
        summary: "Build an offline WeChat Channels image-post package from cards (never publishes)",
        notes: &[
            "Offline and login-free: takes `cards --png` output (or a plain image dir), numbers images NN.ext in publish order, writes copy.txt, compliance.json and README.md. Never uploads or publishes; --json returns compliance.json.",
            "Hard checks follow official rules: <=18 images (PC auto-converts beyond), aspect 0.33-3.0, no GIF. 20MB / copy / title limits are warnings only because official values are unpublished or conflicting (reviewed 2026-12-14).",
            "Scans copy and title for off-platform steering / contact red lines (shared rule family with channels-package). Privacy and contact terms are never waivable; image content needs human review per the README checklist.",
            "compliance.json carries a non-blocking `copy_risk` block scanning both copy and short title (same engine as preflight) that lists hits and never flips overall_passed; `channels-publish --execute` hard-refuses any high-risk hit before opening the browser, while notice-level hits only warn.",
            "--ai marks the content as containing AI-generated material: it writes compliance.json.ai_declaration_required and adds a mandatory \"AI declaration ticked\" item to manual_review_required; `channels-publish --execute` then hard-refuses the package before opening the browser. Publish such content manually on channels.weixin.qq.com and tick the platform AI declaration.",
            "Exit code 0 means only 'package ready', never 'published'. Upload manually on channels.weixin.qq.com (phone up to 20 images, PC assistant 18).",
        ],
    },
    CommandSpec {
        name: "kuaishou-package",
        group: Group::Publish,
        usage: "kuaishou-package <assets-dir> --out <dir> [--title 标题] [--caption-file note.txt] [--tags a|b] [--max-images N] [--ai]",
        summary: "Build a Kuaishou compliance package from local assets (offline, human publishes)",
        notes: &[
            "Offline only: no login, no upload, no publish request of any kind. Writes manifest.json (publish_action is always \"none\"), caption.txt, checks.json, README.md and cleaned assets/.",
            "Images are re-encoded to jpg with EXIF/GPS stripped; videos are copied byte-for-byte with SHA-256 recorded, never transcoded. Accepts jpg/jpeg/png/webp images and mp4/mov videos.",
            "Hard gate: off-platform links, contact details, coordinate words and numeric lat/long pairs (e.g. 39.xxxx,116.xxxx) fail checks.json. Dates are only flagged for human review — this builder has no fact source and never judges them.",
            "checks.json carries a non-blocking `copy_risk` block (advertising-law wording scan over caption.txt) listing hits without flipping passed; `kuaishou-publish --execute` hard-refuses any high-risk hit before opening the browser (recorded hits merged with a fresh rescan of the filled description), while notice-level hits only warn.",
            "--title / --caption-file / --tags carry human or model written copy; the builder never invents dates, places or stories. --ai writes checks.json ai_declaration_required=true and forces an AI-declaration reminder in the checklist, which Kuaishou requires; `kuaishou-publish --execute` hard-refuses such a package before opening the browser.",
            "The final publish stays with a human. Kuaishou's official publish API needs an enterprise entity plus offline permission from platform operations, so this package path is the compliant default.",
        ],
    },
    CommandSpec {
        name: "douyin-package",
        group: Group::Publish,
        usage: "douyin-package <assets-dir> --out <dir> [--title 标题] [--caption-file note.txt] [--tags a|b] [--music 关键词] [--max-images N] [--ai]",
        summary: "Build a Douyin image-text compliance package from local assets (offline, human publishes)",
        notes: &[
            "Offline only: no login, no upload, no publish request of any kind. Writes manifest.json (publish_action is always \"none\"), caption.txt, checks.json, README.md and cleaned assets/.",
            "Images are re-encoded to jpg with EXIF/GPS stripped; videos are copied with SHA-256 recorded, never transcoded. Image count/size limits come from Douyin's official create_image_text spec (<=30 images, <=20MB each, reviewed 2026-12-14).",
            "--music <query> stores a content-relevant music search term in manifest.music (semantic choice; never hard-coded by the tool). Omitting it tells douyin-publish to pick the first visible item from the default/popular music list instead.",
            "Hard gate: off-platform links, contact details and coordinate terms in the copy fail checks.json. A title over 20 characters also fails (the Douyin editor reports 'title content supports only 20 characters', observed 2026-12-16); caption/tag limits remain third-party intersections labelled as NOT Douyin official. Dates are only flagged for human review.",
            "checks.json carries a non-blocking `copy_risk` block (advertising-law wording scan over caption.txt) listing hits without flipping passed; `douyin-publish --execute` hard-refuses any high-risk hit before opening the browser (recorded hits merged with a fresh rescan of the title and caption.txt), while notice-level hits only warn.",
            "--ai writes checks.json ai_declaration_required=true and adds an AI-declaration item to the README checklist; `douyin-publish --execute` hard-refuses such a package before opening the browser (publish AI-generated content manually on creator.douyin.com and tick the platform AI declaration).",
            "Why no direct publish: Douyin's video.create.bind API only approves government/institution website apps and forbids C-end use; personal developers can only create mini-games. The official CLI removed video publish/upload in 1.0.12 (2026-12-05).",
            "The final publish stays with a human on creator.douyin.com. Douyin topics are associative - typed #tags must be confirmed as real labels on the page; visible range defaults to self-only for safety.",
        ],
    },
    CommandSpec {
        name: "douyin-publish",
        group: Group::Publish,
        usage: "douyin-publish <package-dir> [--execute] [--probe] [--confirm-publish] [--headed] [--article <article.md>]",
        summary: "Fill a Douyin package into the creator form; --confirm-publish posts for real (account risk is yours)",
        notes: &[
            "Only accepts a douyin-package/v1 compliance package: manifest.json schema/publish_action=none and checks.json passed=true with forbidden_is_hard_gate. Never fills arbitrary paths. Hard forbidden terms (contact info, links, payment codes, bare domains) are also re-scanned on the live caption.txt and title so post-packaging edits cannot bypass the packaging snapshot.",
            "Default is PLAN ONLY: no browser, no network. --execute really switches to the image-text tab, uploads images, and fills title/body via CDP; it stops before publish unless --confirm-publish is given.",
            "--probe is a read-only DOM/login diagnostic: opens the page, reports login state and layout self-check, fills nothing and clicks nothing. Screenshots land in <package>/publish-log/.",
            "--confirm-publish is the explicit public action: before clicking it verifies the publish-page URL, the visible title and every body-paragraph prefix against the plan (refusing on mismatch), hard-gates on draft labels, clicks the publish button, waits up to five minutes for SMS/device verification (never solves it), then checks the content-manager page by title.",
            "Selectors are centralised constants calibrated from a real-device run (2026-08-28) and community notes; layout_selfcheck reports layout-changed by naming missing controls instead of blind-clicking. Captcha / rate-limit stops and keeps the scene.",
            "After filling it applies post settings for real and soft-fails with printed results: self-declaration (personal-opinion option), music (searches MOONPUB_DOUYIN_MUSIC or the package manifest.music chosen for this content; when neither is set or the search finds nothing it picks the first visible item from the default/popular list, leaving it empty only if no song exists), hot topic (derives up to 3 queries from the title/tags/caption, preferring matches against the platform's currently visible hot board, searches them in order and clears the box leaving it empty when nothing matches; MOONPUB_DOUYIN_HOT_TOPIC overrides with one explicit query) and collection (never auto-picks: only selects MOONPUB_DOUYIN_COLLECTION when named, otherwise keeps the default no-collection option). Cover stays the default first image: the Edit cover page is not opened because it navigates away and unloads the filled form (observed 2026-12-17). Body paragraphs are typed one by one with real Enter key events: a single InsertText containing newlines renders literal `*` separators in the mobile preview.",
            "The package gate rejects a title over 20 characters before any browser work (the Douyin editor reports 'title content supports only 20 characters'). Body hashtags are re-entered one by one and confirmed through the topic suggestion spans so they become real tags; image upload waits for the positive done marker and clicks the in-page retry link up to twice on failure, and an incomplete upload errors out before any publish click.",
            "--execute hard-refuses before opening the browser when checks.json.copy_risk or a fresh rescan of the title/caption.txt finds any high-risk ad-law hit (superlatives / effect promises); legacy packages without a copy_risk block or copy edited after packaging cannot slip through, notice-level hits only warn. Fix the copy, repack, or publish manually on creator.douyin.com.",
            "--execute also hard-refuses before opening the browser when checks.json marks ai_declaration_required=true (packed with `douyin-package --ai`, or inherited from article frontmatter `ai_generated: true` by `package-all`): publish AI-generated content manually on creator.douyin.com and tick the platform AI declaration. Preview and --probe still run, the text output prints a warning, and the AI refusal is checked before the copy-risk refusal.",
            "The receipt NEVER claims Published: a button click or URL change is not platform proof. A title seen in the content manager is recorded as on-site detail only; verify in the creator centre yourself.",
            "Independent Chrome profile under ~/.config/moonpub/douyin-chrome-profile: runs headless by default (no visible window), pass --headed to watch the run or scan the QR login once; in headless mode a missing login fails fast with a hint to re-run with --headed. Never reuses or pollutes the WeChat profile; no cookie export, no third-party relay.",
            "--article <article.md> links the package to an article slug so --execute checks the unified publish ledger first and records the receipt afterwards.",
        ],
    },
    CommandSpec {
        name: "kuaishou-publish",
        group: Group::Publish,
        usage: "kuaishou-publish <package-dir> [--execute] [--confirm-publish] [--probe] [--headed] [--article <article.md>] [--music <关键词|auto|none>] [--hotspot <关键词|auto|none>] [--declare <声明>]",
        summary: "Fill a Kuaishou package into the creator form; --confirm-publish posts for real (account risk is yours)",
        notes: &[
            "Only accepts a kuaishou-package/v1 compliance package: manifest.json schema/publish_action=none and checks.json passed=true with forbidden_is_hard_gate. Never fills arbitrary paths. Hard forbidden terms (contact info, links, payment codes, bare domains) are also re-scanned on the filled description so post-packaging edits cannot bypass the packaging snapshot.",
            "Default is PLAN ONLY: no browser, no network. --execute really switches to the image-text tab (or uploads the single video), uploads assets and fills the description (title + body + up to 3 topics) via CDP; it stops before publish unless --confirm-publish is given.",
            "--probe is a read-only DOM/login diagnostic: opens the page, reports login state and layout self-check, fills nothing and clicks nothing. Screenshots land in <package>/publish-log/.",
            "--confirm-publish is the explicit public action: it hard-gates on draft labels, clicks the publish button, waits up to five minutes for SMS/device verification (never solves it), confirms the AntD confirm modal, then checks the video-manager page by title.",
            "Post-fill settings (each soft-fails with a printed reason, never blocking the fill): --music <keyword|auto|none> opens the music drawer, searches the keyword and adds the first result — omitted or `auto` (or the Chinese content/auto aliases) derives up to 3 keywords from article content and falls back to the first default/popular track when none match; `none` / `off` disables music; --hotspot <keyword|auto|none> searches the hot-topic box and links the first match — omitted or `auto` tries up to 3 content-derived keywords (matching the platform's current hot board by topic, ASCII token or 4+ char shared substring first), prints the board and leaves it empty when all 3 miss; `none` / `off` disables hot topics; --declare <text> picks the unique matching author declaration among the four platform options (AI-generated content, dramatic re-enactment, personal opinion, sourced material) by case-insensitive substring. All three were calibrated on a real account 2026-12-16.",
            "Selectors come from third-party open-source implementations (dreammis/social-auto-upload, huiguyy/kuaishou-fill) plus the 2026-12-16 real-account calibration of the image-text flow; the video flow is not yet calibrated on a real account. layout_selfcheck reports layout-changed by naming missing controls instead of blind-clicking. Run --probe first on a live account.",
            "Cover, collection and scheduled-time settings are NOT changed automatically. The package gate rejects a placeholder title/body and a description over the 500-character limit (calibrated on a live account 2026-12-17: 526 chars rejected by the platform, 488 accepted) before any browser work.",
            "--execute hard-refuses before opening the browser when checks.json.copy_risk or a fresh rescan of the filled description finds any high-risk ad-law hit (superlatives / effect promises); legacy packages without a copy_risk block or copy edited after packaging cannot slip through, notice-level hits only warn. Fix the copy, repack, or publish manually on the Kuaishou creator site.",
            "--execute also hard-refuses before opening the browser when checks.json marks ai_declaration_required=true (packed with `kuaishou-package --ai`, or inherited from article frontmatter `ai_generated: true` by `package-all`): publish AI-generated content manually on the Kuaishou creator site and tick the platform AI declaration (--declare does not waive this gate). Preview and --probe still run, the text output prints a warning, and the AI refusal is checked before the copy-risk refusal.",
            "The receipt NEVER claims Published: a button click or URL change is not platform proof. A title seen in the video manager is recorded as on-site detail only; verify in the creator centre yourself.",
            "Independent Chrome profile under ~/.config/moonpub/kuaishou-chrome-profile: runs headless by default (no visible window), pass --headed to watch the run or scan the QR login once; in headless mode a missing login fails fast with a hint to re-run with --headed. After a successful login the account's own Kuaishou cookies are saved to ~/.config/moonpub/kuaishou-session.json (mode 600) and restored on the next run, so the QR step is not repeated; that file stays on this machine (no third-party relay). Never reuses or pollutes the WeChat profile.",
            "--article <article.md> links the package to an article slug so --execute checks the unified publish ledger first and records the receipt afterwards.",
        ],
    },
    CommandSpec {
        name: "xhs-publish",
        group: Group::Publish,
        usage: "xhs-publish <package-dir> --note <note-01> | --all [--execute] [--probe] [--headed] [--temporary-profile] [--article <article.md>]",
        summary: "Publish a compliance-checked Xiaohongshu photo note (RISK: see notes)",
        notes: &[
            "Only accepts a xhs_package.py compliance package: compliance.json overall_passed=true and publish_action=none, plus each note's checks.json passed. Never publishes arbitrary paths. Hard forbidden terms are also re-scanned on the live note.md (honoring only the package's allowed_terms and never NOT_WAIVABLE terms); hits set passed=false before any browser run.",
            "Default is DRY RUN (preflight only). --execute really logs in and clicks publish; without it nothing touches Xiaohongshu.",
            "Risk: Xiaohongshu's 2026-03 notice bans scripts replacing human actions. This command automates login, upload and publish; account risk is the operator's own. Use only for your own real content, keep it low-frequency, and never simulate likes/comments/follows.",
            "Separate Chrome profile/cookie from WeChat (~/.config/moonpub/xhs-*). --headed scans the login QR once; --all enforces a >=30s cooldown between notes.",
            "--temporary-profile isolates only the Chrome user-data-dir: a QR login that succeeds there still writes cookies to xhs-session.json, and session restore is attempted even on a temporary profile, so one scan is not wasted.",
            "A rejected session reports which of four causes it was (no session file, unreadable file, cookie injection failed, creator SPA not settled in time) instead of one generic 'login unavailable' message; MOONPUB_XHS_RESTORE_WAIT_SECS (default 25) tunes the last one. Read the cause before deleting cookies.",
            "--probe is a READ-ONLY DOM check: log in, open the publish page and report which upload/title/body/publish selectors actually match. It never fills, clicks or publishes. Conflicts with --execute/--note/--all; run it with --headed to scan the QR first.",
            "A publish ledger (~/.config/moonpub/xhs-publish-ledger.json) blocks two kinds of repeats: the same note content (title+body+image sizes, code already_published) and the same source material repackaged with a new title or split (compliance.json source_fingerprint, code already_published_from_source). It also enforces a rolling 24h cap (default 2, MOONPUB_XHS_DAILY_CAP). When every note is blocked the command exits non-zero instead of reporting success. MOONPUB_XHS_IGNORE_LEDGER=1 bypasses it deliberately.",
            "`--execute` hard-refuses before opening the browser when compliance.json marks ai_generated=true (recorded from `xhs-package --ai`, from the --article frontmatter `ai_generated: true`, or from `package-all --ai` / its article frontmatter — the platform governance notice forbids auto-publishing AI-generated content) or when any note has a high-risk ad-law hit (superlatives / effect promises) — collected from checks.json copy_risk and from a fresh scan of the note.md actually being published, so legacy packages without a copy_risk block or copy edited after packaging cannot slip through; notice-level hits only warn. Preflight still runs and reports warnings and copy_risk_high; fix the copy, repack, or publish manually in the app.",
            "--json returns a structured report with plans, receipts, skipped notes and the risk notice.",
            "Failures are labelled by which stage produced them: everything decided before the browser opens (package preflight, compliance gate, ledger fingerprint and ledger reject) reports as a local build failure — exit 65, `--json` code `build_failed`, and the message says no browser was involved — while only a failure inside the publish session is a browser automation error. Read the stage before debugging Chrome or the login.",
            "--article <article.md> links the package to an article slug: with --execute the unified publish ledger blocks already-published articles before the browser opens, and every receipt is recorded for `moonpub publish-status`.",
        ],
    },
    CommandSpec {
        name: "xhs-analyze",
        group: Group::Publish,
        usage: "xhs-analyze [--limit N] [--headed] [--temporary-profile]",
        summary: "Read-only diagnosis of your own Xiaohongshu account's note metrics",
        notes: &[
            "READ-ONLY: opens the creator note-manager page, scrolls the list and reads the metrics the backend returns. It never clicks publish/edit/delete and never interacts with anything.",
            "Shares the separate Chrome profile/cookie with xhs-publish (~/.config/moonpub/xhs-*). If the session is missing or expired, run `xhs-publish --probe --headed` once to scan the QR.",
            "The page's own list API is captured through CDP. A bare in-page fetch of the same URL returns 406 (the page's XHR layer signs its requests), so this command reads responses instead of calling the API itself.",
            "--limit N caps how many notes are read (default 50, 10 per page); scrolling stops when the list runs out. The report also carries the account's total note count when the backend returns it.",
            "Every number is deterministic arithmetic: totals, per-note average views, zero-view count, interaction rate (likes+collects+comments / views), publish-hour and title-length distributions, plus top-3 lists. No model judgement is involved.",
            "Single-note deep metrics (impressions, cover click rate, hourly curves) sit behind another signed endpoint whose page entry could not be verified on 2026-12-13, so this command does not offer them.",
            "--json returns the full report including every note row.",
        ],
    },
    CommandSpec {
        name: "xhs-skill-upload",
        group: Group::Publish,
        usage: "xhs-skill-upload <skill-dir-or-zip> [--name <name>] [--skill-id <id>] [--intro <text>] [--details <text>|--details-file <file>] [--version <ver>] [--tag <tag> ...] [--execute] [--headed] [--temporary-profile]",
        summary: "Upload a local Agent Skill to Xiaohongshu RedSkill (dry-run by default; --execute publishes)",
        notes: &[
            "Default is DRY RUN: validates the local skill directory/zip (SKILL.md, field lengths, file size limits, tags) and prints the plan; no browser is opened and no network request is made. --execute really opens the RedSkill page, uploads the zip and clicks the publish button.",
            "Input is either a directory containing SKILL.md at its root (packaged locally into a deterministic stored zip with fixed timestamps and sorted entries, skipping VCS/system/Python cache noise such as .git, __MACOSX, __pycache__, .pytest_cache, .mypy_cache, .ruff_cache, .DS_Store, Thumbs.db, *.pyc and *.pyo) or an existing .zip carrying SKILL.md. Form defaults come from SKILL.md and the file name: name prefers display_name/displayName over name over the directory name, intro prefers description_zh/descriptionZh over description, details are the body; --name / --skill-id / --intro / --details or --details-file / --version override them. Over-limit errors name the override flag and the frontmatter key that avoids it.",
            "Only the original-source branch of the upload page is implemented (it is the page default); the repost branch was not calibrated on 2026-12-17 and is rejected if selected rather than blind-clicked.",
            "Limits measured on the live page (2026-12-17): skill name 15 units, skill id 128 chars (ASCII letters, digits and hyphens), intro 1000 units, details 10000 units (counted as JS value.length, i.e. UTF-16 code units, checked locally before the browser opens), single file 10MB, total 30MB. --tag accepts only the page's 8 scene tags (productivity, content creation, learning, workplace, programming, daily decisions, finance, other; the exact Chinese labels are listed by the error message and in COMMANDS_ZH.md), repeatable or comma/pipe separated; unknown tags are rejected.",
            "Does not call any private API: it drives the real page via CDP with trusted mouse clicks (the page ignores synthetic JS clicks for pickers), fills fields with native setters and injects the zip through DOM.setFileInputFiles. Success is judged ONLY by the page success toast; the page failure toast is reported as an error. Timeouts tell you to check the creator centre before retrying so a version is not submitted twice.",
            "A submitted report never claims the skill was approved or listed: a success toast only means the publish request was accepted by the page. Review status and availability on the note editor are checked manually in the creator centre.",
            "Shares the separate Xiaohongshu Chrome profile/cookie with xhs-publish (~/.config/moonpub/xhs-*); --headed scans the login QR once and --temporary-profile isolates only the Chrome user-data-dir (the session still saves to xhs-session.json). No article slug or unified publish ledger: this command uploads a skill bundle, not an article.",
            "Failures before the browser opens (missing SKILL.md, oversized file, bad field, unknown tag, bad zip) are local build failures (exit 65, --json code build_failed); only failures inside the browser session are automation errors. --json returns the structured xhs-skill-upload/v1 report.",
            "Skill name, intro and details are rescanned for high-risk advertising-law wording (same scanner as xhs-publish): the dry run warns and reports copy_risk_high in --json, while --execute refuses with a local build failure (step xhs-skill-upload) before opening the browser; notice-level hits only warn.",
            "Skill name, intro, details and tags are also rescanned for off-platform diversion and contact details (same shared scanner as xhs-longform, including bare domains): the dry run warns and reports diversion_hits in --json, while --execute refuses before opening the browser after the copy-risk check.",
        ],
    },
    CommandSpec {
        name: "xhs-longform",
        group: Group::Publish,
        usage: "xhs-longform <article.md> [--title <text>] [--desc <text>] [--tags <a,b>] [--ai] [--execute] [--headed] [--temporary-profile]",
        summary: "Publish a Markdown article to Xiaohongshu as a long-form note via the write-long-form file import editor (dry-run by default)",
        notes: &[
            "Default is DRY RUN: reads the article, cleans the Markdown, checks the Xiaohongshu title/description limits and prints the plan; no browser is opened and no network request is made. --execute passes the Xiaohongshu publish ledger, opens the long-form editor, imports the cleaned Markdown file, fills the publish settings and clicks the publish button.",
            "The live page ignores synthetic JS clicks for the long-form tab, so the flow drives the real page via CDP with trusted mouse clicks: it clicks the long-form tab, injects the local .md through DOM.setFileInputFiles into input.file-input, waits for the imported editor text, clicks the next-step button, then fills the title input, the description editor (Input.insertText plus a real Enter before the hashtags) and clicks the visible publish button.",
            "Only cleaned Markdown text is imported: frontmatter is stripped, :::intro / :::callout / :::pull-quote become '>' quotes, :::key-points becomes a bold key-points heading, other ::: fences are dropped while keeping their content, and image lines are removed (the removed count is reported as a warning; add images manually in the editor if needed). Code fences are left untouched.",
            "Title comes from --title, then frontmatter title, then the file name; it is measured with the same Xiaohongshu title units as xhs-publish (non-ASCII counts 2, ASCII counts 1, limit 20). Description comes from --desc then frontmatter digest; tags come from --tags (comma/semicolon/space separated, '#' stripped) then frontmatter tags; description plus tags together must fit 1000 characters and at least one must be non-empty.",
            "High-risk ad-law wording in the title, description, tags or cleaned body (same scanner as xhs-publish) is reported as a warning by the preview and listed in the xhs-longform/v1 report as copy_risk_high; --execute refuses before the publish ledger or browser opens, while notice-level hits only warn.",
            "Off-site diversion and contact info in the title, description, tags or cleaned body (http(s):// or www. links, bare domains such as github.com via the shared detector, and QR-code / WeChat / phone / +86 wording) is reported as a warning by the preview and listed in the xhs-longform/v1 report as diversion_hits; --execute refuses before the publish ledger or browser opens (checked after the AI-content and copy-risk refusals).",
            "Declaring AI-generated content with --ai (or frontmatter `ai_generated: true`, which also applies to publish-all --xhs-longform) never blocks the preview: it warns and reports ai_generated=true in the xhs-longform/v1 report. --execute refuses with a local build failure (step xhs-longform) before the publish ledger or browser opens, because the Xiaohongshu governance notice forbids automated publishing of AI-generated content; publish those notes manually in the Xiaohongshu app and tick the platform's AI-generated content declaration. The AI refusal is checked before the copy-risk refusal. The AI writing commands (write / draft-from-inbox / polish / expand / ship --ai) write ai_generated: true into their frontmatter automatically, so their output trips this gate without a manual declaration.",
            "Before opening the browser, --execute checks the separate Xiaohongshu publish ledger (same title+body fingerprint dedupe and rolling 24h quota, default 2 notes/day; MOONPUB_XHS_IGNORE_LEDGER=1 bypasses). A published long-form note is recorded as longform-<slug>; the unified publish ledger records Published while keeping an earlier Xiaohongshu URL (for example a short image note) in its url field and putting the long-form URL in detail.",
            "Success is judged only by the same positive evidence as xhs-publish (success toast / /publish/success navigation); if the page gives no positive evidence the result is reported as unconfirmed with a screenshot at <article dir>/publish-log/xhs-longform/<slug>.png and <slug>.state.json. RISK: Xiaohongshu's 2026-03 governance notice forbids scripts acting for a human; only publish your own real content, keep it low-frequency and do no interaction.",
            "Shares the separate Xiaohongshu Chrome profile/cookie with xhs-publish (~/.config/moonpub/xhs-*); --headed scans the login QR once and --temporary-profile isolates only the Chrome user-data-dir (the session still saves to xhs-session.json). Failures before the browser opens are local build failures (exit 65, --json code build_failed); only failures inside the browser session are automation errors. --json returns the structured xhs-longform/v1 report.",
        ],
    },
    CommandSpec {
        name: "douyin-article",
        group: Group::Publish,
        usage: "douyin-article <article.md> [--title <text>] [--summary <text>] [--tags <a,b>] [--cover <img>] [--head-image <img>] [--music <keywords|auto|none>] [--execute] [--confirm-publish] [--headed]",
        summary: "Fill a Markdown article into the Douyin creator centre Article editor (title, summary, rich body with inline images, cover, optional head image, topics, reading-friendly music); dry-run by default",
        notes: &[
            "Default is DRY RUN: reads the article, renders the Markdown into the editor's tiptap HTML subset and checks the Douyin limits (title 30 units, summary 30 units, body 20000 characters, at most 5 topics) plus local image/cover files; no browser is opened and no network request is made. --execute opens the Article page and fills everything but STOPS BEFORE PUBLISHING; --confirm-publish (only together with --execute) clicks the real publish button and then checks the content-manage page.",
            "Title comes from --title, then frontmatter title, then the file name; summary from --summary, then frontmatter digest (--summary \"\" leaves it empty); topics from --tags (comma/semicolon/space separated, '#' stripped) then frontmatter tags. Topics must be real Douyin hashtags: each one is typed into the topic modal and the candidate must match the exact '#name' or the run fails naming the candidates it saw.",
            "Body is written with tiptap setContent(html): headings h2-h4, paragraphs, ul/ol lists, blockquotes (:::intro / :::callout / :::pull-quote), :::key-points becomes a bold key-points heading, other ::: fences are dropped keeping their content, horizontal rules are skipped, code blocks become one paragraph per line, **bold** -> strong (code marks and links do not exist in the schema). Body images are inserted through the editor toolbar image icon via DOM.setFileInputFiles; references resolve relative to the article directory, then <stem>.cards/<file>, then ../ready/ variants.",
            "Every preview rescans the title, summary, body Markdown and topics for advertising-law wording (src/copy_risk.rs) and lists high-risk hits (superlatives / effect promises) in copy_risk_high and a warning; --execute hard-refuses before opening the browser while any high-risk hit remains, notice-level hits only warn. Fix the copy and retry.",
            "The same fields are also rescanned for off-platform diversion and contact details (shared src/diversion.rs word list plus bare domains): the preview warns and fills plan.diversion_hits in --json, and --execute refuses after the copy-risk check and before opening the browser (order: AI declaration, then copy-risk, then diversion).",
            "Frontmatter `ai_generated: true` (written automatically by the AI writing commands) marks AI-generated content: the preview still runs, reports ai_generated=true and prints a warning; --execute hard-refuses before opening the browser, checked before the copy-risk refusal. Publish such content manually in the Douyin creator centre and tick the platform AI declaration, or remove the flag if the article is not AI-generated. The --json report carries ai_generated at the top level.",
            "Cover defaults to <stem>.cover.{png,jpg,jpeg} next to the article or under ../ready/; --cover overrides. --execute requires a cover. --head-image optionally uploads the article head image. Evidence screenshots and state JSON go to <article dir>/publish-log/douyin-article/<slug>.png and <slug>.state.json.",
            "Music: --music defaults to auto. Auto picks a few article-theme search queries (tech / reading / life heuristics), merges the results, drops high-tempo styles (dynamic beats / DJ / rap / rock / dance / upbeat anthems etc.) and ranks the rest by reading-friendly keywords (piano / instrumental / calm / focus / reading / soothing / healing ...), Douyin usage count (e.g. 2.6 million people used) and a 1-3 minute duration, so the song fits the article, is popular and calm enough to read to. --music <keywords> searches your terms first and falls back to the auto pool if no result is usable; --music none skips music. The chosen card is hovered with the mouse before clicking its CSS-hidden Use button, the page is re-read for the applied music + song name, and a missing or failed pick fails the run instead of publishing silently without music. The chosen name/author/duration/usage/query is written to the receipt, state JSON and report.",
            "Uses the separate Douyin Chrome profile (~/.config/moonpub/douyin-chrome-profile; set MOONPUB_DOUYIN_PROFILE_DIR to a separate directory, with ~/ expansion, for a second Douyin account) shared with douyin-publish; --headed shows the window so you can scan the login QR once. Failures before the browser opens are local build failures (exit 65, --json code build_failed); only failures inside the browser session are automation errors. --json returns the structured douyin-article/v1 report.",
            "The receipt never claims Published: the unified publish ledger records at most PackageReady, and 'published' / 'reviewing' / 'unverified' / 'rejected' are page-side observations from the content-manage page, not platform evidence. Use mark-published after you verify in the Douyin app or creator centre. RISK: Douyin's rules discourage scripts acting for a human; only publish your own real content, keep it low-frequency and do no interaction.",
        ],
    },
    CommandSpec {
        name: "login",
        group: Group::Publish,
        usage: "login [--temporary-profile]",
        summary: "One-time WeChat backend login by QR scan",
        notes: &["Only needed when [wechat] auth_method = \"cookie\"."],
    },
    CommandSpec {
        name: "wechat-health",
        group: Group::Publish,
        usage: "wechat-health [--headed] [--temporary-profile]",
        summary: "Check whether the saved browser session is reusable",
        notes: &[
            "Run this before configure or a backend preview-send.",
            "Default is local read-only: reads saved session metadata only, makes no WeChat API call and opens no browser; only --headed runs the browser probe.",
            "Also shows the same local IP-whitelist diagnosis as doctor; delete .moonpub/wechat-whitelist-state.json to clear local state (receipts stay).",
        ],
    },
    CommandSpec {
        name: "channels-doctor",
        group: Group::Publish,
        usage: "channels-doctor [--headed] [--temporary-profile]",
        summary: "Read-only WeChat Channels diagnostics; never uploads or publishes",
        notes: &[
            "Opens channels.weixin.qq.com in an isolated profile; detects login state from URL path and shell menus only.",
            "Reads no cookie, fills no field, clicks no button, replays no private API. Stops at the QR login page.",
            "Uploading and publishing stay manual on the official page; video accounts have no public write API.",
            "Use --headed once to scan the QR code in the visible browser.",
        ],
    },
    CommandSpec {
        name: "channels-publish",
        group: Group::Publish,
        usage: "channels-publish --probe [--headed] [--temporary-profile] | <package-dir> [--execute] [--headed] [--temporary-profile] [--article <article.md>]",
        summary: "WeChat Channels: read-only probe, offline plan, or --execute auto-publish from a compliance package",
        notes: &[
            "STEP 1 --probe: scans the post/create page for real upload/title/description/cover/button selectors.",
            "Recurses open shadow roots (Wujie micro-frontend); reports only DOM descriptions, never input values, cookies or tokens.",
            "STEP 2 <package-dir>: derives an offline publish plan (gate + neutral receipt); opens no browser, fills/clicks nothing. Hard forbidden terms (links, contacts, payment codes, bare domains) are re-scanned on live copy.txt/title.txt rather than trusting only the packaging-time overall_passed snapshot (package allowed_terms honored, NOT_WAIVABLE terms never waived).",
            "STEP 3 <package-dir> --execute: real auto-publish. First probes for calibration, then uploads/fills/clicks; refuses if key selectors are uncalibrated or login is missing.",
            "--execute is explicit opt-in and risks the whole WeChat account. Publish-button gate never picks draft/save labels; only an explicit success flag counts as published.",
            "Video accounts have no public write API; auto-publish breaches Terms 4.3. Real-user consent, own content only, low frequency, isolated profile. Use --headed to scan the QR yourself.",
            "--execute hard-refuses before opening the browser when the package's copy_risk block or a fresh rescan of copy.txt/title.txt finds any high-risk ad-law hit (superlatives / effect promises); legacy packages without a copy_risk block or copy edited after packaging cannot slip through, notice-level hits only warn. Fix the copy, repack, or publish manually on channels.weixin.qq.com.",
            "--execute also hard-refuses before opening the browser when compliance.json.ai_declaration_required is true (packed with --ai), ordered before the copy_risk refusal; legacy packages without the field default to false. The preview plan shows the warning and carries ai_declaration_required; publish declared AI content manually on channels.weixin.qq.com with the platform AI declaration ticked.",
            "--article <article.md> links the package to an article slug: with --execute the unified publish ledger blocks already-published articles first and records the receipt afterwards.",
        ],
    },
    CommandSpec {
        name: "push",
        group: Group::Publish,
        usage: "push <article.md> [--render] [--temporary-profile]",
        summary: "Push a draft, write .media_id, move the bundle to ready/",
        notes: &[
            "Needs WECHAT_APPID + WECHAT_SECRET in env or .env unless [wechat] auth_method = \"cookie\".",
            "WECHAT_AUTH_METHOD=cookie overrides [wechat] auth_method and skips the IP whitelist.",
            "--temporary-profile isolates the post-push browser automation profile.",
            "Without --render, a stale .html is refused instead of pushed: the Markdown changed after the .render.json record was written, or (for older bundles with no record) the HTML carries `white-space:pre*` or is older than its Markdown.",
            "Title, digest and body are rescanned for high-risk advertising-law wording (src/copy_risk.rs): when [wechat] auto_publish is active on a non-personal account it refuses before any token call, while draft-only pushes still succeed and append a warning (notice-level hits only warn).",
            "AI label gate: an article marked `ai_content: generated|assisted` (legacy `ai_generated: true` counts as generated) whose `ai_declared` list does not include `wechat` is hard-refused before any token call or browser, ordered before the copy-risk refusal; other platforms' declarations do not substitute. With `ai_declared: wechat` a draft-only push (including cookie mode) succeeds and warns to tick the platform AI declaration when publishing manually, but auto_publish on a non-personal account still refuses AI content (the draft API cannot write that declaration). `ai_content: human` is never blocked; unmarked articles only get a reminder to add the marker.",
        ],
    },
    CommandSpec {
        name: "publish",
        group: Group::Publish,
        usage: "publish <article.md> --target wechat-draft [--render] [--temporary-profile]",
        summary: "Generic publish entrypoint",
        notes: &[
            "Only wechat-draft is implemented today.",
            "Flags may come before or after <article.md>; unknown flags and extra arguments are errors.",
        ],
    },
    CommandSpec {
        name: "wechat-image",
        group: Group::Publish,
        usage: "wechat-image <image>... --title <title> [--text <body>] [--to <wxid>] [--publish] [--ai] [--dry-run]",
        summary: "Post local images as a WeChat image message (贴图)",
        notes: &[
            "Builds a newspic draft (plain-text body, up to 20 images, first is the cover).",
            "--dry-run runs offline checks only (title, images, copy_risk, AI declaration) plus the vkh dedup gate on the title (vkh_dedup receipt: pass/warn/blocked/degraded; a missing vkh degrades with a warning, never a fake pass) and prints a receipt with the plan: no token, no upload, no draft, no network; high-risk wording and undeclared AI (local same-title sidecar without --ai) fail the dry-run, and a blocked dedup verdict reports ok=false without publishing anything.",
            "Default: draft + phone preview only; --publish really mass-publishes the draft.",
            "Images must be jpg/jpeg/png; uploaded as permanent material, EXIF is not stripped.",
            "Preview recipient: --to, WECHAT_PREVIEW_TO, or <articles>/.moonpub/preview_to.",
            "Uses appsecret by default; with WECHAT_AUTH_METHOD=cookie it fails clearly before any token call until cookie newspic support lands (use `test-yulan --tupian` or `publish-tupian` meanwhile).",
            "--title and --text are rescanned for high-risk advertising-law wording before any token call: --publish refuses on high-risk hits, while draft-only runs succeed, print a warning and report copy_risk_high in --json (notice-level hits only warn).",
            "--ai declares the image message contains AI-generated content: --publish refuses before any token call (the draft API cannot write the platform AI declaration; the AI refusal is ordered before the copy-risk refusal), while draft-only runs succeed, print a warning, report ai_declaration_required in --json and write a .draft.meta.json sidecar for the same title.",
        ],
    },
    CommandSpec {
        name: "update-draft",
        group: Group::Publish,
        usage: "update-draft <article.md> [--media-id <id>]",
        summary: "Re-push updated HTML to an existing WeChat draft",
        notes: &[
            "Flags may come before or after <article.md>; unknown flags and extra arguments are errors.",
            "Stale HTML is rejected before any network call; run `moonpub render <article.md>` first.",
            "Updates are never refused for wording, but high-risk advertising-law hits in title, digest or body are reported as a warning; notice-level hits only warn.",
            "When the article is marked AI generated/assisted, the update still succeeds and appends a warning about the wechat AI declaration (update-draft never mass-publishes; push/ship hard-refuse undeclared AI content instead).",
        ],
    },
    CommandSpec {
        name: "ship",
        group: Group::Publish,
        usage: "ship <article.md> [--style <name>] [--ai]",
        summary: "Cover + render + push + configure + export in one go",
        notes: &[
            "Final WeChat publication stays manual by design.",
            "Flags may come before or after <article.md>; unknown flags and extra arguments are errors.",
            "--ai polishes <article.md> first and writes it back with `ai_generated: true` in its frontmatter; a truncated provider reply aborts before cover, render or push.",
            "When [wechat] auto_publish is active on a non-personal account, high-risk advertising-law wording in title, digest or body is refused before cover generation or any network call; draft-only runs only warn.",
            "AI label gate: `ai_content: generated|assisted` (legacy `ai_generated: true` counts as generated) without `wechat` in `ai_declared` is hard-refused before cover generation or any network call, ordered before the copy-risk refusal, so `ship --ai` needs `ai_declared: wechat` in frontmatter first; declared AI content ships as a draft with a warning to tick the platform declaration manually, auto_publish still refuses it, `ai_content: human` is never blocked and unmarked articles only get a reminder.",
        ],
    },
    CommandSpec {
        name: "configure",
        group: Group::Publish,
        usage: "configure [<step>..] [--headed] [--temporary-profile] [--evidence-dir <dir>]",
        summary: "Configure 原创 / 赞赏 / 留言 / 创作来源 and preview-send",
        notes: &[
            "The draft must already exist in the WeChat backend.",
            "The first run needs a recipient: --to, WECHAT_PREVIEW_TO, or <articles>/.moonpub/preview_to.",
            "Steps: yuanzhuang, zanshang, liuyan, chuangzuo, moban, yulan; an unknown step is an error.",
        ],
    },
    CommandSpec {
        name: "step-test",
        group: Group::Publish,
        usage: "step-test [--headed] [--temporary-profile]",
        summary: "Interactive browser automation test",
        notes: &[],
    },
    CommandSpec {
        name: "test-zanshang",
        group: Group::Publish,
        usage: "test-zanshang [--headed] [--temporary-profile]",
        summary: "Test the 赞赏 (reward) step only",
        notes: &[],
    },
    CommandSpec {
        name: "test-chuangzuo",
        group: Group::Publish,
        usage: "test-chuangzuo [--headed] [--temporary-profile]",
        summary: "Test the 创作来源 (creation source) step only",
        notes: &[],
    },
    CommandSpec {
        name: "test-yulan",
        group: Group::Publish,
        usage: "test-yulan [--tupian] [--to <wxid>] [--title <text>] [--appmsgid <id>] [--collection <name>] [--output <path>] [--headed] [--temporary-profile]",
        summary: "Test the backend preview-send step only",
        notes: &[
            "The recipient comes from --to, WECHAT_PREVIEW_TO, or <articles>/.moonpub/preview_to.",
            "--title selects an exact draft by title; ambiguous when drafts share a title; --tupian requires it.",
            "--appmsgid opens the draft editor directly by draft id (use during iteration).",
            "--tupian previews a newspic by QR code (headed only; scan with phone).",
            "--tupian writes a preview receipt to .moonpub/newspic-preview.json for publish-tupian.",
            "--collection overrides the newspic collection (default: [wechat] newspic_collection or the built-in default).",
            "--output overrides the QR PNG path (default: tupian-preview-qrcode.png).",
            "--title and --to require a value; a following flag is a missing-value error.",
        ],
    },
    CommandSpec {
        name: "publish-tupian",
        group: Group::Publish,
        usage: "publish-tupian --title <text> [--collection <name>] [--force] [--temporary-profile]",
        summary: "Publish one newspic draft from the backend 贴图 tab",
        notes: &[
            "--title is required and must match a draft in the backend newspic tab.",
            "By default requires a fresh preview receipt for the same title and draft snapshot; --force skips that gate.",
            "Also refuses to republish the same draft within 24 hours unless --force is given.",
            "The command clicks the publish button once after the confirmation dialog is verified.",
            "Scan the QR from test-yulan --tupian on your phone before running this.",
            "Refuses before opening the browser when --title or a local .moonpub/wechat-image draft with the same title contains high-risk advertising-law wording (notice-level hits only warn); fix the copy and re-draft first.",
            "Refuses before opening the browser (and --force does not bypass it) when a local .moonpub/wechat-image .draft.meta.json sidecar with the same title declares ai_declaration_required (written by wechat-image --ai): clicking publish cannot tick the platform AI declaration, ordered before the copy-risk refusal; publish manually in the WeChat backend and tick the AI declaration, or delete the stale sidecar after confirming the content is not AI-generated.",
        ],
    },
    CommandSpec {
        name: "inspect-tupian",
        group: Group::Publish,
        usage: "inspect-tupian --title <text> [--temporary-profile]",
        summary: "Inspect one newspic draft without changing it",
        notes: &[
            "--title is required and must match a draft in the backend newspic tab.",
            "Read-only: it does not save, preview, or publish the draft.",
            "Prints JSON with image count, settings text, snapshot hash, and preview-receipt match state.",
        ],
    },
    CommandSpec {
        name: "list-drafts",
        group: Group::Publish,
        usage: "list-drafts",
        summary: "List all drafts with media_id and title",
        notes: &[],
    },
    CommandSpec {
        name: "delete-draft",
        group: Group::Publish,
        usage: "delete-draft <media_id>",
        summary: "Delete a draft by media_id",
        notes: &[
            "Deletes immediately: there is no dry-run mode.",
            "Takes exactly one media_id; any extra argument is rejected instead of ignored.",
            "Numeric AppMsgIds go through the cookie session first; AppSecret is used only when its credentials are present.",
            "Only numeric draft ids work: use the media_id printed by `push` or listed by `list-drafts`.",
        ],
    },
    CommandSpec {
        name: "mark-ready",
        group: Group::Publish,
        usage: "mark-ready <article.md>",
        summary: "Move a bundle to Articles/ready",
        notes: &[],
    },
    CommandSpec {
        name: "mark-published",
        group: Group::Publish,
        usage: "mark-published <article.md> [--platform <id>] [--url <url>]",
        summary: "Record an article as published in the unified publish ledger",
        notes: &[
            "Default platform is wechat: keeps the historical behaviour (moves the ready bundle to Articles/published and writes status.jsonl).",
            "Other platforms (xhs, wechat-channels, bili, youtube, douyin, kuaishou, twitter) only record a Published entry in the unified ledger; they never move bundle files.",
            "The entry is what `moonpub publish-status` reports and what `moonpub publish-all` uses to block already-published articles. MOONPUB_PUBLISH_IGNORE_LEDGER=1 bypasses the block deliberately.",
        ],
    },
    CommandSpec {
        name: "publish-status",
        group: Group::Publish,
        usage: "publish-status [article.md] [--platforms wechat,xhs,...]",
        summary: "Cross-platform publish matrix: what is already published and what is not",
        notes: &[
            "Read-only: reads the unified publish ledger (.moonpub/publish-ledger.json under the articles root) plus the workspace stages; opens no browser and sends no request.",
            "States: already published, package ready (waiting for manual confirmation / verification), preview only, and not published with the next step for that platform.",
            "An old workspace with Articles/published/<slug>.md but no ledger entry is inferred as wechat published and the line says it was inferred.",
            "Without an article argument, lists every slug known from the ledger or the workspace. --platforms accepts comma-separated names: wechat, xhs, wechat-channels, bili, youtube, douyin, kuaishou, twitter.",
            "--json returns a publish-status/v1 payload with the ledger path, selected platforms and one row per article.",
        ],
    },
    CommandSpec {
        name: "publish-all",
        group: Group::Publish,
        usage: "publish-all <article.md> [--platforms wechat,xhs,...] [--execute] [--explain] [--headed] [--temporary-profile] [--material <dir>] [--xhs-package <dir>] [--xhs-longform] [--channels-package <dir>] [--douyin-package <dir>] [--douyin-article] [--douyin-confirm-publish] [--kuaishou-package <dir>] [--kuaishou-confirm-publish] [--bili-package <dir>] [--bili-video <file>] [--bili-image <file>] [--bili-text <text>] [--youtube-video <file>] [--twitter-media <file>...] [--twitter-text <text> | --twitter-text-file <file>]",
        summary: "Unified cross-platform publish: skip what is already published, publish the rest",
        notes: &[
            "Default is PLAN ONLY: every platform reports skipped reasons (already published, package ready, manual upload, missing input, dry run) without opening a browser or sending a request.",
            "--execute runs the selected platforms that have their inputs: wechat ships the draft, xhs/channels/douyin/kuaishou/bili/youtube use their own gates and receipts, and twitter runs the twitter-publish lane. Douyin and kuaishou stop before publish unless --douyin-confirm-publish / --kuaishou-confirm-publish is also given (then they click publish under their own receipt gates). One platform failing does not stop the others; successes stay recorded.",
            "Already-published platforms are skipped before any side effect. Package-ready (draft pushed / form filled / pending verification) is also skipped to avoid duplicate side effects; close it with `moonpub mark-published <article.md> --platform <id> --url <url>`.",
            "kuaishou uses --kuaishou-package and fills the creator form via kuaishou-publish, stopping before the final publish click by default; add --kuaishou-confirm-publish to click publish under its own receipt gate (either way it stays PackageReady until mark-published); missing input is reported as missing_input.",
            "Per-platform inputs: --xhs-package, --channels-package, --douyin-package, --kuaishou-package, --bili-package or --bili-video or --bili-image with --bili-text (plus --bili-title/--bili-desc/--bili-tag/--bili-tid/--bili-cover), --youtube-video (plus --youtube-title/--youtube-desc/--youtube-privacy). For bili the first input present wins: video, then package, then image/text. Missing inputs are reported as skipped, never guessed.",
            "Unified material: --material <dir> reads <dir>/manifest.json written by `moonpub package-all` and fills the missing --xhs-package / --channels-package / --douyin-package / --kuaishou-package / --bili-package inputs from packages that are built and overall_passed. Explicit --<platform>-package flags and the --xhs-longform / --douyin-article direct lanes always win; a manifest whose inputs.slug differs from the article fails before any side effect. It only reads the manifest and checks directories, so --explain stays read-only.",
            "Direct lanes: --xhs-longform and --douyin-article skip the offline package and import the article body directly (same lanes as the standalone commands). --xhs-longform records Published only when the browser confirms it, and refuses --execute when the article frontmatter declares ai_generated: true (same AI-declaration gate as the standalone xhs-longform command; the AI writing commands write that flag automatically); --douyin-article refuses --execute on the same frontmatter ai_generated: true flag before opening the browser (checked before the copy-risk refusal), needs a cover image (default <stem>.cover.png in the article dir or ready/), stops before publish unless --douyin-confirm-publish is set, and its receipt stays PackageReady until mark-published.",
            "X (Twitter) inputs: --twitter-media <file>... (at most 4 images or 1 video) plus --twitter-text <text> or --twitter-text-file <file>; giving both text flags is rejected, and one of them is required for twitter to be scheduled. The receipt is Published only when CreateTweet returned a tweet id and the readback matched.",
            "--json returns a publish-all/v1 payload with article, slug, execute flag, per-platform results (neutral receipts or skipped reasons) and the resulting ledger states.",
            "--explain prints the per-platform plan (action, stable rule code, reason) and exits without executing anything, even when --execute is also present; --json returns a publish-plan/v1 payload. The plan step is shared with normal runs so explain can never diverge from what would execute.",
            "Plan-only and --explain runs also run the vkh dedup gate on the article source identifier (frontmatter source_url / external_id, first body link, else title) and report it as vkh_dedup in text and --json: an exact-source hit is blocked in the report, a missing vkh or identifier degrades with a warning and never fakes a pass. The gate is not wired into --execute yet (stage 3 needs real-device verification), so vkh_dedup is null on real publishes and nothing is blocked there. Tune it with VKH_BIN / VKH_VAULT / MOONPUB_VKH_DEDUP=off / MOONPUB_VKH_BLOCK_THRESHOLD / MOONPUB_VKH_WARN_THRESHOLD / MOONPUB_VKH_TIMEOUT_SECS.",
        ],
    },
    CommandSpec {
        name: "package-all",
        group: Group::Publish,
        usage: "package-all <article.md> --out <dir> [--cards <slug>.cards] [--publish-copy <slug>.publish-copy.md] [--title <title>] [--douyin-title <title>] [--copy-file <file>] [--tags a|b] [--platforms xhs,douyin,kuaishou,channels,bili] [--allow-terms a|b] [--ai] [--max-images N] [--music <keyword>]",
        summary: "Build five offline platform packages (xhs/douyin/kuaishou/channels/bili) from one article's cards and publish copy",
        notes: &[
            "Offline only: builds the five platform packages and `<out>/manifest.json` (schema package-all/v1); opens no browser, uploads nothing and publishes nothing (each package keeps its own publish_action: none/manual).",
            "Inputs: <article.md> plus the card directory from `moonpub cards <article.md> --png` (default `<article dir>/<slug>.cards`, override with --cards), and an optional publish copy (`<article dir>/<slug>.publish-copy.md`, override with --publish-copy) whose Recommended title / Body / Tags sections seed the shared title, body and tags.",
            "Precedence: --title / --douyin-title / --copy-file / --tags override the publish copy. Missing values are never invented: each platform falls back to its own placeholder or default, and manifest inputs records where each value came from (or null).",
            "Output subdirectories under <out>: xhs, douyin, kuaishou, channels-image-post, bili. --platforms selects a subset (comma-separated, aliases and duplicates accepted); wechat and youtube have no offline package here.",
            "Platform gates are not relaxed or auto-waived: a forbidden term fails that platform exactly as the single-platform command would. --allow-terms is forwarded only to xhs and channels (privacy/contact terms stay non-waivable); if publish-copy tags hit an xhs term (for example the default tag mentioning a WeChat Official Account), rerun with --tags or --allow-terms.",
            "--max-images accepts 1..=30 and is clamped to each platform's own cap (xhs and kuaishou 18, douyin 30, bili 9). --ai is forwarded to xhs, douyin, kuaishou, channels and bili as the AI declaration; an article frontmatter `ai_generated: true` (written automatically by the AI writing commands) sets the same flag without --ai, and manifest inputs.ai_generated records the effective value. --music is written to the douyin manifest.",
            "An AI-declared package (ai_declaration_required=true) still builds fine, but every consumer publish lane refuses --execute before opening a browser or uploading images: `xhs-publish` / `xhs-longform`, `douyin-publish`, `kuaishou-publish`, `channels-publish` and `publish-all --bili-package`; publish such content manually and tick the platform AI declaration.",
            "One platform returning a build error still writes manifest.json (with failed_platforms and the error text) and exits as build_failed; overall_passed=false with every package built exits 0. next_step is a plan-only `moonpub publish-all <article> --platforms <ids> --material <out>` command selecting every built and passed package (the material manifest derives each package directory; explicit package flags would still win; kuaishou fills the form and stops before the manual publish click by default, add --kuaishou-confirm-publish to let publish-all click publish, then close it with mark-published; and bili posts a bili images dynamic whose receipt stays PackageReady until mark-published).",
            "--json prints the package-all/v1 manifest.",
        ],
    },
    CommandSpec {
        name: "feedback",
        group: Group::Publish,
        usage: "feedback <add|list|report|brief|sync-xhs|lesson> [subcommand options]",
        summary: "Record post-publish metrics and process lessons, review them and brief the next publish",
        notes: &[
            "feedback add <article.md> --platform <id> [--views N] [--likes N] [--comments N] [--collects N] [--shares N] [--url <url>] [--note <text>] — append one metric snapshot for this article on that platform; at least one metric is required, and --url falls back to the unified publish ledger when omitted",
            "feedback list [--platform <id>] [--slug <text>] [--limit N] — latest snapshot per (article, platform), newest first; --slug matches a substring case-insensitively",
            "feedback report [--platform <id>] [--top N] [--window 7d|30d] — per-platform averages, top articles by views and by engagement rate, published ledger entries still missing feedback, and next-round suggestions; --window adds growth between the oldest and newest snapshot inside that window",
            "feedback brief <article.md> [--platform <id>] — pre-publish check: ledger states for this article, its own feedback history, per-platform benchmarks, publish lessons reflowed for the target platform (platform rules first, general rules next, recent other-platform lessons only as labeled reference) and a checklist for title length, digest, cover and missing feedback",
            "feedback lesson add [<article.md>] [--platform <id>] --changed <text> --why <text> [--why-kind rule|data|judgment] --outcome <text> --next <text> — record one publish-process lesson (what changed / why / outcome / next-time rule, all four required) without any metric; omit --platform for a general rule that applies to every platform, omit the article for a rule not tied to one post",
            "feedback lesson list [--platform <id>] [--slug <text>] [--limit N] — publish lessons newest first; --platform shows lessons applicable to that platform (its own plus general rules)",
            "feedback sync-xhs <report.json> [--apply] [--match-title] — read an xhs-analyze --json report, match notes to articles, and show the snapshots that would be recorded; default is preview only, --apply appends them to feedback.jsonl, and --match-title additionally allows normalized-title fallback when the ledger note id does not match",
            "Matching is ledger-first: the note id in the xhs publish URL is the strong key and never guessed; title fallback is opt-in and always listed for human review. Unmatched notes are reported and never written.",
            "sync-xhs skips a (slug, platform) that already has a snapshot on the same UTC day; a later day appends a new snapshot so growth can be computed. It reads the report file only — no browser is opened and no platform is written.",
            "Records are append-only JSONL at <articles>/.moonpub/feedback.jsonl (override with MOONPUB_FEEDBACK_PATH); lessons are a separate append-only JSONL at <articles>/.moonpub/publish-lessons.jsonl (override with MOONPUB_LESSONS_PATH) so process experience never pollutes metric snapshots; only local files are read and written by the feedback command itself",
            "Metrics are optional per record: missing values stay unknown and never count as zero in averages or engagement rate; interactions = likes + collects + comments, shares are reported separately",
            "Subcommand switches and paths are order-independent; a value flag followed by another switch, an extra path, an unknown switch or a repeated switch is reported, never silently dropped",
            "--json emits feedback-add/v1, feedback-list/v1, feedback-report/v1, feedback-brief/v1 (with a lessons array, empty when none recorded), feedback-sync-xhs/v1, feedback-lesson-add/v1 and feedback-lesson-list/v1 payloads",
        ],
    },
    CommandSpec {
        name: "export",
        group: Group::Publish,
        usage: "export <article.md> [--target zola]",
        summary: "Generic export entrypoint",
        notes: &[
            "Only the zola target is implemented today.",
            "Flags may come before or after <article.md>; unknown flags and extra arguments are errors.",
        ],
    },
    CommandSpec {
        name: "fetch",
        group: Group::Import,
        usage: "fetch <url>",
        summary: "Fetch a public article (WeChat or web) and extract title, author and body",
        notes: &[
            "WeChat articles still use headless Chrome; ordinary public http/https pages use a cookie-free GET with offline HTML extraction.",
            "Does not log in, send cookies, bypass paywalls/anti-bot checks or execute JavaScript.",
        ],
    },
    CommandSpec {
        name: "intake",
        group: Group::Import,
        usage: "intake feishu <file> | photos <file-or-dir> | video <url>",
        summary: "Import Feishu minutes, photos or an archived video transcript into the Inbox",
        notes: &[
            "intake feishu --latest | --query <kw> | --minute-token <t>",
            "intake photos <file-or-dir>... [--analyze-images] [--draft] [--preview] [--push]",
            "intake video <url> [--vault <dir>] [--draft] — ask vkh whether the source was processed; if so reuse its transcript instead of transcribing again",
            "The conservative default for feishu and photos is --draft --preview.",
            "Flags may appear before, between or after paths; --query / --minute-token take a value and reject a following flag.",
        ],
    },
    CommandSpec {
        name: "radar",
        group: Group::Import,
        usage: "radar <add|list|import|analyze|suggest|scrape|velocity|lowfans|digest> ...",
        summary: "Store and analyze platform trend samples",
        notes: &[
            "radar add --platform <name> --keyword <text> --title <text> [--url <url>] [--author <name>] [--likes/--collects/--comments <n>] [--views <n>] [--followers <n>] [--read-base <n>] [--source <text>]",
            "radar list [--platform <name>] [--keyword <text>]",
            "radar import <file.csv> [--platform <name>]",
            "radar analyze <article.md> --platform <name> [--top <n>]",
            "radar suggest <article.md> --platform <name> [--top <n>]",
            "radar suggest quotes local publish feedback (.moonpub/feedback.jsonl) and reviews under 30-INDEX/reviews/ for the article slug as a history basis; prints a no-history-basis marker when nothing links and never changes candidate titles",
            "radar suggest prints evidence source and location for every hook plus a final grounded 'evidence sources and risk notes' section: only observed local counts, sparse/missing trend samples, missing url or metrics, dropped hooks, title-audit findings and history read failures; never invents sources or predicts platform performance",
            "radar scrape --platform <name> --keyword <text> [--count <n>] [--url <url>]",
            "radar velocity [--platform <name>] [--keyword <text>] [--top <n>] — per-hour growth between two dated snapshots of the same entry, ranked against the total list",
            "radar lowfans [--platform <name>] [--keyword <text>] [--top <n>] [--max-followers <n>] [--min-views <n>] [--max-baseline <n>] [--min-ratio <x>] — offline burst-ratio ranking (views / account_read_base); missing views, baseline or followers are reported in skipped, never treated as 0",
            "radar digest [--platform <name>] [--keyword <text>] [--top <n>] — read-only local candidate list from trends.jsonl and Inbox/ with observed reasons, sources and title-based duplicate hints; no scraping, no AI, no platform prediction, no draft or push",
            "radar switches and paths are order-independent; a value flag followed by another switch, an extra path, an unknown switch or a repeated switch is reported, never silently dropped",
        ],
    },
    CommandSpec {
        name: "extract",
        group: Group::Import,
        usage: "extract <url|file|dir> [--out <dir>] [--platform <name>] [--lang <code>] [--media none|cover|audio|video|all] [--ai] [--summary] [--hooks <n>] [--script] [--translate <lang>] [--ocr] [--blueprint] [--check-blueprint] [--strict] [--export-cards] [--export-brief] [--declare-ai] [--title <title>] [--contact-sheet] [--sheet-frames <n>] [--whisper-model <path>] [--whisper-bin <path>]",
        summary: "Unpack a public link or local media into metadata, transcript, media and optional AI notes",
        notes: &[
            "Remote input uses a locally installed yt-dlp for public metadata, subtitles, cover, video and audio; local input accepts images, image folders, video/audio files and .srt/.vtt/.md/.txt transcripts",
            "No watermark removal or access-control bypass is performed; only process public content or content you are authorized to use",
            "Local ASR only runs when --whisper-model <path> (or WHISPER_MODEL) is provided and whisper-cli is installed; otherwise media without subtitles returns a warning and no transcript",
            "AI analysis is off by default; --ai enables summary + script + 5 hooks, while --summary / --hooks <n> / --script / --translate <lang> / --ocr select individual outputs and require configured [ai] credentials",
            "OCR supports OpenAI vision only and accepts jpg/jpeg/png/webp images (at most 5 per request, 8 MiB each, 20 MiB total)",
            "Offline --blueprint (no AI call) also writes blueprint.json / blueprint.md (extract-blueprint/v1): one beat slot per transcript cue with estimated end time, suggested char budget (5 CJK chars per second heuristic) and empty new_text that is never auto-filled from reference wording, plus explicit not_recovered gaps and a three-part review checklist",
            "Writes metadata.json, manifest.json (extract/v1), README.md, transcript.md when available, requested assets and AI files under --out or output/extract/<slug>/; AI copy is scanned for high-risk ad-law words as warnings only",
            "Offline --check-blueprint <blueprint.json> validates filled new_text slots and writes blueprint-check.json / blueprint-check.md (blueprint-check/v1): unfilled slots, high-risk ad-law words and diversion terms are errors; char budgets, context words and >=12-char overlap with ref_text are warnings; --strict fails with a non-zero exit on errors only",
            "Offline --export-cards <blueprint.json> reuses the check gate (refuses on blocking errors), writes blueprint-check.json / blueprint-check.md and exports a moonpub cards input Markdown with one beat per card (first beat as intro/cover, remaining beats as ## sections); --declare-ai writes ai_generated: true into frontmatter (no AI is called) and --title overrides the card title",
            "Offline --export-brief <blueprint.json> reuses the same check gate and exports a Markdown writing brief (<blueprint>.brief.md by default) listing each filled beat with its char budget and reminders, without echoing reference ref_text; --title overrides the brief title; feed the file to moonpub draft-from-inbox or copy it into moonpub write (no AI is called by this export)",
            "Offline --contact-sheet <local video> uses local ffmpeg to write contact-sheet.png (tile grid, default 9 frames, --sheet-frames 1..=16) and contact-sheet.md (approximate timestamp per tile) so humans can review visual shots; it only samples frames and never removes watermarks or bypasses access controls",
            "--json prints the extract/v1 manifest, blueprint-check/v1 report, blueprint-cards-export/v1 or blueprint-brief-export/v1 summary to stdout; progress stays on stderr",
        ],
    },
    CommandSpec {
        name: "wiki",
        group: Group::Import,
        usage: "wiki import [--from <dir>] [--out <dir>] [--dry-run]",
        summary: "Import the IDE repowiki export into docs/wiki",
        notes: &[
            "Reads <from>/zh/content (default .qoder/repowiki) and writes one Markdown page per export page under <out> (default docs/wiki).",
            "Every page records the blake3 hash of each file it cites, so staleness is decidable without reading the prose.",
            "file:// links are rewritten to repo-relative links; text after the wiki end marker is human-written and survives a re-import.",
            "--dry-run prints the report without writing anything.",
            "Run it from the repository root: cited paths are resolved against the working directory.",
        ],
    },
    CommandSpec {
        name: "bili",
        group: Group::Import,
        usage: "bili <login|search|popular|view|subtitle|whoami|stat|submit|images|article> ...",
        summary: "Read bilibili; submit an archive only with --execute",
        notes: &[
            "bili login — opens a dedicated Chrome profile and waits for you to scan the QR code; saves the session to ~/.config/moonpub/bili-session.json (mode 600) so no BILI_COOKIE is needed afterwards; set MOONPUB_BILI_LOGIN_TIMEOUT_SECS to wait longer than 120s",
            "bili search <keyword> [--page <n>] — public read, no login",
            "bili popular [--page <n>] [--size <n>] — public read, no login",
            "bili view <bvid> — public read, no login",
            "bili subtitle <bvid> [--page <n>] — prints the platform's own subtitle track as a timestamped Markdown script on stdout; needs a session (bili login) or BILI_COOKIE because AI subtitles are only generated for signed-in viewers; it never downloads the video and never transcribes audio",
            "bili subtitle prints the script and nothing else: no risk line and no diagnostics on stdout, so it can be redirected straight into a file",
            "bili whoami — shows a redacted cookie summary, where the credential came from, and whether the session is logged in",
            "bili stat [--what up|trend|source|article] — reads your own creator-center data; needs a session (bili login) or BILI_COOKIE",
            "bili submit --title <text> --file <video> [--cover <image>] [--tid <n>] [--copyright 1|2] [--tag a,b] [--desc <text>] [--article <article.md>] — DRY RUN by default; --execute really uploads and submits; with --article the unified publish ledger blocks already-published articles and records the package-ready result",
            "bili images --text <text> --image <file> [--image <file> ...] [--article <article.md>] — posts one image dynamic (at most 9 images, jpg/png/gif); EXIF/GPS is stripped from every image before upload; DRY RUN by default; --execute really uploads every image and posts",
            "bili article --title <text> --file <article.md> [--category <name-or-id>] [--draft-only] [--article <article.md>] — posts a long-form Bilibili article; the body must have 200-20000 visible characters and the title at most 40; DRY RUN by default, --execute saves a draft then submits it for review, --draft-only stops after saving; published articles cannot be edited, so review the dry run first",
            "--execute hard-refuses before reading credentials or touching the network when an advertising-law copy scan (src/copy_risk.rs) finds any high-risk hit (superlatives / effect promises): submit scans title + desc + tags, images scans the dynamic text, article scans the title + body Markdown; DRY RUN prints a warning but still shows the plan, and notice-level hits only warn",
            "`package-all` bili packages record a non-blocking `copy_risk` block in checks.json; `publish-all --bili-package <dir> --execute` merges the recorded high-risk hits with a fresh rescan of text.txt and refuses before uploading any image while a high-risk hit remains, so legacy packages without the block or text edited after packaging cannot slip through; it also refuses when checks.json marks ai_declaration_required=true (AI refusal checked before the copy-risk refusal).",
            "bili article reads the source Markdown frontmatter `ai_generated: true` (written automatically by the AI writing commands): DRY RUN still prints the plan plus an AI warning, and `--execute` (including `--draft-only`) hard-refuses before reading credentials or saving the draft, with the AI refusal checked before the copy-risk refusal; publish such content manually in the bilibili creator centre and tick the platform AI declaration (remove the frontmatter flag if the text is not AI-generated).",
            "bili article also rescans the title and body for off-platform diversion and contact details (shared src/diversion.rs word list plus bare domains): DRY RUN prints a diversion warning, and `--execute` (including `--draft-only`) hard-refuses before reading credentials or saving the draft, after the AI and copy-risk refusals.",
            "These are bilibili's web endpoints, not the official open platform: the official submission API needs a company account, and a third-party API collection was taken down by bilibili in 2026-01. Account risk is yours.",
            "Public reads never read BILI_COOKIE; only whoami / stat / subtitle / submit --execute / images --execute / article --execute do. BILI_COOKIE overrides the saved session.",
        ],
    },
    CommandSpec {
        name: "youtube",
        group: Group::Publish,
        usage: "youtube <status|auth|upload> ...",
        summary: "Publish a video: official API when credentialed, browser fallback otherwise",
        notes: &[
            "youtube status — prints which OAuth pieces are present and which lane --via auto would pick; it makes no network request at all and never prints a credential value",
            "youtube auth — opens the Google consent page against a localhost callback and saves the refresh token to ~/.config/moonpub/youtube-oauth.json (mode 600); it needs YOUTUBE_CLIENT_ID / YOUTUBE_CLIENT_SECRET first, so a missing client pair points at Cloud Console instead of at this command",
            "youtube upload <video.mp4> [--title <text>] [--desc <text>] [--tag a --tag b] [--privacy private|unlisted|public] [--via auto|api|browser] [--kids yes|no] [--headed] [--article <article.md>] — DRY RUN by default; --execute really uploads; with --article the unified publish ledger blocks already-published articles and records the receipt",
            "Lane choice: with all three OAuth pieces present the upload goes through the official YouTube Data API v3 (videos.insert resumable upload, then a videos.list readback of status.uploadStatus); without them it falls back to the Studio upload page on a dedicated Chrome profile (~/.config/moonpub/youtube-chrome-profile, separate from the WeChat, Xiaohongshu and bilibili profiles). The browser lane is headless by default; --headed opens a visible window for the first login or manual review, and a login page in headless mode is reported as a login timeout with a hint to add --headed. The API lane writes --tag values; the browser lane fills title and description only (tags are not wired into the Studio automation yet).",
            "High-risk ad-law wording in the title, description, or tags (same scanner as xhs-publish) is printed as a warning on the dry run, and --execute (including publish-all --youtube-video ... --execute) refuses with a local build failure (step youtube) before credentials are read or a browser opens, while notice-level hits only warn.",
            "--article <article.md> also reads the article frontmatter `ai_generated: true` (written automatically by the AI writing commands): the preview warns in the warnings section, and --execute (including publish-all --youtube-video ... --execute) refuses before credentials are read or a browser opens, ordered before the copy-risk refusal. Publish such content manually on YouTube and disclose altered or synthetic content when required.",
            "--via api refuses instead of falling back, and --via browser never uses the API even when credentials exist: the two lanes have different risk shapes, so switching one into the other silently is not an option.",
            "--privacy defaults to private: a mistyped flag must not put a video on a public channel page. --title omitted falls back to the file stem, and the preview prints the title it settled on.",
            "--kids accepts only yes or no, and omitting it writes no madeForKids field at all: whether a video is made for children is a COPPA judgement, not something a CLI should guess from a default.",
            "The browser lane never presses Publish for --privacy public even with --execute unless MOONPUB_YOUTUBE_ALLOW_PUBLIC=1 explicitly opts in: it uploads and fills the fields, then stops before the button. Before injecting the file it canonicalizes the video path (CDP resolves relative paths against Chrome's own cwd); wizard lookups and clicks are scoped to ytcp-uploads-dialog (the background editor has same-named radios that look visible), click coordinates are checked with document.elementFromPoint so an overlay backdrop cannot swallow them, and radio clicks are read back via aria-checked / checked. Published requires all four: #done-button clicked, a video id read, title/description readback matching, and the target visibility radio confirmed selected in the wizard; otherwise the receipt stays PackageReady and says why (for example visibility unconfirmed / possibly a private draft).",
            "The browser lane with --headed keeps the window open whenever publication cannot be confirmed (including on error): dropping the browser would abort an in-flight upload, and a re-run would then create a duplicate video. In headless mode it prints a note and closes the browser instead.",
            "Two platform facts constrain retrying: an unverified (testing-status) OAuth app loses its grants after 7 days, and videos.insert has its own daily call bucket separate from the shared per-project quota. A quotaExceeded reply must therefore never be retried in a loop — retrying cannot raise the cap, it only spends the day's allowance faster. Current numbers: docs/COMMANDS.md, section youtube.",
            "MOONPUB_YOUTUBE_WAIT_SECS raises the browser lane's wait for the file input and for the post-publish video id (default 180); MOONPUB_YOUTUBE_CDP_TIMEOUT_MS caps a single CDP call (default 15000), because a crashed page makes CDP calls never return.",
        ],
    },
    CommandSpec {
        name: "twitter-publish",
        group: Group::Publish,
        usage: "twitter-publish [<media>...] [--text <text> | --text-file <file>] [--execute] [--probe] [--headed] [--article <article.md>]",
        summary: "Post text and media to X (Twitter) through the web composer in a dedicated browser profile",
        notes: &[
            "DRY RUN by default: validates the plan and prints the weighted text length without launching a browser; --execute opens x.com/compose/post in its own Chrome profile (~/.config/moonpub/twitter-chrome-profile, separate from WeChat / Xiaohongshu / bilibili / YouTube) and posts one tweet.",
            "One tweet per run: text of at most 280 weighted characters (CJK counts 2, Latin 1, a URL counts 23 via t.co) plus at most 4 images (jpg/jpeg/png/webp/gif) or exactly 1 video (mp4/mov/m4v/webm); mixing images and a video, or more than 4 media, is rejected before the browser opens.",
            "The browser is headless by default (no visible window). Pass --headed to watch the run or to complete the first login yourself in a visible window (username/password plus whatever second factor X asks for); the profile keeps the session, and the login prompt repeats until MOONPUB_TWITTER_WAIT_SECS (default 180) runs out. In headless mode hitting X's login page fails fast with a hint to re-run with --headed.",
            "The receipt records Published only when the CreateTweet response carried a tweet id and the text/media readback matched; otherwise the receipt stays PackageReady and the last note says why. With --headed the window is held open until Enter so an in-flight upload is not aborted; in headless mode it closes after printing that note.",
            "--probe is a read-only DOM snapshot (screenshot, visible controls, file-input candidates) written under MOONPUB_TWITTER_PROBE_DIR (default /tmp/moonpub-twitter-probe); it fills nothing, clicks nothing and never posts. It runs headless by default too; add --headed when you need to see or log in to the page.",
            "With --article the unified publish ledger blocks articles already marked published on twitter and records the receipt; publish-all accepts the same inputs through --twitter-media plus --twitter-text / --twitter-text-file (use --explain to check the plan before --execute), and mark-published closes a receipt that stayed PackageReady.",
            "High-risk ad-law wording in the resolved text (--text or --text-file, same scanner as xhs-publish) is listed as copy_risk_high in the report and printed as a warning on the dry-run; --execute refuses with a local build failure before the publish ledger check or the browser opens, while notice-level hits only warn.",
            "With --article <article.md>, the article frontmatter `ai_generated: true` (written automatically by the AI writing commands) is carried into the report and warned on the dry-run, and --execute (including publish-all --twitter-text / --twitter-text-file --execute) refuses before the publish ledger check or the browser opens, ordered before the copy-risk refusal. Publish such content manually on x.com and label AI-generated content yourself when appropriate.",
            "MOONPUB_TWITTER_PROXY routes the browser through a proxy (Chrome ignores HTTPS_PROXY); MOONPUB_TWITTER_WAIT_SECS bounds login/composer wait (default 180); MOONPUB_TWITTER_POST_WAIT_SECS bounds waiting for the CreateTweet response after clicking Post (default 20); MOONPUB_TWITTER_CDP_TIMEOUT_MS caps one CDP call (default 15000); MOONPUB_TWITTER_MEDIA_WAIT_SECS caps waiting for image/video processing (default 300); MOONPUB_TWITTER_HOLD_SECS keeps a failed window open after stdin EOF.",
            "Progress for every stage (Chrome launch, page load, composer, dialog, text/media, Post click, CreateTweet response) is logged to stderr with elapsed seconds; --json stdout is unchanged. The CreateTweet body is polled per requestId rather than pairing responseReceived/loadingFinished, so a fast response is no longer missed and successful posts no longer wait 180s.",
            "2026-12 composer layout: x.com/compose/post opens a role=\"dialog\" compose dialog on top of the inline composer (the dialog's own Post button stays disabled); --execute closes it first (dialog Close button, then a synthetic Escape) and works in the inline composer, and if the dialog is still open after both attempts it stops without filling or clicking — the receipt stays PackageReady with a dialog problem and the window is held open when --headed (closed with a note in headless mode).",
            "Submit buttons from both eras are accepted: legacy [data-testid=\"tweetButton\"] / tweetButtonInline first, then [role=\"dialog\"] button[data-slot=\"xds-button\"].bg-btn-primary and the global button[data-slot=\"xds-button\"].bg-btn-primary once the dialog is closed.",
            "Attachment, video, progressbar and submit-button counts are scoped to the composer form/dialog, so unrelated progressbars elsewhere on the page are not counted; attachments accept the legacy [data-testid=\"attachments\"] container and the newer img[alt^=\"Preview of \"] previews.",
            "Media readiness differs per kind: images need the button enabled and enough previews (a leftover progressbar does not gate images); videos need at least one video preview, an enabled button and zero progressbars; plain text needs an enabled button and zero progressbars.",
            "X may change the composer markup or show a login challenge at any time; selectors live as constants in src/twitter_publish.rs and were re-aligned against a 2026-12 DOM snapshot (not yet re-run through a real --execute post), so run --probe first when a run stops early — --probe is still read-only and never closes the dialog, fills, clicks or posts.",
        ],
    },
    CommandSpec {
        name: "xhs-keywords",
        group: Group::Import,
        usage: "xhs-keywords <seed> [--depth 1|2] [--headless]",
        summary: "Read Xiaohongshu search suggestions for a seed keyword (no login)",
        notes: &[
            "READ-ONLY and NOT LOGGED IN: it opens the public explore page, types the keyword into the search box and reads the suggestion panel. It never logs in, never presses search, never opens a note and never interacts with anything.",
            "Always runs on a throwaway Chrome profile: it neither reads nor writes ~/.config/moonpub/xhs-session.json, so the same seed gives the same kind of answer for every account.",
            "Opens a real browser window by default. --headless was measured on 2026-12-13 to be refused with an interception page (\"network at risk\", code 300012) on this egress, so the command reports that page instead of pretending the search box is missing.",
            "Suggestions are read from the DOM (.sug-container-wrapper .sug-item) after a settle delay and two identical reads. A bare HTTP call to the suggest endpoint is rejected (measured 2026-12-13: edith returns code -1, www returns a gateway error), so the page has to issue the request itself.",
            "--depth 1 (default) reads the seed's first-level suggestions; --depth 2 also reads one level below each of them. The count per level is whatever the page returns: 10 was measured on 2026-12-13, but it is not a platform promise.",
            "Chinese input goes through CDP Input.insertText; typing it key by key fails because the US keyboard layout has no CJK key definitions.",
            "Every suggestion is also tagged locally by sentence pattern (need / options / decision, plus a what / whether / how cue). The tagger only looks at the word surface: a word that matches no pattern stays `unknown` instead of being forced into a bucket, so the unknown share is usually the largest one.",
            "--json returns every node with its suggestions, plus an intent block with the per-stage counts and one tag per unique keyword.",
        ],
    },
    CommandSpec {
        name: "capabilities",
        group: Group::Integrate,
        usage: "capabilities",
        summary: "List built-in targets with risk and capability metadata",
        notes: &[],
    },
    CommandSpec {
        name: "mcp-config",
        group: Group::Integrate,
        usage: "mcp-config [--client generic|claude|cursor] [--bin <path>]",
        summary: "Print local MCP client config and the setup prompt for AI assistants",
        notes: &[
            "Read-only and offline: prints an mcpServers entry for the local stdio moonpub-mcp server, plus a prompt to paste into your AI assistant.",
            "There is no cloud endpoint, no API key and no OAuth; the server runs on this machine and shells out to the local moonpub CLI.",
            "--client only picks the config file hint; the JSON shape is the same mcpServers block for all three.",
        ],
    },
    CommandSpec {
        name: "workflow-registry",
        group: Group::Integrate,
        usage: "workflow-registry",
        summary: "List workflow contracts for plugins, apps and agents",
        notes: &[],
    },
    CommandSpec {
        name: "wechat-checklist",
        group: Group::Integrate,
        usage: "wechat-checklist",
        summary: "Read-only checklist for positioning, title and read-through",
        notes: &[],
    },
    CommandSpec {
        name: "evidence-status",
        group: Group::Integrate,
        usage: "evidence-status [--strict]",
        summary: "Check required release evidence files",
        notes: &[
            "Only checks that files exist; it does not open or inspect them.",
            "--strict exits non-zero when anything is missing.",
        ],
    },
    CommandSpec {
        name: "release-check",
        group: Group::Integrate,
        usage: "release-check [--strict]",
        summary: "Aggregate release gate status from docs and evidence",
        notes: &["Read-only: no WeChat API, no browser."],
    },
    CommandSpec {
        name: "archive",
        group: Group::Archive,
        usage: "archive <plan|apply|verify> [subcommand options]",
        summary: "Plan, apply and verify Obsidian archive entries (dry-run by default)",
        notes: &[
            "archive plan [--scope <path|glob|category>]... — read-only preview of entries, frontmatter gaps, broken links and target directories; --json emits archive-plan/v1",
            "archive apply --plan <file> --yes — apply a saved plan; without --yes or with a tampered plan it refuses and writes nothing; --json emits archive-result/v1",
            "archive verify [--scope ...] — read-only check for missing required fields, broken links and duplicate archive entries; --json emits archive-verify/v1",
            "Only local files are read; the vault root comes from MOONPUB_KNOWLEDGE_VAULT and MOONPUB_KNOWLEDGE_MAP overrides single mappings; dataless placeholders are skipped and counted",
        ],
    },
    CommandSpec {
        name: "retention",
        group: Group::Archive,
        usage: "retention <scan|apply> [subcommand options]",
        summary: "Classify local artifacts into git/obsidian/discard/manual tiers (dry-run by default)",
        notes: &[
            "retention scan [--root <dir>] — read-only: classifies files as source or derived, sizes them and counts skipped dataless placeholders; --json emits retention-report/v1",
            "retention apply --report <file> --yes — deletes only confirmed discard-tier items from a saved report after a second reference check; without --yes it refuses and deletes nothing; --json emits retention-result/v1",
            "Every keep needs a closed-set reason (referenced, evidence, published, only copy); unreadable or unknown items land in manual review and are never deleted automatically",
        ],
    },
    CommandSpec {
        name: "loop",
        group: Group::Archive,
        usage: "loop <status|review|advice> [subcommand options]",
        summary: "Inspect the input→output→archive→review→optimize→refactor loop and its breaks",
        notes: &[
            "loop status — read-only: six stage records computed from the publish ledger, feedback and archive manifest, plus breaks such as published-without-feedback; --json emits loop/v1",
            "loop review [--window 7d|30d] [--write] — builds the feedback review (default window 30d, dry-run); --write saves the review document; --json emits loop-review/v1",
            "loop advice — read-only optimization/refactor candidates, each marked suggested or watch; --json emits loop-advice/v1",
            "Only local files are read: publish-ledger.json, feedback.jsonl and archive manifests; missing data is reported as missing, never guessed",
        ],
    },
];

/// One global option. Kept as data so the text block and `--json help` cannot
/// drift apart the way the old repeated usage prefix did.
struct GlobalOption {
    flag: &'static str,
    value: Option<&'static str>,
    summary: &'static str,
}

const GLOBAL_OPTIONS_SPEC: &[GlobalOption] = &[
    GlobalOption {
        flag: "--articles",
        value: Some("<path>"),
        summary: "Workspace root that holds Articles/ (default: current dir)",
    },
    GlobalOption {
        flag: "--config",
        value: Some("<path>"),
        summary: "Config file (default: <root>/moonpub.toml)",
    },
    GlobalOption {
        flag: "--json",
        value: None,
        summary: "Machine-readable output",
    },
];

fn global_options_text() -> String {
    let rendered: Vec<(String, &'static str)> = GLOBAL_OPTIONS_SPEC
        .iter()
        .map(|option| {
            let mut flag = option.flag.to_owned();
            if let Some(value) = option.value {
                flag.push(' ');
                flag.push_str(value);
            }
            (flag, option.summary)
        })
        .collect();
    let width = rendered
        .iter()
        .map(|(flag, _)| flag.len())
        .max()
        .unwrap_or(0)
        + 4;
    let mut out = String::from("Global options (before the command):\n");
    for (flag, summary) in rendered {
        out.push_str(&format!("  {flag:<width$}{summary}\n"));
    }
    out.trim_end().to_owned()
}

/// Machine-readable command list for `moonpub --json help`.
///
/// The Obsidian plugin and other callers used to receive the whole help text
/// inside `{"output": "..."}` and had to parse prose to find command names.
///
/// Field order is declaration order (structs, not `json!`): the project's other
/// JSON payloads all lead with `schema_version`, and `json!` would sort the keys
/// alphabetically instead.
pub fn overview_json() -> String {
    let payload = HelpOverview {
        schema_version: HELP_SCHEMA_VERSION,
        moonpub_version: env!("CARGO_PKG_VERSION"),
        global_options: GLOBAL_OPTIONS_SPEC
            .iter()
            .map(GlobalOptionJson::from)
            .collect(),
        groups: Group::ALL
            .iter()
            .map(|group| GroupJson {
                id: group.id(),
                title: group.title(),
            })
            .collect(),
        commands: COMMANDS.iter().map(CommandJson::from).collect(),
        error_codes: ErrorCode::ALL
            .iter()
            .copied()
            .map(ErrorCodeJson::from)
            .collect(),
    };
    serde_json::to_string(&payload).expect("help payload is serializable")
}

/// Machine-readable page for one command, or `None` when the name is unknown.
pub fn for_command_json(name: &str) -> Option<String> {
    let spec = find(name)?;
    let payload = HelpCommandPage {
        schema_version: HELP_SCHEMA_VERSION,
        moonpub_version: env!("CARGO_PKG_VERSION"),
        command: CommandJson::from(spec),
    };
    Some(serde_json::to_string(&payload).expect("help payload is serializable"))
}

/// `moonpub --json help errors`: the same `error_codes[]` slice as the
/// overview, without repeating all 74+ commands.
pub fn error_codes_json() -> String {
    let payload = ErrorCodesPage {
        schema_version: HELP_SCHEMA_VERSION,
        moonpub_version: env!("CARGO_PKG_VERSION"),
        error_schema_version: "error/v1",
        error_codes: ErrorCode::ALL
            .iter()
            .copied()
            .map(ErrorCodeJson::from)
            .collect(),
    };
    serde_json::to_string(&payload).expect("help payload is serializable")
}

/// `moonpub help errors`: the human-readable version of the same registry.
pub fn error_codes_text() -> String {
    let width = ErrorCode::ALL
        .iter()
        .map(|code| code.as_str().len())
        .max()
        .unwrap_or(0)
        + 2;
    let mut out = format!("error/v1 codes ({})\n\n", ErrorCode::ALL.len());
    for code in ErrorCode::ALL {
        out.push_str(&format!(
            "  {:<width$}{}\n",
            code.as_str(),
            code.summary(),
            width = width
        ));
        out.push_str(&format!("      first check: {}\n", code.first_check()));
        out.push_str(&format!("      exit code: {}\n", code.exit_code()));
        if let Some(lesson) = code.lesson() {
            out.push_str(&format!(
                "      lesson: {} — {}\n",
                lesson.doc, lesson.heading
            ));
        }
    }
    out.push_str(
        "\n`next_step` in a real failure is computed at runtime; gate failures\n\
         reuse the report's suggested command. Diagnose in this order: evaluation\n\
         method → environment/config → system itself; read the linked lesson before\n\
         changing code. Machine-readable list:\n\
         moonpub --json help errors\n\n\
         Run `moonpub help` for the command list.\n",
    );
    out
}

const HELP_SCHEMA_VERSION: &str = "help/v1";

#[derive(serde::Serialize)]
struct HelpOverview {
    schema_version: &'static str,
    moonpub_version: &'static str,
    global_options: Vec<GlobalOptionJson>,
    groups: Vec<GroupJson>,
    commands: Vec<CommandJson>,
    /// Full `error/v1` vocabulary, so callers never have to hard-code codes.
    error_codes: Vec<ErrorCodeJson>,
}

#[derive(serde::Serialize)]
struct HelpCommandPage {
    schema_version: &'static str,
    moonpub_version: &'static str,
    command: CommandJson,
}

#[derive(serde::Serialize)]
struct ErrorCodesPage {
    schema_version: &'static str,
    moonpub_version: &'static str,
    error_schema_version: &'static str,
    error_codes: Vec<ErrorCodeJson>,
}

#[derive(serde::Serialize)]
struct ErrorCodeJson {
    code: &'static str,
    summary: &'static str,
    example_next_step: &'static str,
    /// Process exit code for this class, so a caller can branch on `$?` without
    /// hard-coding a table. Same source as `error/v1`'s `error.exit_code`.
    exit_code: u8,
    /// Advisory first check, following evaluation → environment → system.
    first_check: &'static str,
    /// Pointer to the recorded post-mortem, when one exists. Absent, not null,
    /// for codes that have no lesson yet — keeps the payload clean.
    #[serde(skip_serializing_if = "Option::is_none")]
    lesson: Option<LessonRefJson>,
}

#[derive(serde::Serialize)]
struct LessonRefJson {
    doc: &'static str,
    heading: &'static str,
}

impl From<ErrorCode> for ErrorCodeJson {
    fn from(code: ErrorCode) -> Self {
        Self {
            code: code.as_str(),
            summary: code.summary(),
            example_next_step: code.example_next_step(),
            exit_code: code.exit_code(),
            first_check: code.first_check(),
            lesson: code.lesson().map(|lesson| LessonRefJson {
                doc: lesson.doc,
                heading: lesson.heading,
            }),
        }
    }
}

#[derive(serde::Serialize)]
struct GlobalOptionJson {
    flag: &'static str,
    value: Option<&'static str>,
    summary: &'static str,
}

impl From<&GlobalOption> for GlobalOptionJson {
    fn from(option: &GlobalOption) -> Self {
        Self {
            flag: option.flag,
            value: option.value,
            summary: option.summary,
        }
    }
}

#[derive(serde::Serialize)]
struct GroupJson {
    id: &'static str,
    title: &'static str,
}

#[derive(serde::Serialize)]
struct CommandJson {
    name: &'static str,
    group: &'static str,
    usage: &'static str,
    summary: &'static str,
    notes: &'static [&'static str],
}

impl From<&CommandSpec> for CommandJson {
    fn from(spec: &CommandSpec) -> Self {
        Self {
            name: spec.name,
            group: spec.group.id(),
            usage: spec.usage,
            summary: spec.summary,
            notes: spec.notes,
        }
    }
}

/// Full command list, grouped by the task a user is trying to finish.
pub fn overview() -> String {
    let mut out = String::new();
    out.push_str(&format!("MoonPub CLI {}\n", env!("CARGO_PKG_VERSION")));
    out.push_str("Markdown in, publish-ready output out. Local-first, manual publish.\n\n");
    out.push_str("Usage:\n");
    out.push_str("  moonpub <command> [args]\n");
    out.push_str("  moonpub help <command>\n");
    out.push_str("  moonpub help errors\n\n");
    out.push_str(&global_options_text());
    out.push_str("\n\nFirst run:\n  moonpub init --yes && moonpub doctor\n");

    for group in Group::ALL {
        out.push('\n');
        out.push_str(group.title());
        out.push('\n');
        for spec in COMMANDS.iter().filter(|spec| spec.group == group) {
            out.push_str(&format!(
                "  {:<width$}{}\n",
                spec.name,
                spec.summary,
                width = NAME_WIDTH
            ));
        }
    }

    out
}

/// Help page for one command, or `None` when the name is not a command.
pub fn for_command(name: &str) -> Option<String> {
    let spec = find(name)?;
    let mut out = String::new();
    out.push_str(&format!("moonpub {}\n\n", spec.name));
    out.push_str(&format!("  {}\n\n", spec.summary));
    out.push_str("Usage:\n");
    out.push_str(&format!("  moonpub {}\n", spec.usage));
    if !spec.notes.is_empty() {
        out.push_str("\nNotes:\n");
        for note in spec.notes {
            out.push_str(&format!("  - {note}\n"));
        }
    }
    out.push('\n');
    out.push_str(&global_options_text());
    out.push('\n');
    out.push_str(&format!(
        "\nGroup: {} — run `moonpub help` for the full list.\n",
        spec.group.title()
    ));
    Some(out)
}

pub fn is_command(name: &str) -> bool {
    find(name).is_some()
}

fn find(name: &str) -> Option<&'static CommandSpec> {
    COMMANDS.iter().find(|spec| spec.name == name)
}

/// Closest command name for a typo, when one is close enough to be useful.
pub fn suggest(name: &str) -> Option<&'static str> {
    let lowered = name.to_ascii_lowercase();
    // Every name "starts with" the empty string, so guard short inputs first.
    if lowered.len() < 2 {
        return None;
    }
    let mut best: Option<(usize, &'static str)> = None;
    for spec in COMMANDS {
        let distance = edit_distance(&lowered, spec.name);
        let close_enough = distance <= 2 || (lowered.len() >= 3 && spec.name.starts_with(&lowered));
        if close_enough && best.is_none_or(|(best_distance, _)| distance < best_distance) {
            best = Some((distance, spec.name));
        }
    }
    best.map(|(_, name)| name)
}

/// Optimal-string-alignment-lite: plain Levenshtein, small inputs only.
///
/// `pub(crate)` 是因为封面风格名的「你是不是想写 X」也要用它——同一个产品里
/// 两处拼写建议各写一套距离算法，迟早会给出互相矛盾的答案。
pub(crate) fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0usize; b.len() + 1];
    for (i, ca) in a.iter().enumerate() {
        cur[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let substitution = prev[j] + usize::from(ca != cb);
            cur[j + 1] = substitution.min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_command_has_usage_and_summary() {
        for spec in COMMANDS {
            assert!(!spec.name.is_empty());
            assert!(!spec.usage.is_empty(), "{} has no usage", spec.name);
            assert!(!spec.summary.is_empty(), "{} has no summary", spec.name);
            assert!(
                !spec.summary.ends_with('.'),
                "{} summary should not end with a period",
                spec.name
            );
        }
    }

    #[test]
    fn command_names_are_unique() {
        let mut seen = HashSet::new();
        for spec in COMMANDS {
            assert!(seen.insert(spec.name), "duplicate command: {}", spec.name);
        }
    }

    /// Notes are full English sentences shared by the human page and `--json
    /// help` (help/v1), which agents consume. A whole Chinese sentence slipped
    /// into the intake-video note and only surfaced in review; keep notes free
    /// of Han characters so it cannot drift again.
    ///
    /// Deliberately checks *notes only*: usage placeholders like `<一句话>`
    /// and WeChat backend terms like `原创 / 赞赏` are intentional and match
    /// docs/COMMANDS.md. Localized prose lives in COMMANDS_ZH.md.
    #[test]
    fn help_notes_are_english_sentences() {
        fn has_han(s: &str) -> bool {
            s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
        }
        for spec in COMMANDS {
            for note in spec.notes {
                assert!(
                    !has_han(note),
                    "{} note mixes a Chinese sentence into the English help registry: {note}",
                    spec.name
                );
            }
        }
    }

    #[test]
    fn overview_lists_every_group_and_command() {
        let text = overview();
        for group in Group::ALL {
            assert!(
                text.contains(group.title()),
                "missing group {}",
                group.title()
            );
        }
        for spec in COMMANDS {
            assert!(text.contains(spec.name), "missing command {}", spec.name);
        }
    }

    /// The old help repeated the global-option prefix on every usage line.
    #[test]
    fn overview_states_global_options_once() {
        let text = overview();
        assert_eq!(text.matches("[--articles <path>]").count(), 0);
        assert_eq!(text.matches("--articles <path>").count(), 1);
    }

    #[test]
    fn overview_fits_on_one_screen() {
        // Kept as a soft ceiling, not an exact count: adding a real command
        // (e.g. `memoir`, 2026-12-08) legitimately adds one line. The ceiling
        // was 80; `xhs-analyze` (2026-12-13) pushed the overview to 81, and
        // `xhs-keywords` (2026-12-13) pushed it to 82, and `channels-doctor`
        // (2026-12-14) to 84, `channels-package` (2026-12-14) to 85,
        // `channels-image-post` (2026-12-14) to 86, `kuaishou-package`
        // (2026-12-14) to 87, `channels-publish` (2026-12-14) to 88,
        // `douyin-package` (2026-12-14) to 89, `douyin-publish`
        // (2026-12-14) to 90, `wechat-image` (2026-12-14) to 91, and
        // `youtube` (2026-12-14) to 92,
        // `publish-status` / `publish-all` (2026-12-16) to 94,
        // `kuaishou-publish` (2026-12-16) to 95, and
        // `package-all` (2026-12-16) to 96, `publish-tupian`
        // (2026-12-17) to 97, and `inspect-tupian` (2026-12-17) to 98, and
        // `xhs-skill-upload` (2026-12-17) to 99, and
        // `twitter-publish` (2026-12-18) and `feedback` (2026-12-20) to 101,
        // and `mcp-config` (2026-12-22) to 102, and `xhs-longform` /
        // `douyin-article` (2026-12-22) to 104, and the Archive & knowledge
        // loop group with `archive` / `retention` / `loop` (2026-12-23) to 109 —
        // twenty-four lines past a strict 80-row terminal. This guard catches
        // accidental duplication or runaway prose, not the command set;
        // bump it again only for a real command, and say which one.
        // `extract` (2026-12-25) pushed it to 110.
        // `draft-audit` (2026-12-27) pushed it to 111.
        // `apply-suggestion` (2026-12-27) pushed it to 112.
        let lines = overview().lines().count();
        assert!(lines <= 112, "overview grew to {lines} lines");
    }

    #[test]
    fn command_page_shows_usage_and_group() {
        let page = for_command("render").expect("render is a command");
        assert!(page.contains("moonpub render <article.md>"));
        assert!(page.contains("Render & review"));
    }

    #[test]
    fn command_page_carries_notes_for_commands_that_need_them() {
        let page = for_command("push").expect("push is a command");
        assert!(page.contains("auth_method"));
        assert!(page.contains("--temporary-profile"));
    }

    /// Regression guard: the radar page used to document only `add` and
    /// `analyze`, so `list` / `import` / `suggest` / `scrape` were invisible
    /// to anyone reading `moonpub help radar`.
    #[test]
    fn radar_help_page_lists_every_subcommand() {
        let page = for_command("radar").expect("radar is a command");
        for sub in [
            "add", "list", "import", "analyze", "suggest", "scrape", "velocity", "lowfans",
        ] {
            assert!(
                page.contains(&format!("radar {sub}")),
                "help radar omits `radar {sub}`"
            );
        }
    }

    /// Regression guard: the feedback page must list every subcommand so
    /// `add` / `report` / `brief` / `sync-xhs` do not go invisible like radar once did.
    #[test]
    fn feedback_help_page_lists_every_subcommand() {
        let page = for_command("feedback").expect("feedback is a command");
        for sub in ["add", "list", "report", "brief", "sync-xhs", "lesson"] {
            assert!(
                page.contains(&format!("feedback {sub}")),
                "help feedback omits `{sub}`"
            );
        }
    }

    /// The human-facing command lists (both READMEs and docs/COMMANDS*.md) used
    /// to drift from the registry — both READMEs missed 7 registered commands.
    /// Every registered name must appear in each list.
    #[test]
    fn human_facing_command_lists_cover_every_command() {
        const README: &str = include_str!("../README.md");
        const README_ZH: &str = include_str!("../README_zh.md");
        const COMMANDS_DOC: &str = include_str!("../docs/COMMANDS.md");
        const COMMANDS_DOC_ZH: &str = include_str!("../docs/COMMANDS_ZH.md");
        for spec in COMMANDS {
            let needle = format!("moonpub {}", spec.name);
            for (label, text) in [
                ("README.md", README),
                ("README_zh.md", README_ZH),
                ("docs/COMMANDS.md", COMMANDS_DOC),
                ("docs/COMMANDS_ZH.md", COMMANDS_DOC_ZH),
            ] {
                assert!(
                    text.contains(&needle),
                    "{label} is missing `moonpub {}`",
                    spec.name
                );
            }
        }
    }

    /// When a usage line ends in `...` it punts per-variant details to the
    /// notes, so every `<a|b|c>` variant must be named there. Without this,
    /// adding a seventh `radar` subcommand would again leave it undocumented.
    #[test]
    fn usage_variants_that_punt_details_are_all_in_notes() {
        for spec in COMMANDS {
            if !spec.usage.ends_with("...") {
                continue;
            }
            let Some((_, tail)) = spec.usage.split_once('<') else {
                continue;
            };
            let Some((variants, _)) = tail.split_once('>') else {
                continue;
            };
            if !variants.contains('|') {
                continue;
            }
            let notes_tokens: HashSet<&str> = spec
                .notes
                .iter()
                .flat_map(|note| note.split(|c: char| !c.is_alphanumeric()))
                .collect();
            for variant in variants.split('|') {
                assert!(
                    notes_tokens.contains(variant),
                    "{}: variant `{variant}` missing from notes",
                    spec.name
                );
            }
        }
    }

    #[test]
    fn unknown_command_has_no_page() {
        assert!(for_command("rendr").is_none());
        assert!(!is_command("rendr"));
        assert!(is_command("render"));
    }

    #[test]
    fn suggest_finds_close_typos() {
        assert_eq!(suggest("rendr"), Some("render"));
        assert_eq!(suggest("prefligth"), Some("preflight"));
        assert_eq!(suggest("pus"), Some("push"));
    }

    #[test]
    fn suggest_stays_quiet_for_unrelated_words() {
        assert_eq!(suggest("banana"), None);
        assert_eq!(suggest(""), None);
    }

    #[test]
    fn edit_distance_matches_known_values() {
        assert_eq!(edit_distance("", ""), 0);
        assert_eq!(edit_distance("abc", "abc"), 0);
        assert_eq!(edit_distance("cat", "cot"), 1);
        assert_eq!(edit_distance("abc", ""), 3);
    }

    #[test]
    fn overview_json_lists_every_command_once() -> Result<(), Box<dyn std::error::Error>> {
        let payload: serde_json::Value = serde_json::from_str(&overview_json())?;
        assert_eq!(payload["schema_version"], "help/v1");
        assert_eq!(payload["moonpub_version"], env!("CARGO_PKG_VERSION"));

        let commands = payload["commands"]
            .as_array()
            .ok_or("commands should be an array")?;
        assert_eq!(commands.len(), COMMANDS.len());

        let mut seen = HashSet::new();
        for command in commands {
            let name = command["name"].as_str().ok_or("name should be a string")?;
            assert!(seen.insert(name), "duplicate command in json: {name}");
            assert!(
                command["usage"]
                    .as_str()
                    .is_some_and(|usage| !usage.is_empty()),
                "{name} has no usage"
            );
            assert!(
                command["notes"].is_array(),
                "{name} notes should be an array, even when empty"
            );
        }
        Ok(())
    }

    #[test]
    fn overview_json_group_ids_cover_every_group() -> Result<(), Box<dyn std::error::Error>> {
        let payload: serde_json::Value = serde_json::from_str(&overview_json())?;
        let groups = payload["groups"]
            .as_array()
            .ok_or("groups should be an array")?;
        let ids: Vec<&str> = groups
            .iter()
            .filter_map(|group| group["id"].as_str())
            .collect();
        assert_eq!(
            ids,
            [
                "start",
                "write",
                "render",
                "publish",
                "import",
                "integrate",
                "archive"
            ]
        );
        // 每个命令的 group 必须是已声明的 id 之一，否则消费方按 id 分组会漏。
        let commands = payload["commands"]
            .as_array()
            .ok_or("commands should be an array")?;
        for command in commands {
            let group = command["group"]
                .as_str()
                .ok_or("group should be a string")?;
            assert!(ids.contains(&group), "undeclared group id: {group}");
        }
        Ok(())
    }

    #[test]
    fn overview_json_global_options_match_the_text_block() -> Result<(), Box<dyn std::error::Error>>
    {
        let payload: serde_json::Value = serde_json::from_str(&overview_json())?;
        let options = payload["global_options"]
            .as_array()
            .ok_or("global_options should be an array")?;
        assert_eq!(options.len(), GLOBAL_OPTIONS_SPEC.len());

        let text = overview();
        for (option, spec) in options.iter().zip(GLOBAL_OPTIONS_SPEC) {
            assert_eq!(option["flag"], spec.flag);
            assert_eq!(option["summary"], spec.summary);
            assert_eq!(
                text.matches(spec.flag).count(),
                1,
                "{} should appear once in the text overview",
                spec.flag
            );
        }
        Ok(())
    }

    #[test]
    fn command_json_page_matches_the_registry() -> Result<(), Box<dyn std::error::Error>> {
        let payload: serde_json::Value =
            serde_json::from_str(&for_command_json("cover").ok_or("cover is a command")?)?;
        assert_eq!(payload["schema_version"], "help/v1");
        assert_eq!(payload["command"]["name"], "cover");
        assert_eq!(payload["command"]["group"], "render");
        assert!(
            payload["command"]["usage"]
                .as_str()
                .is_some_and(|usage| usage.starts_with("cover <article.md>"))
        );
        Ok(())
    }

    #[test]
    fn command_json_page_rejects_unknown_names() {
        assert!(for_command_json("rendr").is_none());
        assert!(for_command_json("").is_none());
    }

    #[test]
    fn overview_json_exposes_the_full_error_code_registry() -> Result<(), Box<dyn std::error::Error>>
    {
        let payload: serde_json::Value = serde_json::from_str(&overview_json())?;
        let codes = payload["error_codes"]
            .as_array()
            .ok_or("error_codes should be an array")?;
        assert_eq!(codes.len(), ErrorCode::ALL.len());
        for (entry, code) in codes.iter().zip(ErrorCode::ALL) {
            assert_eq!(entry["code"], code.as_str());
            assert_eq!(entry["summary"], code.summary());
            assert_eq!(entry["example_next_step"], code.example_next_step());
            assert_eq!(entry["exit_code"], code.exit_code());
            assert_eq!(entry["first_check"], code.first_check());
            match code.lesson() {
                Some(lesson) => {
                    assert_eq!(entry["lesson"]["doc"], lesson.doc);
                    assert_eq!(entry["lesson"]["heading"], lesson.heading);
                }
                None => assert!(
                    entry["lesson"].is_null(),
                    "{} should omit lesson",
                    code.as_str()
                ),
            }
        }
        Ok(())
    }

    #[test]
    fn error_codes_page_matches_the_overview() -> Result<(), Box<dyn std::error::Error>> {
        let overview: serde_json::Value = serde_json::from_str(&overview_json())?;
        let page: serde_json::Value = serde_json::from_str(&error_codes_json())?;
        assert_eq!(page["schema_version"], "help/v1");
        assert_eq!(page["error_schema_version"], "error/v1");
        assert_eq!(page["error_codes"], overview["error_codes"]);
        assert!(
            page["commands"].is_null(),
            "the page should not repeat commands"
        );
        Ok(())
    }

    #[test]
    fn error_codes_text_lists_every_code() {
        let text = error_codes_text();
        for code in ErrorCode::ALL {
            assert!(
                text.contains(code.as_str()),
                "{} is missing from `moonpub help errors`",
                code.as_str()
            );
        }
        assert!(text.contains("moonpub --json help errors"));
        // `errors` is a help topic, not a command, so it must not appear in the
        // command registry that `help <command>` dispatches on.
        assert!(for_command(ERROR_TOPIC).is_none());
    }
}
