export type ActiveContextKind = "markdown" | "photo" | "other" | "none";

export interface ModalLifecycle {
  close(): void;
  open(): void;
}

export interface LayoutThemeGroup {
  id: string;
  title: string;
  themes: string[];
}

export interface LayoutThemeSpotlight {
  id: string;
  title: string;
  best_for: string;
  cover_style: string;
  recipe_ids: string[];
}

export function contextKindLabel(kind: ActiveContextKind): string {
  switch (kind) {
    case "markdown":
      return "当前打开的是 Markdown 文章";
    case "photo":
      return "当前打开的是图片";
    case "other":
      return "当前打开的是其他文件";
    case "none":
      return "当前没有打开文件";
  }
}

export function firstRunSteps(kind: ActiveContextKind): string[] {
  switch (kind) {
    case "markdown":
      return [
        "先检查当前文章，确认 HTML、draft.json 和 media_id 缺什么",
        "再预览当前文章，先把本地排版看顺",
        "确认看懂当前文章工作台后，再决定是否推进到微信草稿",
      ];
    case "photo":
      return [
        "先导入当前图片目录，生成照片草稿和本地预览",
        "回到生成的草稿，确认这组照片被整理得是否符合预期",
        "看懂结果工作台后，再决定是否继续推进到微信草稿",
      ];
    case "other":
      return [
        "当前文件不是最适合的入口，先打开一篇 Markdown 或一张图片",
        "如果你现在没有现成文章，也可以直接走飞书素材入口",
        "先停在草稿和本地预览，不要一上来就直接发文",
      ];
    case "none":
      return [
        "先从飞书素材入口开始，或先打开一篇 Markdown / 一张图片",
        "优先把第一次体验目标定在草稿和本地预览，而不是立即推微信",
        "看懂首页、结果页和下一步动作后，再进入真实发布链路",
      ];
  }
}

export function workspacePathLabel(path: string): string {
  const markers = ["/Inbox/", "/Articles/"];
  for (const marker of markers) {
    const index = path.indexOf(marker);
    if (index >= 0) return path.slice(index + 1);
  }
  return path;
}

export function layoutThemeGroupLine(group: LayoutThemeGroup): string {
  return `${group.title}：${group.themes.join(" / ")}`;
}

export function layoutThemeSpotlightLine(theme: LayoutThemeSpotlight): string {
  return `${theme.title}（${theme.id}）：${theme.best_for}｜封面 ${theme.cover_style}｜配方 ${theme.recipe_ids.join(" / ")}`;
}

export function layoutThemeFrontmatterSnippet(theme: LayoutThemeSpotlight): string {
  return `theme: ${theme.id}`;
}

export function layoutThemeCoverCommand(theme: LayoutThemeSpotlight, articlePath?: string): string {
  const target = articlePath?.trim() ? shellQuotePath(articlePath.trim()) : "article.md";
  return `moonpub cover ${target} --style ${theme.cover_style} --screenshot`;
}

export function findThemeSpotlight(
  themes: LayoutThemeSpotlight[] | undefined | null,
  themeId?: string | null,
): LayoutThemeSpotlight | null {
  const normalized = themeId?.trim();
  if (!normalized) return null;
  return themes?.find((theme) => theme.id === normalized) ?? null;
}

export function articleThemeFrontmatterSnippet(effectiveTheme?: string | null): string {
  const theme = effectiveTheme?.trim() || "default";
  return `theme: ${theme}`;
}

export function articleThemeCoverCommand(
  effectiveTheme?: string | null,
  articlePath?: string,
  spotlight?: LayoutThemeSpotlight | null,
): string {
  const theme = effectiveTheme?.trim() || "default";
  const coverStyle = spotlight?.cover_style.trim() || coverStyleForArticleTheme(theme);
  const target = articlePath?.trim() ? shellQuotePath(articlePath.trim()) : "article.md";
  return `moonpub cover ${target} --style ${coverStyle} --screenshot`;
}

export function articleThemeRecipeHint(spotlight?: LayoutThemeSpotlight | null): string {
  if (!spotlight) {
    return "没有命中重点主题配方；可以先从首页的排版主题卡片挑选更明确的视觉气质。";
  }
  return `命中重点主题：${spotlight.title}，适合${spotlight.best_for}；推荐配方 ${spotlight.recipe_ids.join(" / ")}。`;
}

export function articleThemeStatusLine(
  theme?: string | null,
  themeSource?: string,
  effectiveTheme?: string,
): string {
  if (themeSource === "article_frontmatter" && theme) {
    return `当前文章已显式配置：theme: ${theme}`;
  }
  if (themeSource === "wechat_config" && effectiveTheme) {
    return `当前文章没有显式 theme，实际继承 moonpub.toml：theme: ${effectiveTheme}`;
  }
  if (themeSource === "default" && effectiveTheme) {
    return `当前文章没有显式 theme，也没有配置默认主题，实际使用：theme: ${effectiveTheme}`;
  }
  return "当前 CLI 未返回主题字段；建议升级 MoonPub 后再从工作台查看主题状态。";
}

function coverStyleForArticleTheme(theme: string): string {
  switch (theme) {
    case "dark":
    case "mono":
      return "dark";
    case "geek":
    case "geek-black":
    case "cyber":
    case "monokai":
    case "dracula":
    case "nord":
    case "one-dark":
    case "gruvbox":
      return "geek-black";
    case "blueprint":
      return "blueprint";
    case "ai-lab":
      return "ai-lab";
    case "warm":
    case "mist":
    case "fieldnote":
      return "warm";
    case "classic":
    case "academic":
      return "serif";
    case "forest":
    case "moonlit":
      return "forest";
    case "sunset":
      return "sunset";
    case "paper":
    case "notebook":
    case "zen":
    case "porcelain":
      return "minimal";
    case "magazine":
    case "ocean":
      return "gradient";
    case "editorial":
    case "newsletter":
    case "gallery":
      return "clean";
    case "letter":
      return "literary";
    default:
      return "literary";
  }
}

/**
 * 封面风格的黄名单（与 `src/cover/mod.rs::YELLOWISH_STYLES` 对齐）。
 * 用户已明确要求排版禁用黄色；这些封面是暖米褐/金线底，命令面板入口不能默认选它们。
 * `literary` 是近黑底+金色细线，不算黄名单，"不算"这一条与 Rust 侧保持一致。
 */
export const YELLOWISH_COVER_STYLES: readonly string[] = ["warm", "serif", "editorial"];

/**
 * 命令面板「生成封面」用的 subcmd（不含文章路径，路径由 buildArgs 追加）。
 *
 * 这里写死 `--style geek-black` 而不是走 `coverStyleForArticleTheme`：那个映射面向
 * 「复制命令给用户自己改」的场景，会把 warm/fieldnote 之类映到 warm/serif（黄名单）。
 * 一键命令必须默认安全，否则不指定风格时 CLI 会回退到 editorial（也是黄名单）。
 */
export function coverCommandForActiveFile(): string {
  return "cover --style geek-black --screenshot";
}

/** `package-all --json` 输出的 `package-all/v1` 清单（只取插件展示与复制用到的字段）。 */
export interface PackageAllPlatformOutcome {
  status: string;
  out: string;
  overall_passed: boolean | null;
  failure_hint: string | null;
  error: string | null;
}

export interface PackageAllPayload {
  command: string;
  schema_version: string;
  overall_passed: boolean;
  inputs: {
    article: string;
    slug: string;
    cards: string;
    publish_copy: string | null;
    platforms: string[];
  };
  platforms: Record<string, PackageAllPlatformOutcome>;
  failed_platforms: string[];
  not_passed_platforms: string[];
  next_step: string | null;
}

const PACKAGE_ALL_PLATFORM_ORDER: readonly string[] = ["xhs", "douyin", "kuaishou", "channels", "bili"];

const PACKAGE_ALL_PLATFORM_LABELS: Record<string, string> = {
  xhs: "小红书",
  douyin: "抖音",
  kuaishou: "快手",
  channels: "视频号",
  bili: "B 站",
};

/**
 * `package-all` 的默认输出目录：与文章同级的 `<stem>.packages/`。
 * 用文章文件名去扩展名，而不是调用 CLI 的 slug 规则——路径可预期、可复跑覆盖。
 * 返回统一正斜杠路径（CLI 在 Windows 上同样接受）。
 */
export function packageAllOutDir(articlePath: string): string {
  const normalized = articlePath.trim().replace(/\\/g, "/").replace(/\/+$/, "");
  const sep = normalized.lastIndexOf("/");
  const dir = sep >= 0 ? normalized.slice(0, sep) : ".";
  const file = sep >= 0 ? normalized.slice(sep + 1) : normalized;
  const stem = file.replace(/\.md$/i, "") || "article";
  return `${dir}/${stem}.packages`;
}

/**
 * 命令面板「生成五平台离线包」的参数片段（不含开头的 root args 与 `--json`，
 * 由 `buildJsonArgs` 补齐）。路径经 execFile 数组传参、不经 shell，无需引号。
 */
export function packageAllArgs(articlePath: string, outDir: string): string[] {
  return ["package-all", articlePath, "--out", outDir];
}

/** 单个平台结果行：状态 + 输出目录 + 失败/未通过原因。 */
export function packageAllPlatformLine(id: string, outcome: PackageAllPlatformOutcome): string {
  const label = PACKAGE_ALL_PLATFORM_LABELS[id] ?? id;
  let verdict: string;
  if (outcome.status === "built" && outcome.overall_passed === true) {
    verdict = "通过";
  } else if (outcome.status === "built") {
    verdict = "未通过";
  } else if (outcome.status === "skipped") {
    verdict = "跳过";
  } else {
    verdict = "失败";
  }
  const reason = outcome.error?.trim() || outcome.failure_hint?.trim() || "";
  const suffix = reason ? `（${reason}）` : "";
  return `${label}：${verdict} → ${outcome.out}${suffix}`;
}

/** 按固定平台顺序汇总（忽略清单对象键顺序），未知平台追加在末尾。 */
export function packageAllPlatformLines(
  platforms: Record<string, PackageAllPlatformOutcome> | undefined | null,
): string[] {
  const entries = platforms ?? {};
  const known = PACKAGE_ALL_PLATFORM_ORDER.filter((id) => id in entries);
  const extra = Object.keys(entries).filter((id) => !PACKAGE_ALL_PLATFORM_ORDER.includes(id));
  return [...known, ...extra].map((id) => packageAllPlatformLine(id, entries[id]));
}

/** 清单里的 `next_step`；没有通过包时给出可读提示，而不是复制一条空命令。 */
export function packageAllNextStepLine(nextStep: string | null | undefined): string {
  const trimmed = nextStep?.trim();
  return trimmed
    ? trimmed
    : "没有可直接交给 publish-all 的通过包；按上述原因补齐素材后重跑 package-all。";
}

/**
 * `--json package-all` 部分平台打包失败时 exit 非零，但 stdout 会写出错误信封
 * `{ schema_version: "package-all error/v1", command: "package-all", error }`（manifest 已落盘，
 * 错误文本里带 manifest 路径）。优先取信封里的 error，解析不出再回落 stderr。
 */
export function packageAllFailureMessage(stdout: string, stderr: string): string {
  const fallback = stderr.trim() || "未知错误";
  try {
    const parsed = JSON.parse(stdout) as { command?: unknown; error?: unknown };
    if (parsed.command === "package-all" && typeof parsed.error === "string" && parsed.error.trim()) {
      return parsed.error.trim();
    }
  } catch {
    // stdout 不是 JSON 错误信封：用 stderr。
  }
  return fallback;
}

export function shellQuotePath(path: string): string {
  if (/^[A-Za-z0-9_./:=@+-]+$/.test(path)) return path;
  return `'${path.replace(/'/g, "'\\''")}'`;
}

export function replaceModal<T extends ModalLifecycle>(current: T | null, next: T): T {
  current?.close();
  next.open();
  return next;
}

export function needsPreviewRecipientPrompt(savedRecipient: string): boolean {
  return savedRecipient.trim().length === 0;
}

export function previewRecipientEnv(savedRecipient: string): Record<string, string> {
  const trimmed = savedRecipient.trim();
  return trimmed ? { WECHAT_PREVIEW_TO: trimmed } : {};
}

export function previewToFilePath(articlesRoot: string): string {
  return `${articlesRoot}/.moonpub/preview_to`;
}

export async function persistPreviewTo(articlesRoot: string, wxid: string): Promise<void> {
  const root = articlesRoot.trim();
  const id = wxid.trim();
  if (!root || !id) return;

  try {
    const fs = await import("node:fs/promises");
    const path = await import("node:path");
    const dir = path.join(root, ".moonpub");
    await fs.mkdir(dir, { recursive: true });
    await fs.writeFile(path.join(dir, "preview_to"), id, "utf8");
  } catch {
    // Project-level persistence is best-effort; plugin settings remain the source of truth.
  }
}
