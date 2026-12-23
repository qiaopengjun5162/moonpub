import assert from "node:assert/strict";
import { after, test } from "node:test";
import { build } from "esbuild";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const outputDir = await mkdtemp(join(tmpdir(), "moonpub-plugin-tests-"));
const outputFile = join(outputDir, "workflow-ui.mjs");

await build({
  entryPoints: ["workflow-ui.ts"],
  bundle: true,
  format: "esm",
  outfile: outputFile,
  platform: "node",
  target: "node20",
});

const ui = await import(pathToFileURL(outputFile).href);

after(async () => {
  await rm(outputDir, { force: true, recursive: true });
});

test("homepage context labels and first-run guidance stay aligned", () => {
  assert.equal(ui.contextKindLabel("markdown"), "当前打开的是 Markdown 文章");
  assert.match(ui.firstRunSteps("markdown")[0], /检查当前文章/);

  assert.equal(ui.contextKindLabel("photo"), "当前打开的是图片");
  assert.match(ui.firstRunSteps("photo")[0], /导入当前图片目录/);

  assert.equal(ui.contextKindLabel("none"), "当前没有打开文件");
  assert.match(ui.firstRunSteps("none")[0], /飞书素材入口/);
});

test("workspace paths hide private prefixes when a known workspace segment exists", () => {
  assert.equal(ui.workspacePathLabel("/private/vault/Inbox/Feishu/note.md"), "Inbox/Feishu/note.md");
  assert.equal(ui.workspacePathLabel("/private/vault/Articles/drafts/article.md"), "Articles/drafts/article.md");
  assert.equal(ui.workspacePathLabel("relative/article.md"), "relative/article.md");
});

test("layout theme summaries expose picker-ready labels", () => {
  const geekBlack = {
    id: "geek-black",
    title: "极客黑",
    best_for: "终端感 AI / Rust / Web3 工程复盘",
    cover_style: "geek-black",
    recipe_ids: ["tech-post", "ai-engineering-note"],
  };

  assert.equal(
    ui.layoutThemeGroupLine({
      id: "tech-ai",
      title: "技术 / AI / 系统",
      themes: ["geek", "geek-black", "blueprint"],
    }),
    "技术 / AI / 系统：geek / geek-black / blueprint",
  );
  assert.equal(
    ui.layoutThemeSpotlightLine(geekBlack),
    "极客黑（geek-black）：终端感 AI / Rust / Web3 工程复盘｜封面 geek-black｜配方 tech-post / ai-engineering-note",
  );
  assert.equal(ui.layoutThemeFrontmatterSnippet(geekBlack), "theme: geek-black");
  assert.equal(
    ui.layoutThemeCoverCommand(geekBlack, "/vault/My Article.md"),
    "moonpub cover '/vault/My Article.md' --style geek-black --screenshot",
  );
  assert.equal(
    ui.layoutThemeCoverCommand(geekBlack),
    "moonpub cover article.md --style geek-black --screenshot",
  );
});

test("article theme status explains explicit, inherited, and legacy states", () => {
  assert.equal(
    ui.articleThemeStatusLine("geek-black", "article_frontmatter", "geek-black"),
    "当前文章已显式配置：theme: geek-black",
  );
  assert.equal(
    ui.articleThemeStatusLine(null, "wechat_config", "blueprint"),
    "当前文章没有显式 theme，实际继承 moonpub.toml：theme: blueprint",
  );
  assert.equal(
    ui.articleThemeStatusLine(null, "default", "default"),
    "当前文章没有显式 theme，也没有配置默认主题，实际使用：theme: default",
  );
  assert.match(ui.articleThemeStatusLine(undefined, undefined), /当前 CLI 未返回主题字段/);
});

test("current article theme helpers derive snippets, covers, and recipe hints", () => {
  const blueprint = {
    id: "blueprint",
    title: "蓝图",
    best_for: "系统设计 / 架构拆解 / 协议说明",
    cover_style: "blueprint",
    recipe_ids: ["system-design-review"],
  };
  const spotlights = [blueprint];

  assert.equal(ui.findThemeSpotlight(spotlights, " blueprint "), blueprint);
  assert.equal(ui.findThemeSpotlight(spotlights, "geek-black"), null);
  assert.equal(ui.articleThemeFrontmatterSnippet("blueprint"), "theme: blueprint");
  assert.equal(
    ui.articleThemeCoverCommand("blueprint", "/vault/System Review.md", blueprint),
    "moonpub cover '/vault/System Review.md' --style blueprint --screenshot",
  );
  assert.equal(
    ui.articleThemeCoverCommand("fieldnote"),
    "moonpub cover article.md --style warm --screenshot",
  );
  assert.match(ui.articleThemeRecipeHint(blueprint), /system-design-review/);
  assert.match(ui.articleThemeRecipeHint(null), /没有命中重点主题配方/);
});

test("one-click cover command always pins a non-yellow style and asks for a PNG", () => {
  const subcmd = ui.coverCommandForActiveFile();

  // buildArgs 把 subcmd 拆词后把文章路径追加到末尾，所以顺序必须是 flag 在前。
  assert.match(subcmd, /^cover /);
  assert.match(subcmd, /--style geek-black\b/);
  assert.match(subcmd, /--screenshot\b/);

  // 黄名单不能悄悄混进默认命令：不指定 --style 时 CLI 会回退到 editorial。
  for (const style of ui.YELLOWISH_COVER_STYLES) {
    assert.ok(!subcmd.includes(`--style ${style}`), `默认封面命令踩了黄名单 ${style}`);
  }
  assert.ok(ui.YELLOWISH_COVER_STYLES.includes("editorial"));
  assert.ok(ui.YELLOWISH_COVER_STYLES.includes("warm"));
  assert.ok(ui.YELLOWISH_COVER_STYLES.includes("serif"));
  // literary 是近黑底+金色细线，与 Rust 侧 YELLOWISH_STYLES 的判定保持一致。
  assert.ok(!ui.YELLOWISH_COVER_STYLES.includes("literary"));
});

test("package-all command builds next to the article and strips the md suffix", () => {
  assert.equal(ui.packageAllOutDir("/vault/Articles/我的 文章.md"), "/vault/Articles/我的 文章.packages");
  assert.equal(ui.packageAllOutDir("/vault/Articles/note.markdown"), "/vault/Articles/note.markdown.packages");
  assert.equal(ui.packageAllOutDir("/vault/Articles/note"), "/vault/Articles/note.packages");
  assert.equal(ui.packageAllOutDir("C:\\vault\\Articles\\note.md"), "C:/vault/Articles/note.packages");

  assert.deepEqual(ui.packageAllArgs("/vault/Articles/note.md", "/vault/Articles/note.packages"), [
    "package-all",
    "/vault/Articles/note.md",
    "--out",
    "/vault/Articles/note.packages",
  ]);
});

test("package-all platform lines keep fixed order and surface failure reasons", () => {
  const platforms = {
    bili: { status: "skipped", out: "/pkg/bili", overall_passed: null, failure_hint: null, error: null },
    channels: { status: "built", out: "/pkg/channels-image-post", overall_passed: true, failure_hint: null, error: null },
    douyin: {
      status: "built",
      out: "/pkg/douyin",
      overall_passed: false,
      failure_hint: "标题 30 字超过 20 字上限",
      error: null,
    },
    kuaishou: {
      status: "error",
      out: "/pkg/kuaishou",
      overall_passed: null,
      failure_hint: null,
      error: "禁词命中：xyz",
    },
    xhs: { status: "built", out: "/pkg/xhs", overall_passed: true, failure_hint: null, error: null },
  };

  assert.deepEqual(ui.packageAllPlatformLines(platforms), [
    "小红书：通过 → /pkg/xhs",
    "抖音：未通过 → /pkg/douyin（标题 30 字超过 20 字上限）",
    "快手：失败 → /pkg/kuaishou（禁词命中：xyz）",
    "视频号：通过 → /pkg/channels-image-post",
    "B 站：跳过 → /pkg/bili",
  ]);
  assert.deepEqual(ui.packageAllPlatformLines(null), []);
});

test("package-all next step copies the manifest preview command or a readable hint", () => {
  assert.equal(
    ui.packageAllNextStepLine("moonpub publish-all a.md --platforms xhs --material /pkg"),
    "moonpub publish-all a.md --platforms xhs --material /pkg",
  );
  assert.match(ui.packageAllNextStepLine(null), /没有可直接交给 publish-all 的通过包/);
  assert.match(ui.packageAllNextStepLine("   "), /没有可直接交给 publish-all 的通过包/);
});

test("package-all failure message prefers the json error envelope over stderr noise", () => {
  const stdout = JSON.stringify({
    schema_version: "package-all error/v1",
    ok: false,
    command: "package-all",
    error: "部分平台打包失败（manifest 已写入 /pkg/manifest.json）：小红书：标签含禁词 \"公众号\"",
  });

  assert.equal(
    ui.packageAllFailureMessage(stdout, "Error: package-all failed: ..."),
    "部分平台打包失败（manifest 已写入 /pkg/manifest.json）：小红书：标签含禁词 \"公众号\"",
  );
  assert.equal(ui.packageAllFailureMessage("not json", "  boom  "), "boom");
  assert.equal(ui.packageAllFailureMessage("", ""), "未知错误");
  assert.equal(
    ui.packageAllFailureMessage(JSON.stringify({ command: "other", error: "x" }), "stderr"),
    "stderr",
  );
});

test("replacing the homepage closes the old modal before opening the new one", () => {
  const events = [];
  const oldModal = { close: () => events.push("old:close"), open: () => events.push("old:open") };
  const newModal = { close: () => events.push("new:close"), open: () => events.push("new:open") };

  assert.equal(ui.replaceModal(oldModal, newModal), newModal);
  assert.deepEqual(events, ["old:close", "new:open"]);
});

test("preview recipient prompt only appears when no recipient is saved", () => {
  assert.equal(ui.needsPreviewRecipientPrompt(""), true);
  assert.equal(ui.needsPreviewRecipientPrompt("   "), true);
  assert.equal(ui.needsPreviewRecipientPrompt("my-wxid"), false);
});

test("preview recipient env injects WECHAT_PREVIEW_TO only when saved", () => {
  assert.deepEqual(ui.previewRecipientEnv(""), {});
  assert.deepEqual(ui.previewRecipientEnv("  my-wxid  "), { WECHAT_PREVIEW_TO: "my-wxid" });
});

test("preview_to project-level persistence writes to .moonpub/preview_to", async () => {
  const dir = await mkdtemp(join(tmpdir(), "moonpub-preview-to-"));
  try {
    await ui.persistPreviewTo(dir, "my-wxid");
    const content = await readFile(join(dir, ".moonpub", "preview_to"), "utf8");
    assert.equal(content, "my-wxid");
  } finally {
    await rm(dir, { force: true, recursive: true });
  }
});

test("preview_to path helper joins articles root", () => {
  assert.equal(ui.previewToFilePath("/vault/articles"), "/vault/articles/.moonpub/preview_to");
});

test("preview_to persistence is best-effort when root is empty", async () => {
  await assert.doesNotReject(async () => {
    await ui.persistPreviewTo("", "my-wxid");
  });
});

test("knowledge entry specs are three read-only entry points with fixed schemas", () => {
  const specs = ui.knowledgeEntrySpecs();
  assert.deepEqual(
    specs.map((spec) => [spec.kind, spec.title, spec.args, spec.schema]),
    [
      ["archive", "归档工作台", ["archive", "plan"], "archive-plan/v1"],
      ["retention", "存档体检", ["retention", "scan"], "retention-report/v1"],
      ["loop", "闭环体检", ["loop", "status"], "loop/v1"],
    ],
  );
  assert.equal(new Set(specs.map((spec) => spec.commandId)).size, 3);
  for (const spec of specs) {
    assert.match(spec.commandId, /^moonpub-knowledge-/);
    assert.equal(spec.version, "1");
    assert.ok(!spec.args.includes("apply"), `${spec.kind} 必须是只读入口，不得调用 apply`);
    assert.ok(!spec.args.includes("--yes"), `${spec.kind} 不得自带 --yes`);
    assert.ok(!spec.args.some((arg) => arg.startsWith("--") && arg !== "--json"), `${spec.kind} 不得携带写开关`);
  }
});

test("formatBytes renders binary units for reports", () => {
  assert.equal(ui.formatBytes(0), "0 B");
  assert.equal(ui.formatBytes(512), "512 B");
  assert.equal(ui.formatBytes(2048), "2.0 KB");
  assert.equal(ui.formatBytes(5 * 1024 * 1024), "5.0 MB");
});

test("knowledge summaries validate the contract envelope before rendering", () => {
  const archive = ui.knowledgeSummary("archive", {
    schema: "archive-plan/v1",
    version: "1",
    action: "planned",
    entries: [
      { action: "archive", path: "writing/operations/a.md" },
      { action: "source_missing", path: "Inbox/bad.md" },
    ],
    broken_links: ["Inbox/bad.md -> ghost"],
    skipped_dataless: 2,
    plan_path: "/vault/.moonpub/archive-plan-1.json",
    seal: "0123456789abcdef0123456789abcdef",
    next_command: "moonpub archive apply --plan /vault/.moonpub/archive-plan-1.json --yes --json",
    requires_confirmation: true,
    redacted: true,
  });
  assert.ok(archive);
  assert.equal(archive.title, "归档工作台");
  assert.equal(archive.headline, "共 2 条（可归档 1，待人工 1）");
  assert.equal(archive.requiresConfirmation, true);
  assert.equal(
    archive.nextCommand,
    "moonpub archive apply --plan /vault/.moonpub/archive-plan-1.json --yes --json",
  );
  assert.ok(archive.lines.some((line) => line.includes("可归档条目：1 / 2")));
  assert.ok(archive.lines.some((line) => line.includes("断链：1")));
  assert.ok(archive.lines.some((line) => line.includes("跳过 dataless：2")));
  assert.ok(archive.lines.some((line) => line.includes("封签：0123456789abcdef…")));

  const retention = ui.knowledgeSummary("retention", {
    schema: "retention-report/v1",
    version: "1",
    action: "planned",
    root: "/vault",
    totals: { git: 1, obsidian: 2, discard: 1, manual: 1 },
    total_items: 5,
    reclaimable_bytes: 2048,
    skipped_dataless: 0,
    credential_hints: [".env"],
    ledger_warning: "旧格式",
    report_path: "/vault/.moonpub/retention-report-1.json",
    next_command: "moonpub retention apply --report /vault/.moonpub/retention-report-1.json --yes --json",
    requires_confirmation: true,
    redacted: true,
  });
  assert.ok(retention);
  assert.equal(retention.title, "存档体检");
  assert.equal(retention.headline, "共 5 条，丢弃 1 条（可回收 2.0 KB）");
  assert.ok(retention.lines.some((line) => line.includes("git 1 · obsidian 2 · discard 1 · manual 1")));
  assert.ok(retention.lines.some((line) => line.includes("凭据文件提示（永不自动删除）：1 个")));
  assert.ok(retention.lines.some((line) => line.includes("台账警告：旧格式")));
  assert.ok(retention.lines.some((line) => line.includes("报告：/vault/.moonpub/retention-report-1.json")));

  const loop = ui.knowledgeSummary("loop", {
    schema: "loop/v1",
    version: "1",
    action: "reported",
    stages: [
      { stage: "input", artifact: "Inbox", destination: "vault", broken: false },
      { stage: "archive", artifact: "_archive_manifest.json", destination: "vault", broken: true },
    ],
    breaks: [{ kind: "published_without_feedback", slug: "gap", platform: "wechat", observed_at: 10 }],
    total_breaks: 1,
    truncated: false,
    ledger_warning: "旧格式",
    next_command: "moonpub loop advice --json",
    requires_confirmation: false,
    redacted: true,
  });
  assert.ok(loop);
  assert.equal(loop.title, "闭环体检");
  assert.equal(loop.headline, "发现 1 个断点");
  assert.equal(loop.requiresConfirmation, false);
  assert.ok(loop.lines.some((line) => line.includes("输入：连通（Inbox → vault）")));
  assert.ok(loop.lines.some((line) => line.includes("存档：断链（_archive_manifest.json → vault）")));
  assert.ok(loop.lines.some((line) => line.includes("published_without_feedback · gap @ wechat")));
  assert.ok(loop.lines.some((line) => line.includes("台账警告：旧格式")));

  const connected = ui.knowledgeSummary("loop", {
    schema: "loop/v1",
    version: "1",
    action: "reported",
    stages: [],
    breaks: [],
    total_breaks: 0,
    truncated: false,
    next_command: "moonpub loop advice --json",
    requires_confirmation: false,
    redacted: true,
  });
  assert.ok(connected);
  assert.equal(connected.headline, "六个环节全部连通");

  // 契约不匹配 / 旧版 CLI 缺字段：拒绝渲染，而不是硬塞
  assert.equal(ui.knowledgeSummary("archive", { schema: "retention-report/v1", version: "1" }), null);
  assert.equal(ui.knowledgeSummary("loop", "not json"), null);
  assert.equal(
    ui.knowledgeSummary("loop", {
      schema: "loop/v1",
      version: "1",
      action: "reported",
      stages: [],
      breaks: [],
      total_breaks: 0,
      truncated: false,
      next_command: "moonpub loop advice --json",
    }),
    null,
    "旧版 CLI 缺 requires_confirmation/redacted 时不得渲染",
  );
  assert.equal(
    ui.knowledgeSummary("retention", {
      schema: "retention-report/v1",
      version: "1",
      action: "planned",
      redacted: true,
      next_command: "x",
      requires_confirmation: true,
    }),
    null,
    "缺 totals 的报告不得渲染",
  );
});

// The plugin persists exactly MoonPubPluginSettings via saveData(this.settings).
// Guard the two structures that define that on-disk shape rather than grepping
// the whole source (a future comment mentioning "token" must not trip this).
const SETTINGS_IFACE_MARKER = "interface MoonPubPluginSettings";
const DEFAULT_SETTINGS_MARKER = "const DEFAULT_SETTINGS";
const SAFE_SETTINGS_FIELDS = ["moonpubPath", "articlesRoot", "wechatPreviewTo"];
const SECRET_FIELD_RE =
  /(app[_-]?secret|api[_-]?key|access[_-]?token|refresh[_-]?token|secret|password|passwd|credential|bearer|private[_-]?key|token)/i;

function blockAfter(source, marker, label) {
  const at = source.indexOf(marker);
  assert.notEqual(at, -1, `找不到 ${label}（marker: ${marker}）`);
  const open = source.indexOf("{", at + marker.length);
  assert.notEqual(open, -1, `${label} 之后找不到左花括号`);
  let depth = 0;
  for (let i = open; i < source.length; i += 1) {
    if (source[i] === "{") depth += 1;
    if (source[i] === "}") {
      depth -= 1;
      if (depth === 0) return source.slice(open + 1, i);
    }
  }
  assert.fail(`${label} 的花括号未闭合`);
}

test("plugin settings never persist credential fields", async () => {
  const source = await readFile(new URL("./main.ts", import.meta.url), "utf8");
  const blocks = [
    ["MoonPubPluginSettings interface", blockAfter(source, SETTINGS_IFACE_MARKER, "settings interface")],
    ["DEFAULT_SETTINGS", blockAfter(source, DEFAULT_SETTINGS_MARKER, "default settings")],
  ];

  for (const [label, body] of blocks) {
    // Anti-hollow: the sentinel fields must stay so deleting the interface
    // (or emptying it) cannot turn this guard into a vacuous pass.
    for (const field of SAFE_SETTINGS_FIELDS) {
      assert.match(body, new RegExp(`\\b${field}\\b`), `${label} 缺少已知安全字段 ${field}`);
    }
    assert.doesNotMatch(body, SECRET_FIELD_RE, `${label} 不得包含任何凭据类字段`);
  }
});

// BRAT is the only recommended install path while the community marketplace
// is paused. The README hardcodes four anchors that must agree with manifest.json:
// repo slug, extracted plugin dir, enabled display name, and the zip prefix.
// If manifest.id/name drift, users following the docs install nothing.
function bratAnchor(readme, re, label) {
  const found = readme.match(re);
  assert.ok(found, `README 的 BRAT 段缺少${label}锚点（删段不能让守卫恒真）`);
  return found[1];
}

test("BRAT install docs stay consistent with plugin manifest", async () => {
  const readme = await readFile(new URL("./README.md", import.meta.url), "utf8");
  const manifest = JSON.parse(await readFile(new URL("./manifest.json", import.meta.url), "utf8"));

  const repoSlug = bratAnchor(readme, /github\.com\/[\w-]+\/([\w-]+)/, "仓库地址");
  const extractDir = bratAnchor(readme, /\.obsidian\/plugins\/([\w-]+)\//, "解压目录");
  const enableName = bratAnchor(readme, /启用\s+`([^`]+)`/, "启用名");
  const zipPrefix = bratAnchor(readme, /`([\w-]+)-obsidian-plugin-vX\.Y\.Z\.zip`/, "安装包前缀");

  // The extracted directory is the actual plugin id Obsidian looks for.
  assert.equal(extractDir, manifest.id, "README 解压目录必须与 manifest.id 一致");
  assert.equal(repoSlug, manifest.id, "README 仓库 slug 必须与 manifest.id 一致");
  assert.equal(zipPrefix, manifest.id, "README 安装包前缀必须与 manifest.id 一致");
  assert.equal(enableName, manifest.name, "README 启用名必须与 manifest.name 一致");
  assert.match(manifest.version, /^\d+\.\d+\.\d+$/, "manifest.version 必须是三段语义化版本");
});

// The plugin hardcodes CLI subcommand names at its dispatch sites and in
// response-shape checks. If the CLI renames/removes a command, those buttons
// silently stop working. Mirror the discipline of tests/readme_commands.rs
// for the plugin: truth comes from src/help.rs::COMMANDS (read-only), and
// used commands are extracted by call-site shape from both plugin .ts files
// — NOT from a hardcoded list, which would go stale on a legitimate refactor.
const PLUGIN_TS_SOURCES = ["./main.ts", "./workflow-ui.ts"];
const COMMAND_SITE_RES = [
  /buildJsonArgs\(\[["']([a-z][\w-]*)/g,
  /runStructuredIntakeCommand\(\[["']([a-z][\w-]*)/g,
  /(?:parsed|payload)\.command\s*(?:===|!==)\s*["']([a-z][\w-]*)/g,
  /runCmdForPath\(\s*\w+\s*,\s*["']([a-z][\w-]*)/g,
  /\.runCmd\(\s*["']([a-z][\w-]*)/g,
  /const subcmd = [\s\S]*?:\s*["']([\w-]+)/g,
  /--json",\s*["']([a-z][\w-]*)/g,
  /\bcommand:\s*["']([a-z][\w-]*)/g,
  // Only command returns carrying a flag; bare `return "dark"` is a theme.
  /return\s+["']([a-z][\w-]*)\s+--[\w-]+/g,
];
const MIN_EXTRACTED_COMMANDS = 12;
const MIN_REGISTERED_COMMANDS = 40;

test("plugin-dispatched CLI commands all exist in the registry", async () => {
  const help = await readFile(new URL("../src/help.rs", import.meta.url), "utf8");
  const registered = new Set(
    [...help.matchAll(/\bname:\s*"([a-z][a-z0-9-]*)"/g)].map((m) => m[1]),
  );
  assert.ok(
    registered.size >= MIN_REGISTERED_COMMANDS,
    `没能从 src/help.rs 解析出命令注册表（只解析到 ${registered.size} 个，解析漂移会让守卫恒真）`,
  );

  const used = new Set();
  for (const rel of PLUGIN_TS_SOURCES) {
    const src = await readFile(new URL(rel, import.meta.url), "utf8");
    for (const re of COMMAND_SITE_RES) {
      for (const m of src.matchAll(re)) used.add(m[1]);
    }
  }
  assert.ok(
    used.size >= MIN_EXTRACTED_COMMANDS,
    `只从插件提取到 ${used.size} 个命令（期望 >=${MIN_EXTRACTED_COMMANDS}；提取正则漂移会让守卫恒真）`,
  );

  for (const cmd of used) {
    assert.ok(registered.has(cmd), `插件调用的 moonpub ${cmd} 不在 CLI 注册表里`);
  }
});

// T081 safety boundary: the plugin reaches WeChat API / Chrome only through
// push/ship. runCmdForPath shows the capability notice ONLY when a capabilityId
// is passed, and showCapabilityNotice derives warnings from requires_network /
// requires_browser. If any link breaks, the user hits "publish" with no warning.
// Guard the whole chain: mutating dispatch -> capabilityId -> warning fields
// -> notice before execFile. Parse call arguments with bracket balance (not
// fragile whole-line regex), and resolve a variable subcmd from its nearest
// `const <name> = ...` assignment.
function topLevelArgs(body) {
  const args = [];
  let depth = 0;
  let quote = null;
  let start = 0;
  for (let i = 0; i < body.length; i += 1) {
    const ch = body[i];
    if (quote) {
      if (ch === "\\") { i += 1; continue; }
      if (ch === quote) quote = null;
      continue;
    }
    if (ch === '"' || ch === "'" || ch === "`") { quote = ch; continue; }
    if (ch === "(" || ch === "[" || ch === "{") depth += 1;
    else if (ch === ")" || ch === "]" || ch === "}") depth -= 1;
    else if (ch === "," && depth === 0) {
      args.push(body.slice(start, i).trim());
      start = i + 1;
    }
  }
  args.push(body.slice(start).trim());
  return args;
}

function methodCalls(src, name) {
  const calls = [];
  const openToken = `this.${name}(`;
  let at = src.indexOf(openToken);
  while (at !== -1) {
    const open = at + openToken.length - 1;
    let depth = 0;
    let quote = null;
    let i = open;
    for (; i < src.length; i += 1) {
      const ch = src[i];
      if (quote) {
        if (ch === "\\") { i += 1; continue; }
        if (ch === quote) quote = null;
        continue;
      }
      if (ch === '"' || ch === "'" || ch === "`") { quote = ch; continue; }
      if (ch === "(") depth += 1;
      else if (ch === ")") {
        depth -= 1;
        if (depth === 0) { i += 1; break; }
      }
    }
    calls.push({ at, args: topLevelArgs(src.slice(open + 1, i - 1)) });
    at = src.indexOf(openToken, i);
  }
  return calls;
}

const MUTATING_CMD_RE = /\b(push|ship)\b/;

function subcmdIsMutating(src, arg, callAt) {
  const t = arg.trim();
  const literal = t.match(/^["'](.+?)["']$/);
  if (literal) return MUTATING_CMD_RE.test(literal[1]);
  // A bare identifier: resolve from the nearest prior `const <name> = ...;`.
  if (/^[A-Za-z_$][\w$]*$/.test(t)) {
    const declRe = new RegExp(`const\\s+${t}\\s*=\\s*([^;]+);`, "g");
    const before = src.slice(0, callAt);
    const found = [...before.matchAll(declRe)];
    if (found.length) return MUTATING_CMD_RE.test(found[found.length - 1][1]);
  }
  return false;
}

test("mutating commands show the WeChat/Chrome risk notice before dispatch", async () => {
  const src = await readFile(new URL("./main.ts", import.meta.url), "utf8");

  const noticeBody = blockAfter(src, "private async showCapabilityNotice", "showCapabilityNotice");
  assert.match(noticeBody, /if\s*\(\s*target\.requires_network\s*\)/, "必须按 requires_network 提示触达外部服务");
  assert.match(noticeBody, /if\s*\(\s*target\.requires_browser\s*\)/, "必须按 requires_browser 提示打开 Chrome");

  const dispatchBody = blockAfter(src, "private async runCmdForPath", "runCmdForPath");
  const noticeAt = dispatchBody.indexOf("showCapabilityNotice");
  const execAt = dispatchBody.indexOf("execFile");
  assert.ok(noticeAt >= 0, "runCmdForPath 必须先调用 showCapabilityNotice");
  assert.ok(execAt >= 0 && noticeAt < execAt, "风险提示必须在 execFile 之前");

  const capId = '"wechat-draft"';
  let mutating = 0;
  for (const name of ["runCmdForPath", "runCmd"]) {
    const capIdx = name === "runCmdForPath" ? 3 : 2;
    for (const call of methodCalls(src, name)) {
      const subcmd = call.args[1];
      if (!subcmdIsMutating(src, subcmd, call.at)) continue;
      mutating += 1;
      assert.equal(
        call.args[capIdx],
        capId,
        `mutating 命令 ${subcmd} 必须传 ${capId}，否则风险提示被静默跳过`,
      );
    }
  }
  assert.ok(mutating >= 3, `只识别到 ${mutating} 个 mutating 调用（期望 >=3；解析漂移会让守卫恒真）`);
});

test("knowledge entry commands stay read-only inside the plugin", async () => {
  const src = await readFile(new URL("./main.ts", import.meta.url), "utf8");
  for (const kind of ["archive", "retention", "loop"]) {
    assert.ok(
      src.includes(`this.runKnowledgeEntry("${kind}")`),
      `命令面板缺少 ${kind} 只读入口`,
    );
  }
  const runner = blockAfter(src, "private async runKnowledgeEntry", "runKnowledgeEntry");
  assert.match(runner, /knowledgeEntrySpec\(kind\)/, "runner 必须从只读 spec 取参数");
  assert.match(runner, /knowledgeSummary\(kind, payload\)/, "runner 必须先校验契约外信封");
  assert.match(runner, /new MoonPubKnowledgeModal/, "runner 必须用模态展示摘要");
  assert.doesNotMatch(runner, /--yes/, "只读入口不得传 --yes");
  assert.doesNotMatch(runner, /\bapply\b/, "只读入口不得调用 apply");
  assert.doesNotMatch(runner, /runCmd|runShip|runPushForPath/, "只读入口不得走写/发布函数");
});
