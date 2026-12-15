# MoonPub Recommended Workflows

This document answers one question only:

**If I am using MoonPub for the first time, which path should I take now?**

Do not start by reading all commands. The current recommendation is: if you work in Obsidian, open the `MoonPub homepage workspace` first, then choose one of the three main paths below based on your content source.

If you want not a full workflow description but "what exactly should I click or run first so I don't get lost", see [FIRST_RUN_WALKTHROUGH_ZH.md](FIRST_RUN_WALKTHROUGH_ZH.md) (Chinese).

MoonPub's workflow main line can be summarized in one sentence:

**Material enters local Markdown first, drafts are confirmed by you, and WeChat publishing is advanced last.**

This is why Feishu and photo flows both stop at `--draft --preview` by default, instead of pushing directly. This lets users keep the original material, see the draft path, revise and add images repeatedly, and only then explicitly move to a WeChat draft.

## Decide which kind of user you are

### Path A: You already have a Markdown article

This path fits you if:

- You already write in Obsidian / Markdown
- You already have a complete draft
- You mainly want to format the article and publish it to WeChat

### Path B: You start from Feishu Minutes / voice records

This path fits you if:

- Your content is not yet an article, just a transcript
- You want to organize the material into a draft first
- You want to review the content before publishing to WeChat

### Path C: You start from life photos

This path fits you if:

- You already have a set of photos on your phone you want to keep
- You want to organize the photos into a draft instead of leaving them deep in the album
- You want to confirm the recording style before deciding whether to publish to WeChat

### Path D: You have a finished article and want it on several platforms

This path fits you if:

- The article is written and you refuse to rebuild artwork per platform
- You accept one command per platform, as long as each one is short and copy-pasteable
- You are willing to do a single human check right before publishing

---

## Path A: Existing article → Local preview → WeChat draft

This is the most basic, stable, and easy-to-understand main path.

### Step 1: Create or prepare the article

```bash
moonpub new "My first article"
```

Or use an existing Markdown file directly.

### Step 2: Render and preview locally first

```bash
moonpub render Articles/drafts/My-first-article.md
moonpub preview Articles/drafts/My-first-article.md
```

This step only processes local files and does not need WeChat credentials.

Check:

- Whether the title, summary, and paragraphs look right
- Whether the typography theme fits
- Whether images, blockquotes, and code blocks render correctly

### Step 3: Generate a cover if needed

```bash
moonpub cover Articles/drafts/My-first-article.md --style literary --screenshot
```

### Step 4: Push to a WeChat draft

```bash
moonpub push Articles/drafts/My-first-article.md --render
```

Prerequisites:

- `WECHAT_APPID` is configured
- `WECHAT_SECRET` is configured
- The current machine IP is on the WeChat whitelist

### Step 5: Assisted backend configuration and preview send

```bash
moonpub configure
```

It tries to complete:

- Original statement
- Reward
- Comments
- Creation source
- Mobile preview send

### Step 6: Manual confirmation and publish in the WeChat backend

MoonPub's product boundary is always:

- Help you push content to a "publishable state"
- Not replace your final publish confirmation

---

## Path B: Feishu Minutes → Draft → Preview → WeChat draft

This is currently the second main path worth promoting.

It is not "publish directly", but:

**Organize the material into a draft first, then let you decide whether to continue.**

### Recommended default: conservative path

```bash
moonpub --articles "<Obsidian path>" intake feishu --latest --draft --preview
```

Or:

```bash
moonpub --articles "<Obsidian path>" intake feishu --minute-token <token> --draft --preview
```

This path does four things:

1. Import the Feishu Minutes record into `Inbox/Feishu/`
2. Generate an editable article draft
3. Render a local HTML preview
4. Stop and wait for your review

### What to do next

After the draft is generated, prioritize these three follow-up actions:

- `edit_path`: continue editing, add images, reduce AI flavor
- `preview_command`: continue checking local typography
- `push_command`: push to WeChat draft after confirming

Recommended order:

1. Edit first
2. Check local preview
3. Push to WeChat draft last

### Fast mode: only when you clearly want to fast-forward

```bash
moonpub --articles "<Obsidian path>" intake feishu --latest --draft --push
```

Only use this when:

- You are already familiar with this pipeline
- You confirm this content does not need multiple rounds of revision
- You are willing to enter the WeChat draft and review there

### After the Feishu path enters the WeChat draft

The second half is exactly the same as a normal article:

```bash
moonpub configure
```

Then:

- Mobile preview
- Manual backend confirmation
- Publish

---

## Path C: Photos → Draft → Preview → WeChat draft

This path, like Feishu, is:

**Organize the material into a draft first, then let you decide whether to continue.**

### Recommended default: conservative path

```bash
moonpub --articles "<Obsidian path>" intake photos photos/day1 --draft --preview
```

Or:

```bash
moonpub --articles "<Obsidian path>" intake photos photos/day1 photos/day2 --draft --preview
```

If you really need to extract visible information from the photos themselves, not just organize file metadata, explicitly opt in after confirming the outbound scope:

```bash
moonpub --articles "<Obsidian path>" intake photos photos/day1 --analyze-images --draft --preview
```

`--analyze-images` only supports OpenAI, uploads up to 5 jpg/jpeg/png/webp images, 8 MiB per image, 20 MiB total. Results are treated only as "needs human verification" auxiliary information in Inbox and do not automatically advance to a WeChat draft.

This path does four things:

1. Archive a set of real photos into `Inbox/Photos/`
2. Generate an editable article draft
3. Render a local HTML preview
4. Stop and wait for your review

### What to do next

After the photo draft is generated, the recommended order is similar to Feishu:

1. First check whether the draft faithfully records the set of photos
2. Then check the local preview
3. Finally decide whether to push to a WeChat draft

### When this path fits

Typical scenarios:

- A set of photos after running, walking, or traveling
- Want to keep "what happened this day" as a draft first
- Don't want the photos to end up only in the album

---

## Path D: One article -> WeChat / Xiaohongshu / bilibili

The goal of this path is narrow: **one article in, one command per platform out, no
manual layout in between.** It differs from A/B/C only in where the images come from -
Path D typesets the article's own text, so there is no photo shoot, no design tool and
no image API call.

```bash
# 0) prepare the article (same as Path A)
moonpub render article.md

# 1) WeChat: one command down to a phone preview
moonpub ship article.md --style literary

# 2) vertical cards: article -> <slug>.cards/NN.png (1080x1440, 01 is the cover)
moonpub cards article.md --png

# 3) Xiaohongshu: build a compliance package from the card directory (local, no login)
moonpub xhs-package <dir> --cards <slug>.cards --out <pkg> --article article.md --tags 'writing|tools'

# 4) Xiaohongshu: actually post (preflight by default, --execute publishes)
moonpub xhs-publish <pkg> --note note-01 --execute --headed

# 5) bilibili image post: reuse the same cards (dry run by default)
moonpub bili images --text "<body>" --image <slug>.cards/01.png --image <slug>.cards/02.png --execute
```

> Prerequisite: article paths resolve against the **Articles root** (`resolve_config` walks up from the
> current directory looking for `moonpub.toml`). Run this from elsewhere in the repo and pin the root:
> `moonpub --articles . cards article.md --png`. Otherwise the absolute path in the error points at a
> different workspace - it reads like "file not found" but it is really "wrong root".

### Three things still done by a human

Not leftover automation - these three should not be delegated:

- **Choosing and editing copy**: `publish-copy.md` offers candidate titles, body and tags;
  pick one or rewrite it.
- **Looking at the images**: whether a card fits is now measured, not guessed (see below), but edge
  clipping, awkward line breaks and taste are pixel problems a program can only judge
  heuristically (same trade-off as `cover-safe-zone`).
- **Judging forbidden words**: a red package prints the word that hit. If it is a product name
  the article is about (an article on WeChat tooling will contain "WeChat"), rebuild with
  `--allow-terms <word>`; if it is steering copy such as "scan the QR code" or "add me",
  rewrite the copy instead of waiving it.

### Verified and not verified (do not read the first as the second)

- Measured (macOS, 2026-12-14): step 2 really produced 1080x1440 PNG files plus `manifest.json`
  (`cards: N` in the summary counts **inner** pages; the file total is `N+1` and `01` is always the
  cover); step 3 packaged from the card directory, printed why a forbidden word blocked it, and with
  `--allow-terms` reached `overall_passed: true` with the waiver recorded inside the package.
- Measured (macOS, 2026-12-14, later that evening): when a card does not fit, `cards --png` **stops
  hard** (exit code 65, spilling pixels named per card, and the truncated PNG plus the previous
  `manifest.json` are deleted). The gate is the browser's own measurement, not the layout model's
  estimate.
- Measured (earlier, see `docs/XHS_PUBLISH_ZH.md`): a **photo** package really published to
  Xiaohongshu and landed in the backend.
- Measured (macOS, 2026-12-14, later that evening): a **card** package published end to end to
  Xiaohongshu. Three anchors agree: `xhs-evidence published` reports `note-01` as posted,
  `xhs-evidence check` says FRESH, and the ledger entry and the success-page screenshot carry the
  same timestamp; `compliance.json` records `source_kind: cards` and `source_input_formats: [.png]`,
  so the seven images really are the rendered cards. Log:
  `writing/assets/2026-12-14-card-fit/evidence/16-xhs-cards-publish.txt`. **Not judged**: the success
  page only proves the submission went through; whether the note stays publicly visible still needs
  a manual look in note management (same caveat as the photo package).
- Not measured: `bili images` fed with `cards` output. The command itself has really posted (photo
  input); swapping the input to card PNG output has not been run through once.

---

## Which path to use when

### Use Path A if you already have a complete article

Typical scenarios:

- You wrote the article in Obsidian
- You already organized the structure locally
- You mainly care about typography and publishing

### Use Path B if you only have material right now

Typical scenarios:

- Voice thoughts after a run
- Feishu Minutes transcript
- Temporarily recorded ideas
- Meeting / walking / reading fragments

### Use Path C if you mainly want to organize photos

Typical scenarios:

- A set of life photos from the same day on your phone
- Want to first record the photos based on real information
- Add feelings and context later

---

## Currently recommended first-time order

If you are using MoonPub for the first time, try in this order:

1. Run the local-only part of Path A first to confirm you like the generated article and typography
2. If you installed the plugin, open the `MoonPub homepage workspace`
3. Then try the Feishu path to confirm you accept the "material → draft → preview → push" rhythm
4. If you have life photo material, try the photo path
5. Finally enter real WeChat official account publishing

Reasons:

- Path A is the easiest to understand
- Path B best demonstrates future product potential
- Path C shows that MoonPub already has a multi-source shape
- The plugin homepage is starting to play the unified entry role
- After all three are working, you can understand MoonPub's product shape more completely

---

## Remember this product principle

MoonPub is currently not an "auto-publishing robot".

The most reasonable way to understand it now is:

**A local-first multi-platform publishing workbench: write once, ship everywhere you own.**

It is good at:

- Organizing content for you
- Generating drafts
- Completing typography
- Pushing to WeChat drafts
- Reducing repeated backend clicks

But whether the content is suitable and whether to publish is still confirmed by you.
