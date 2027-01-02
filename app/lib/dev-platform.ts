/**
 * 开发维护里清单以外的几样：目标、体检、发版、增长、用量、什么时候开工。
 * 数据的样子照运行时（unterm-settings 的 dev_work/），这里只有纯函数。
 */

import { t } from "../i18n";
import type { DevNote } from "./dev-work";

export type DevGoal = {
  state: "planning" | "proposed" | "going" | "done";
  steps: { title: string; what: string; proof: string; check: string; done: boolean }[];
  at: number;
  most_rounds: number;
  rounds: number;
  summary: string;
  /** 从零开始做的。 */
  fresh?: boolean;
  /** 从零开始的才有：怎么打开看，一个网页或者一条命令。 */
  open?: string;
  /** 从零开始的才有：计划里说的测试命令。 */
  test?: string;
  /** 先放过、留到最后一步改的；做完还有的，就是没改好的。 */
  left?: DevProblem[];
  /** 正在做的是最后补的那一步：改前面留下的。 */
  sweeping?: boolean;
  /** 来自产品规划的哪一条。 */
  planned?: string;
  look?: DevLook;
};

/** 先画给人看再做：making 在画，choose 等人挑，chosen 选好了。kind 是主动要求重做的：ui 或 logo。 */
export type DevLook = { state: "" | "making" | "choose" | "chosen"; kind: "" | "ui" | "logo"; shown: { title: string; why: string }[]; chosen: number; tries: number };

export type DevIdea = {
  id: string;
  title: string;
  what: string;
  why: string;
  from: string[];
  expect: string;
  size: string;
  state: "" | "ask" | "going" | "no";
  item: string;
  status: string;
};

/** 产品规划：方向由人定，其余是智能体每周想的。 */
export type DevProduct = {
  direction: string;
  agreed: boolean;
  plan: { at: string; summary: string; next: DevIdea[]; not: { title: string; why: string }[] } | null;
  bets: { title: string; item: string; result: string; why: string; status: string }[];
  words: { at: string; text: string }[];
  style: string;
  error: string;
  begins: boolean;
  weekly: boolean;
  weighing: boolean;
};

export function ideaSize(size: string): string {
  if (size === "small") return t("小改进");
  if (size === "feature") return t("新功能");
  return t("方向上的事");
}

export function resultText(result: string): string {
  if (result === "better") return t("有用");
  if (result === "same") return t("没变化");
  if (result === "worse") return t("变差了");
  return t("看不出来");
}

/** 一条建议凭什么来的，说给人听。 */
export function bornFrom(keys: string[]): string {
  const issues = keys.filter((k) => /^issue-\d+$/.test(k)).map((k) => `#${k.slice(6)}`);
  const has = (one: (k: string) => boolean) => keys.some(one);
  const pasted = keys.filter((k) => k.startsWith("paste")).length;
  const listed = keys.filter((k) => !/^(issue-|paste|owner-)/.test(k) && k !== "others" && k !== "code").length;
  const said = [
    has((k) => k.startsWith("owner-")) ? t("你说过的话") : "",
    issues.length > 0 ? `Issue ${issues.slice(0, 6).join(" ")}${issues.length > 6 ? " …" : ""}` : "",
    pasted > 0 ? t("{count} 条反馈", { count: pasted }) : "",
    listed > 0 ? t("清单里的 {count} 项", { count: listed }) : "",
    keys.includes("others") ? t("同类产品用户的话") : "",
    keys.includes("code") ? t("现在的代码和说明") : "",
  ].filter(Boolean);
  return said.join(t("、")) || t("没有找到依据");
}

/** plain：给没写过程序的人看的一句话，以前的审查没有。 */
export type DevProblem = { level: string; where: string; what: string; plain?: string };

export type DevReview = { fine: boolean; summary: string; problems: DevProblem[]; by: string };

export type DevCheck = {
  id: string;
  level: "must" | "warn";
  state: "ok" | "failed" | "unknown" | "exempt";
  detail: string;
  fix: "" | "export" | "settings" | "open";
  why: string;
};

export type DevHealth = { at: string; checks: DevCheck[]; error?: string } | null;

export type DevPart = { id: string; kind: "package" | "sums" | "publish" | "after" | "verify"; state: "waiting" | "running" | "ok" | "failed" | "skipped"; detail: string; tries: number };

export type DevRelease = {
  version: string;
  state: "raising" | "gate" | "blocked" | "ready" | "making" | "draft" | "public" | "done";
  item: string;
  checks: DevCheck[];
  parts: DevPart[];
  notes: string;
  url: string;
  answers: { issue: number; text: string; sent: boolean }[];
  error: DevNote | null;
  /** 智能体准备的：停在草稿等你公开，公开后剩下的自动做完。 */
  prepared?: boolean;
} | null;

/** 让别人也能用：公开成网页，或者做成安装包。null：还没开始。 */
export type DevOnline = {
  state: "" | "building" | "work" | "putting" | "removing";
  kind: "" | "site" | "package" | "server";
  why: string;
  /** 正在把它改成能给别人用的那一项。 */
  item: string;
  error: DevNote | null;
  /** 准备好了，还没公开的。 */
  next: { commit: string; at: string } | null;
  live: { commit: string; at: string } | null;
  before: { commit: string; at: string } | null;
  name: string;
  account: string;
  url: string;
  auto: boolean;
  passed_over: string;
  newest: string;
  /** 能不能打开；null：还不确定。 */
  up: boolean | null;
  folder: string;
} | null;

/** 给别人用走到哪了。 */
export type OnlineStage = "start" | "building" | "work" | "show" | "putting" | "removing" | "live" | "package" | "server";

export function onlineStage(online: DevOnline | undefined): OnlineStage {
  if (!online) return "start";
  if (online.state) return online.state;
  if (online.live) return "live";
  if (online.kind === "server") return "server";
  if (online.next) return online.kind === "package" ? "package" : "show";
  return "start";
}

/** 文件夹里的比别人看到的新，而且不是刚退回来的那一版。 */
export function hasNewer(online: NonNullable<DevOnline>): boolean {
  const out = online.live ?? (online.kind === "package" ? online.next : null);
  return Boolean(out && online.newest && online.newest !== out.commit && online.newest !== online.passed_over);
}

export type DevPullReview = { state: "running" | "done" | "failed"; at: string; error?: string; holds?: DevNote[]; verdict?: DevReview; files?: number; all_files?: number };

export type DevAgent = { id: string; usable: boolean; resting: boolean; allowed: boolean };

export type DevWorker = {
  power_only: boolean;
  idle_minutes: number;
  paused_until: string | null;
  digest_at: string;
  disk_gb: number;
  from?: string;
  until?: string;
  daily_round_enabled?: boolean;
  daily_round_at?: string;
  daily_round_last?: string;
  daily_round_batch?: number;
  daily_exclude?: string[];
  last_round_at?: string;
};

export type DevPlatform = { id: string; enabled: boolean; paused: boolean; build: string; workflow: string; files: string[]; secrets: string[]; publish: string; checksum: boolean; queue_check: string };

export type DevReleasePolicy = {
  tag: string;
  tag_first: boolean;
  most_mb: number;
  /** 新版本由谁准备：空的跟着权限。 */
  prepare?: "" | "agent" | "me";
  bump_type?: "" | "patch" | "minor" | "manual";
  require_new_commits?: boolean;
  min_hour?: number | null;
  release_paths?: string[];
  include_app_store?: boolean;
  include_china_mirrors?: boolean;
  include_website?: boolean;
  after: { name: string; command: string }[];
};

/** 页面只改认得的几样，其余原样交回去。 */
export type DevProfile = Record<string, unknown> & {
  kinds: string[];
  components: { name: string; path: string; kind: string }[];
  versions: { file: string }[];
  platforms: DevPlatform[];
  release?: DevReleasePolicy;
  i18n: { source: string; targets: string[]; missing: string };
  /** 除了界面还要给出的接口：mcp / cli / api。默认都不要。 */
  ways_in: string[];
  gates: { name: string; command: string; stage: string; required: boolean }[];
  expiries: { name: string; on: string }[];
  growth: { links: string[]; watch: string[]; about: string; store: string };
  not_used: string[];
};

export type DevGrowth = {
  found: { kind: "link" | "store"; ok: boolean; what: string; detail: string }[];
  looked_at: string;
  drafts: { id: string; kind: string; at: string; text: string }[];
  error: string;
};

/** 检查网页链接时，一条结果哪里不对；分享图的问题单独占一行：share_image|原因|地址。 */
export function linkText(detail: string): string {
  if (detail === "not_a_download") return t("应该是安装包或压缩包，打开却是一个网页");
  return detail
    .split("\n")
    .map((line) => {
      const [, why, address] = /^share_image\|([^|]*)\|(.*)$/.exec(line) ?? [];
      switch (why) {
        case undefined:
          return line.startsWith("HTTP") ? line : t("缺：{what}", { what: line });
        case "not_an_image":
          return t("分享图打开了，但不是图片：{address}", { address });
        case "not_outside":
          return t("分享图的地址不是外网地址，没有去打开：{address}", { address });
        case "bad_address":
          return t("分享图的地址写错了，没法打开：{address}", { address });
        case "no_answer":
          return t("分享图打不开，连不上或者没有回应：{address}", { address });
        default:
          return t("分享图打不开，服务器没有给出图片，返回的是 {why}：{address}", { why, address });
      }
    })
    .join(" · ");
}

const AGENT_NAMES: Record<string, string> = {
  "claude-code": "Claude Code",
  "codex-cli": "Codex",
  opencode: "OpenCode",
  agy: "Google Antigravity",
  api: "API Model (BYOK)",
};

export function agentName(id: string): string {
  return AGENT_NAMES[id] ?? id;
}

/** 下拉里的一个智能体：名字，和它现在为什么用不了。 */
export function agentText(agent: DevAgent): string {
  const name = agentName(agent.id);
  if (!agent.usable) return t("{name}（没装或没登录）", { name });
  if (!agent.allowed) return t("{name}（要先看过说明）", { name });
  if (agent.resting) return t("{name}（额度用完，稍后再用）", { name });
  return name;
}

export function waitsText(why: string | null | undefined): string {
  switch (why) {
    case "paused":
      return t("你让它歇一会儿，到点自己接着做");
    case "disk":
      return t("磁盘快满了，先不自动开工");
    case "memory":
      return t("可用内存不到 2 GB，先不自动开工");
    case "battery":
      return t("在用电池，插上电再自动开工");
    case "in_use":
      return t("你正在用电脑，闲下来再自动开工");
    case "hours":
      return t("还没到你定的时段，先不开新的；做到一半的接着做完");
    default:
      return "";
  }
}

export function checkName(id: string, fix = ""): string {
  const [kind, ...rest] = id.split(":");
  const name = rest.join(":");
  switch (kind) {
    case "secret_files":
      return t("没有提交密钥文件");
    case "tests":
      return fix === "settings" ? t("有测试命令") : t("测试通过");
    case "words":
      return t("各种语言的文字齐全");
    case "instructions":
      return t("有给智能体看的说明（AGENTS.md）");
    case "ci":
      return t("有自动构建");
    case "gate":
      return name ? t("检查：{name}", { name }) : t("有发版前的检查");
    case "gitignore":
      return t("有 .gitignore");
    case "key_store":
      return t("签名密钥有备份");
    case "expiry":
      return t("没有快到期：{name}", { name });
    case "draft_releases":
      return t("没有忘了发布的草稿版本");
    case "old_pulls":
      return t("没有搁置很久的 PR");
    case "platforms":
    case "platform":
      return name ? t("平台 {name} 准备好了", { name }) : t("每个平台都知道怎么打包");
    case "versions":
      return t("各处的版本号一致");
    case "version_is":
      return t("版本号已经改成要发的");
    case "open_urgent":
      return t("没有没解决的紧急问题");
    case "host":
      return t("在 {name} 上验证通过", { name });
    case "any_platform":
      return t("至少有一个平台要发");
    case "on_github":
      return t("项目在 GitHub 上");
    default:
      return id;
  }
}

/** 没过的在前，必须的在前。 */
export function sortChecks(checks: DevCheck[]): DevCheck[] {
  const rank = (c: DevCheck) => (c.state === "failed" ? 0 : c.state === "unknown" ? 1 : c.state === "ok" ? 2 : 3) + (c.level === "must" ? 0 : 0.5);
  return [...checks].sort((a, b) => rank(a) - rank(b));
}

export function releaseText(state: NonNullable<DevRelease>["state"]): string {
  switch (state) {
    case "raising":
      return t("正在改版本号。改好会开一个草稿 PR，你合并之后接着检查");
    case "gate":
      return t("正在做发版前的检查");
    case "blocked":
      return t("新版本卡住了，看看哪里没过");
    case "ready":
      return t("检查都过了，等你开始");
    case "making":
      return t("正在做安装包，放进 GitHub 的草稿版本里");
    case "draft":
      return t("都齐了，等你公开");
    case "public":
      return t("已公开，还有后面的几步");
    default:
      return t("发完了");
  }
}

/** “待确认的操作”里开发维护的一条，说它在等什么。 */
export function devNeedText(what: string | undefined, count?: number | null): string {
  switch (what) {
    case "plan":
      return t("步骤列好了，看看要不要这样做");
    case "look":
      return t("设计稿画好了，挑一张");
    case "direction":
      return t("产品方向要你定");
    case "ideas":
      return t("接下来做什么，有 {count} 件要你点头", { count: count ?? 1 });
    case "release_ready":
      return t("检查都过了，等你开始");
    case "release_blocked":
      return t("新版本卡住了，看看哪里没过");
    case "release_draft":
      return t("都齐了，等你公开");
    case "health":
      return t("体检有 {count} 项必过的没过", { count: count ?? 1 });
    case "expiry":
      return t("快到期了");
    default:
      return t("改动要你看一眼");
  }
}

export function partName(part: Pick<DevPart, "id" | "kind">): string {
  if (part.kind === "sums") return t("校验和");
  if (part.kind === "verify") return t("线上链接与校验和验收：{name}", { name: part.id });
  if (part.kind === "publish") return t("送到商店或仓库：{name}", { name: part.id });
  if (part.kind === "after") return part.id;
  return t("安装包：{name}", { name: part.id });
}

export function partState(state: DevPart["state"]): string {
  switch (state) {
    case "running":
      return t("正在做");
    case "ok":
      return t("好了");
    case "failed":
      return t("没有做成");
    case "skipped":
      return t("这次不做");
    default:
      return t("还没做");
  }
}

export function eventText(event: string, ok: boolean | undefined): string {
  switch (event) {
    case "asked":
      return t("交给智能体");
    case "answered":
      return ok === false ? t("智能体没做完") : t("智能体说完了");
    case "test":
      return ok ? t("测试通过了") : t("测试没通过");
    case "gate":
      return ok ? t("检查通过") : t("检查没通过");
    case "review":
      return ok ? t("另一个智能体看过，没有大问题") : t("另一个智能体看出了问题");
    case "verify":
      return ok ? t("在别的电脑上验证通过") : t("在别的电脑上没通过");
    case "held":
      return t("停下来了");
    case "pushed":
      return t("已推送");
    default:
      return t("出错了");
  }
}

export function sizeText(bytes: number): string {
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(1)} GB`;
  return `${Math.round(bytes / 1024 ** 2)} MB`;
}

/** 一行一个。 */
export function linesOf(text: string): string[] {
  return text
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);
}

/** “名字 = 内容”，一行一个；没写名字的拿内容当名字。 */
export function pairsOf(text: string): [string, string][] {
  return linesOf(text).map((line) => {
    const at = line.indexOf(" = ");
    return at < 0 ? [line, line] : [line.slice(0, at).trim(), line.slice(at + 3).trim()];
  });
}
