/**
 * 开发维护：运行时（unterm-settings 的 dev_work）给的数据，和页面要的几个判断。
 * 全是纯函数，页面和测试共用。
 */

import { t } from "../i18n";
import { agentName } from "./dev-platform";
import type { DevAgent, DevGoal, DevHealth, DevOnline, DevPullReview, DevRelease, DevReview, DevWorker } from "./dev-platform";
import type { RuntimeActivity, RuntimeSchedule } from "./runtime-tasks";

/** 出了什么事：运行时给原因码和原话，这里按界面语言说出来。 */
export type DevNote = { code: string; detail: string };

export type DevProject = {
  id: string;
  name: string;
  path: string;
  /** GitHub 上的 owner/name；不在 GitHub 上的没有。 */
  repo: string | null;
  has_remote: boolean;
  base: string;
  collect: RuntimeSchedule | null;
  test: string;
  agent: string;
  reader: string;
  collected_at: string | null;
  /** 正在下载。 */
  preparing: boolean;
  /** 正在整理的反馈。 */
  reading: string[];
  reading_task: string;
  error: DevNote | null;
  pulls: { number: number; title: string; url: string; draft: boolean; outside?: boolean }[];
  /** 还没整理的反馈条数。 */
  unread: number;
  collecting: boolean;
  folder_missing: boolean;
  /** 到点自动开工；关着就没有。 */
  auto: DevAuto | null;
  /** 连接的 GitHub 账号：“你写的”指它写的。 */
  login: string | null;
  /** 用 gh 的哪个账号；没有就是连接的那个。 */
  account: string | null;
  /** 每次收集后，对照代码看哪些已经做完了：告诉我、打标签、关闭、不看。 */
  tidy: DevTidy;
  tidied_at: string | null;
  /** 正在看 GitHub 上有哪些开着。 */
  tidying: boolean;
  /** 只看不动；空的是到草稿 PR。 */
  level?: "" | "look" | "watch";
  /** 没选过是空的：从零做的一直做，其余拿不准就停。 */
  mode?: "" | WorkMode;
  /** 权限：空的跟着「设置 › 智能体 › 自主程度」，full 什么都不问，ask 照平时的问。 */
  access?: WorkAccess;
  tier?: "" | "high" | "low";
  review?: "" | "on";
  reviewer?: string;
  functional_review?: "" | "on";
  functional_reviewer?: string;
  functional_url?: string;
  /** 合并由谁定：空的跟着权限，完全权限就是智能体。 */
  merge?: "" | "agent" | "me";
  /** 算下来现在是不是智能体定。 */
  agent_merges?: boolean;
  /** 产品规划：空的跟着权限。 */
  planning?: "" | "agent" | "tell" | "off";
  /** 新页面长什么样由谁挑：空的是人。 */
  looks?: "" | "agent";
  /** 规划里在等人：direction 或 ideas。 */
  product_asks?: string | null;
  fallback?: string;
  hooks?: boolean;
  repairs?: number | null;
  most_files?: number | null;
  most_lines?: number | null;
  item_minutes?: number | null;
  skip_labels?: string;
  tokens_per_day?: number;
  item_tokens?: number;
  author?: string;
  serve?: string;
  release?: DevRelease;
  /** 上线，或者做成安装包。 */
  online?: DevOnline;
  health?: DevHealth;
  checking_health?: boolean;
  pull_reviews?: Record<string, DevPullReview>;
  /** 开发服务所在的终端。 */
  bench?: string | null;
};

/** 它自己做主的一件事：开工、一步做好、换人、放到最后、没人答就算了…… */
export type DevDiary = { at: string; code: string; detail: string };

/** 什么时候停下来找人：一直做、每步看一眼、拿不准就停。 */
export type WorkAccess = "" | "full" | "ask";

export type WorkMode = "go" | "step" | "usual";

/** 空的和 tell 一样：以前的项目没有选过。 */
export type DevTidy = "" | "off" | "tell" | "mark" | "close";

/** 一个开着的 Issue、PR，或清单里的一项，对照代码的结果。 */
export type DevFinding = {
  id: string;
  project: string;
  /** item：清单里的一项，自己没有对应的 Issue。 */
  kind: "issue" | "pull" | "item";
  item: string;
  number: number;
  title: string;
  url: string;
  commit: string;
  at: string;
  /** 空的就是已经有结果。 */
  state: "" | "waiting" | "asked";
  verdict: "" | "done" | "partly" | "not_done" | "unsure" | "already_in" | "issues_closed" | "conflict" | "stale";
  points: { what: string; met: boolean; file: string; line: number }[];
  why: string;
  comment: string;
  decided: "" | "keep" | "marked" | "closed";
};

export type DevAuto = { schedule: RuntimeSchedule; label: string; most: number };

/** 对项目说的一句话，或者它的回答。 */
export type DevSaid = {
  id: string;
  project: string;
  at: string;
  mine: boolean;
  text: string;
  state: "" | "waiting" | "asked" | "failed";
  error: DevNote | null;
  did: DevDid[];
  /** 开发智能体说的：属于哪一项的对话；空的就不是。 */
  item: string;
  /** 说完时副本里改了几个文件。 */
  changed: number;
};

export type DevDid = {
  what: "add" | "start" | "later" | "first" | "stop" | "dismiss" | "revise" | "redesign" | "logo" | "collect" | "check" | "kept" | "not_kept";
  item: string;
  title: string;
  /** asking：要你点头才做。 */
  state: "done" | "asking" | "refused" | "no";
  why: string;
};

export type DevItemStatus =
  | "listed"
  | "queued"
  | "working"
  | "checking"
  /** 和你一起开发的：说完一轮，等你下一句。 */
  | "talking"
  | "held"
  | "branch"
  | "pr"
  | "failed"
  | "dismissed"
  | "done";

export type DevItem = {
  id: string;
  project: string;
  kind: "bug" | "request" | "question" | "other" | "goal";
  title: string;
  brief: string;
  urgent: boolean;
  /** 说明是你的原话，不是整理出来的。 */
  mine: boolean;
  /** 到点可以自动开工。 */
  ready: boolean;
  sources: { key: string; url: string; text: string }[];
  status: DevItemStatus;
  updated_at: string;
  worktree: string;
  branch: string;
  error: DevNote | null;
  /** 为什么停下来等人看。 */
  holds: DevNote[];
  test: string;
  test_output: string;
  reply: string;
  pushed: boolean;
  pr: number | null;
  url: string;
  /** 它在“任务”里的那段对话。 */
  task: string;
  /** 怎么结束的：Issue 关了、PR 合并了、代码里本来就有。 */
  ended: "" | "closed" | "merged" | "found";
  /** 和你一起开发的那种；说到别的去了就算说完。 */
  talk: boolean;
  topic_over: boolean;
  /** 它做事时你插的话，做完手上这一轮就交给它。 */
  more: string;
  /** 副本里改了几个文件。 */
  changed: number;
  /** 对照代码的结果；没对照过、不在待选里的没有。 */
  check: { state: "" | "waiting" | "asked"; verdict: DevFinding["verdict"]; met: number; all: number } | null;
  /** 智能体正等人批准一步。 */
  waiting?: boolean;
  /** 它问的是什么；回答要交给问的那个会话。 */
  asks?: (RuntimeActivity & { session_id: string })[];
  /** 正在做的才有：到哪一步、在跑什么。 */
  now?: DevNow | null;
  goal?: DevGoal | null;
  review?: DevReview | null;
  tokens?: number;
  /** 值得知道，但不为它停下。 */
  warns?: DevNote[];
  /** 没通过、自己改过几次；一共干了多少秒。 */
  repairs?: number;
  worked?: number;
  /** 中途断了的，到这个时间自己再试；空的不会。 */
  not_before?: string;
  /** 停着，但马上会自己接着做，不用管。 */
  goes_on?: boolean;
  /** 合并这件事走到哪了；没交给智能体的是空的。 */
  merge?: { state: "" | "waiting" | "person" | "merged"; why: DevNote | null; by: string };
  /** 智能体正在处理合并，不用管。 */
  merging?: boolean;
  /** 你给了完全权限，不会停下来问。 */
  full?: boolean;
  /** 它自己做过、定过的事，按先后。 */
  diary?: DevDiary[];
  /** 停下来时它自己说的：试过什么、卡在哪、要你定什么。 */
  stuck?: { tried: string; on: string; decide: string };
};

export type DevStage = {
  what: "test" | "gate" | "step" | "review" | "qa" | "verify" | "commit" | "push";
  name: string;
  command: string;
  started_at: string;
};

export type DevNow = {
  /** 智能体在写的时候没有。 */
  stage: DevStage | null;
  /** 目标的第几步；不是目标的是 0。 */
  step: number;
  steps: number;
  step_title?: string | null;
  planning: boolean;
  /** 没通过、自己改过几次。 */
  repairs: number;
};

/** 现场：打开看的时候才读。 */
export type DevLive = DevNow & {
  text: string;
  failed: { what: string; name: string; command: string; text: string; at: string } | null;
  agent: { running: boolean; waiting: boolean; terminals: string[]; activity: RuntimeActivity[] };
};

export type DevBoard = {
  projects: DevProject[];
  items: DevItem[];
  talk: DevSaid[];
  findings: DevFinding[];
  max_running: number;
  max_per_project: number;
  github_connected: boolean;
  /** 新项目默认放在哪。 */
  new_home?: string;
  agents?: DevAgent[];
  google_accepted?: boolean;
  worker?: DevWorker;
  /** 现在为什么不自动开工；null 是没有原因要等。 */
  waits?: string | null;
  tokens_per_day?: number;
  digest?: { done: number; pulls: number; held: number; failed: number; tokens?: number };
  platforms?: string[];
};

export type DevAction =
  | "start"
  | "save"
  | "stop"
  | "revise"
  | "check"
  | "push"
  | "dismiss"
  | "restore"
  | "ready"
  | "first"
  /** 带上刚才查出的问题，让它接着改。 */
  | "mend"
  /** 审查还有意见，先留着，做下一步。 */
  | "pass"
  /** 这一步看过了，做下一步。 */
  | "next"
  /** 只在这台电脑上的项目：把做好的放进项目文件夹。 */
  | "take"
  /** 只在页面上的两样：看改动、看对话。 */
  | "diff"
  | "open";

/** 这一项此刻能做什么。和运行时允许的一致，多给了也会被它拒绝。 */
export function itemActions(item: Pick<DevItem, "status" | "worktree" | "holds" | "goal" | "not_before">, onlyHere = false): DevAction[] {
  const copy: DevAction[] = item.worktree ? ["diff", "check"] : [];
  switch (item.status) {
    case "listed":
      return ["start", "ready", "save", "dismiss"];
    case "queued":
      return ["first", "save", "stop", "dismiss"];
    case "working":
      return ["revise", "open", "stop"];
    case "talking":
      return ["revise", "save", ...copy, "open", "dismiss"];
    case "checking":
      return ["open"];
    case "held": {
      // 什么都没改的，没有东西可推。
      const empty = item.holds.some((hold) => hold.code === "no_change");
      if (item.holds.some((hold) => hold.code === "draw" || hold.code === "choose")) return ["dismiss"];
      // 等你同意计划的，还没有东西可推；用完了限额的，再开始就是。
      if (item.holds.some((hold) => hold.code === "plan")) return ["revise", "open", "dismiss"];
      if (item.holds.some((hold) => hold.code === "time")) return ["start", "revise", "open", ...copy, "dismiss"];
      if (item.holds.some((hold) => hold.code === "budget" || hold.code === "rounds")) return ["start", "open", ...copy, "dismiss"];
      if (item.holds.some((hold) => hold.code === "look")) return ["next", "revise", "open", ...copy, "dismiss"];
      const only = (...codes: string[]) => item.holds.length > 0 && item.holds.every((hold) => codes.includes(hold.code));
      const mend: DevAction[] = only("test", "gate", "hook", "review", "qa", "verify", "step", "no_progress", "no_change", "nothing_new") ? ["mend"] : [];
      // 审查有意见的，先放过做下一步；放过的最后一起改。
      const pass = item.goal?.state === "going" && only("review", "no_progress") && item.holds.some((hold) => hold.code === "review");
      return empty ? [...mend, "open", "revise", "dismiss"] : [...mend, "revise", pass ? "pass" : "push", "open", ...copy, "dismiss"];
    }
    case "failed":
      return ["start", ...(willRetry(item) ? (["stop"] as DevAction[]) : []), ...(item.worktree ? (["revise"] as DevAction[]) : []), "open", ...copy, "dismiss"];
    case "branch":
    case "pr":
      if (onlyHere && item.status === "branch") return ["take", "revise", "open", ...copy, "dismiss"];
      return ["revise", "open", ...copy, "dismiss"];
    case "dismissed":
      return ["restore"];
    default:
      return [];
  }
}

/** 停下来等你的：试过什么、卡在哪、要你定什么。它自己说了就用它的话，没说就按记录说。 */
export function decision(item: Pick<DevItem, "status" | "holds" | "error" | "repairs" | "worked" | "stuck">): { tried: string; on: string; decide: string } | null {
  if (item.status !== "held" && item.status !== "failed") return null;
  const codes = item.status === "failed" ? [item.error?.code ?? ""] : item.holds.map((hold) => hold.code);
  // 等你看计划的，步骤就在下面。
  if (["plan", "draw", "choose"].some((code) => codes.includes(code)) && item.status === "held") return null;
  const minutes = Math.round((item.worked ?? 0) / 60);
  // 太大的数是运行时的记号，不是次数。
  const repairs = (item.repairs ?? 0) < 100 ? (item.repairs ?? 0) : 0;
  const did = [minutes > 0 ? t("做了 {count} 分钟", { count: minutes }) : "", repairs > 0 ? t("没通过后自己改了 {count} 次", { count: repairs }) : ""].filter(Boolean);
  const said = item.stuck;
  return { tried: said?.tried || did.join(" · "), on: said?.on ?? "", decide: said?.decide || toDecide(codes) };
}

function toDecide(codes: string[]): string {
  const has = (...any: string[]) => any.some((code) => codes.includes(code));
  if (has("secret")) return t("看看里面是不是真的密钥。是就让它拿掉，不是再推送。");
  if (has("cannot_run")) return "";
  if (has("test", "gate", "hook", "step", "verify", "no_progress")) return t("告诉它换个什么办法，还是看过改动照样推送？");
  if (has("review")) return t("挑出来的问题要不要改？要改就说一声，不用改就推送。");
  if (has("qa")) return t("功能 Review 发现了交互或运行问题，让开发 AI 继续 debug，还是看过后直接推送？");
  if (has("many_files", "many_lines")) return t("看过改动就推送，还是让它拆小、先做一部分？");
  if (has("pipeline")) return t("这些文件会影响构建和发布。看过没问题就推送。");
  if (has("stray")) return t("这些文件要留吗？不要就让它删掉。");
  if (has("time", "budget", "rounds")) return t("接着做，还是改小一点再做？");
  if (has("no_change", "nothing_new")) return t("回答它，换个说法再试，还是不做了？");
  if (has("agent", "interrupted", "stopped")) return t("再试一次，还是先不做？");
  return "";
}

/** 中途断了，过一会儿自己再试，不用人管。 */
export function willRetry(item: Pick<DevItem, "status" | "not_before">): boolean {
  return item.status === "failed" && Boolean(item.not_before);
}

/** 项目现在的工作方式；没选过的，从零做的一直做，其余拿不准就停。 */
export function modeOf(project: Pick<DevProject, "mode">, fresh: boolean): WorkMode {
  return project.mode || (fresh ? "go" : "usual");
}

/** 停下来时，用大白话说哪里不对：一句标题，几条具体的。 */
export function whatIsWrong(item: Pick<DevItem, "holds" | "review" | "status" | "error">): { title: string; points: string[]; more: number } | null {
  const has = (...codes: string[]) => item.holds.some((hold) => codes.includes(hold.code));
  if (item.status === "failed") {
    return { title: item.error?.code === "stopped" ? t("你停下了它") : t("中途出了点问题，多半再试一次就好"), points: [], more: 0 };
  }
  if (has("time", "budget", "rounds")) return { title: t("这一步做得比较久，先停下来问你一声"), points: [], more: 0 };
  if (has("review")) {
    const must = (item.review?.problems ?? []).filter((problem) => problem.level === "must");
    // 以前的审查没有大白话那一句，用它原来的话。
    const points = must.map((problem) => problem.plain || problem.what);
    return { title: t("能用了，但检查时发现 {count} 处不对", { count: must.length }), points: points.slice(0, 5), more: Math.max(0, points.length - 5) };
  }
  if (has("test", "step", "gate", "hook", "verify")) return { title: t("这一步还没做对，自动检查没通过"), points: [], more: 0 };
  if (has("no_change", "nothing_new")) return { title: t("它没有动手，可能是有事要你定"), points: [], more: 0 };
  return null;
}

/** 停在人这里的。 */
/** 正在画设计稿：不用人管。 */
export function isDrawing(item: Pick<DevItem, "status"> & Partial<Pick<DevItem, "goal">>): boolean {
  return item.status === "held" && item.goal?.look?.state === "making";
}

export function needsYou(item: Pick<DevItem, "status" | "waiting" | "not_before" | "goes_on"> & Partial<Pick<DevItem, "merge" | "goal">>): boolean {
  if (item.goes_on || isDrawing(item)) return false;
  // 交给智能体定的，它拿不准才轮到人。
  if (item.status === "pr" && item.merge?.state === "person") return true;
  return item.status === "held" || (item.status === "failed" && !willRetry(item)) || ((item.status === "working" || item.status === "checking") && item.waiting === true);
}

export function groupItems(items: DevItem[]) {
  const is = (...statuses: DevItemStatus[]) => items.filter((item) => statuses.includes(item.status));
  const newest = (a: DevItem, b: DevItem) => b.updated_at.localeCompare(a.updated_at);
  return {
    attention: items.filter(needsYou).sort(newest),
    // 代码里已经有了的，列在「可以收尾的」里。紧急的在前，其余按进来的顺序。
    listed: is("listed").filter((item) => item.check?.verdict !== "done").sort((a, b) => Number(b.urgent) - Number(a.urgent)),
    active: items.filter((item) => ["queued", "working", "checking", "talking"].includes(item.status) || isDrawing(item)).filter((item) => !needsYou(item)),
    delivered: is("branch", "pr").filter((item) => !needsYou(item)).sort(newest),
    ended: is("done", "dismissed").sort(newest),
  };
}

/** 从零做一个软件走到哪了。 */
export type MakingStage = "planning" | "drawing" | "choose" | "agree" | "making" | "retry" | "look" | "asks" | "stuck" | "ready" | "taken";

/** 从零做的那一项，和它走到哪了；不是从零做的项目没有。 */
export function makingOf<T extends Pick<DevItem, "goal" | "status" | "waiting" | "holds" | "not_before" | "goes_on">>(items: T[]): { item: T; stage: MakingStage } | null {
  const item = items.findLast((one) => one.goal?.fresh && one.status !== "dismissed");
  if (!item) return null;
  const stage = (): MakingStage => {
    // 停下的那几秒：它自己会接着来，不吓人。
    if (item.goes_on) return item.goal?.state === "planning" ? "planning" : "making";
    if (item.waiting && (item.status === "working" || item.status === "checking")) return "asks";
    switch (item.status) {
      case "done":
        return "taken";
      case "branch":
      case "pr":
        // 一步刚存好、下一步还没开始的那一两秒，不算做好了。
        return item.goal?.state === "going" ? "making" : "ready";
      case "held":
        if (item.goal?.look?.state === "making") return "drawing";
        if (item.goal?.look?.state === "choose") return "choose";
        if (item.goal?.state === "proposed") return "agree";
        return item.holds?.some((hold) => hold.code === "look") ? "look" : "stuck";
      case "failed":
        return willRetry(item) ? "retry" : "stuck";
      case "talking":
      case "listed":
        return "stuck";
      default:
        return item.goal?.state === "planning" ? "planning" : "making";
    }
  };
  return { item, stage: stage() };
}

/** 前四步里的第几步（从 0 数）：说想法、看步骤、它来做、打开看看；都走完是 4，后面是给别人用、听反馈。还在列步骤时停下来问人或者卡住的，仍算在「看步骤」。 */
export function makingPart(stage: MakingStage, planning = false): number {
  if (planning) return 1;
  return { planning: 1, drawing: 1, choose: 1, agree: 1, making: 2, retry: 2, look: 2, asks: 2, stuck: 2, ready: 3, taken: 4 }[stage];
}

/** 正在和你一起开发的那一项：你说的话都交给它。 */
export function currentTalk<T extends Pick<DevItem, "talk" | "topic_over" | "status">>(items: T[]): T | null {
  return items.findLast((item) => item.talk && !item.topic_over && item.status !== "done" && item.status !== "dismissed") ?? null;
}

/** 待选的一项旁边写什么：对照代码的结果。没有就不写。 */
export function checkText(check: DevItem["check"]): string {
  if (!check) return "";
  if (check.state) return t("正在对照代码");
  if (check.verdict === "partly") return t("代码里有一部分（{met}/{all}）", { met: check.met, all: check.all });
  if (check.verdict === "not_done") return t("代码里还没有");
  if (check.verdict === "unsure") return t("看不出做没做");
  return "";
}

/** 可以收尾的在前；其余的收着。 */
export function groupFindings(findings: DevFinding[]) {
  const judged = findings.filter((f) => !f.state);
  const ready = (f: DevFinding) => !f.decided && (f.kind === "pull" || f.verdict === "done");
  return {
    looking: findings.filter((f) => f.state),
    ready: judged.filter(ready).sort((a, b) => a.number - b.number),
    rest: judged.filter((f) => !ready(f)).sort((a, b) => a.number - b.number),
  };
}

export function findingText(finding: Pick<DevFinding, "kind" | "verdict" | "decided" | "why" | "points">): string {
  if (finding.decided === "closed") return t("已关闭");
  if (finding.decided === "keep") return finding.kind === "item" ? t("你说还要做") : t("你说先留着");
  if (finding.decided === "marked") return t("做完了，已打标签");
  switch (finding.verdict) {
    case "done":
      return t("做完了");
    case "partly":
      return t("做了一部分（{met}/{all}）", { met: finding.points.filter((p) => p.met).length, all: finding.points.length });
    case "not_done":
      return t("还没做");
    case "already_in":
      return t("改动都已经在代码里了");
    case "issues_closed":
      return t("对应的 {issues} 已经关闭", { issues: finding.why });
    case "conflict":
      return t("和现在的代码冲突，合并不了");
    case "stale":
      return t("{days} 天没有动静", { days: finding.why });
    default:
      return t("说不准");
  }
}

/** 它替你做了什么，一行一件。 */
export function didText(did: DevDid): string {
  const title = did.title;
  if (did.what === "check") {
    return did.state === "refused" ? t("没能检查：{why}", { why: did.why }) : t("正在对照代码检查，已经做完的会列在「可以收尾的」里");
  }
  if (did.what === "redesign" || did.what === "logo") {
    if (did.state === "refused") return t("没能开始画：{why}", { why: devErrorText(did.why) });
    return did.what === "logo" ? t("在画新 logo，几分钟后给你挑") : t("在画新界面，几分钟后给你挑");
  }
  if (did.state === "refused") return t("没能做到（{title}）：{why}", { title, why: did.why });
  if (did.state === "no") return t("没有动：{title}", { title });
  const asking = did.state === "asking";
  switch (did.what) {
    case "add":
      return t("新加了一项，已排队：{title}", { title });
    case "start":
      return asking ? t("要开始做吗：{title}", { title }) : t("已排队：{title}", { title });
    case "later":
      return asking ? t("要留到定时开工时做吗：{title}", { title }) : t("留到定时开工时做：{title}", { title });
    case "first":
      return t("排到最前面了：{title}", { title });
    case "stop":
      return t("停下了：{title}", { title });
    case "dismiss":
      return asking ? t("要去掉吗：{title}", { title }) : t("去掉了：{title}", { title });
    case "revise":
      return t("把你的话交给智能体了：{title}", { title });
    case "kept":
      return t("检查过了，已经放进你的文件夹：{title}", { title });
    case "not_kept":
      return t("做好了，但没能放进你的文件夹，你点「放进项目文件夹」就知道为什么：{title}", { title });
    case "collect":
      return t("正在读 GitHub 上的 Issue");
    default:
      return title;
  }
}

/** 没装 git：哪一步先碰到都一样说。 */
const NO_GIT = /could not start git\b/;

/** 它自己做主的事，用它的口气说；不认识的不说。 */
export function diaryText(did: DevDiary): string {
  switch (did.code) {
    case "began":
      return t("步骤列好了，一共 {count} 步，我直接开工了。", { count: did.detail });
    case "passed":
      return t("做好了：{step}", { step: did.detail });
    case "put_off":
      return t("有些小问题我记下了，先往下做，最后一起改。");
    case "handed": {
      const [from = "", to = ""] = did.detail.split(">");
      return t("{from} 试了几次没做对，换 {to} 接着做。", { from: agentName(from), to: agentName(to) });
    }
    case "anew":
      return t("这条路走不通，我从头想了一遍再做。");
    case "later":
      return t("{agent} 的用量用完了或者太忙，我等它恢复，每半小时看一次。", { agent: agentName(did.detail) });
    case "refused":
      return t("想问你一件事，没等到回答，就当你不同意，绕开了：{what}", { what: did.detail });
    case "removed":
      return t("用不着的文件我删掉了，只在我自己的工作副本里：{what}", { what: did.detail });
    case "let_go":
      return t("还有几处怎么改都不满意，不影响用，我写在最后告诉你。");
    case "merge_mend":
      return t("合并前又看了一遍，还有要改的，我接着改：{why}", { why: did.detail });
    case "merged":
      return t("已经合并了：{why}", { why: did.detail });
    case "kept":
      return t("已经放进你的文件夹了。");
    case "not_kept":
      return t("想放进你的文件夹，但没放成，你点一下「满意，就要这个」就知道为什么。");
    case "finished":
      return Number(did.detail) > 0 ? t("全部做完了，还有 {count} 处没改好，列在下面。", { count: did.detail }) : t("全部做完了，也检查过了。");
    default:
      return "";
  }
}

export function devNoteText(note: DevNote): string {
  const detail = note.detail;
  if (NO_GIT.test(detail)) return t("这台电脑上没有 git。先从 git-scm.com 安装，再试一次。");
  switch (note.code) {
    case "github_connect":
      return t("GitHub 不让读这个仓库。它是私有的，或者没登录的次数用完了：连接 GitHub 再试。（{detail}）", { detail });
    case "github_refused":
      return t("GitHub 拒绝了。检查连接的密钥有没有这个仓库的权限（Issues、Pull requests、Contents）。（{detail}）", { detail });
    case "github_unreachable":
      return t("连不上 GitHub：{detail}", { detail });
    case "github_error":
      return t("GitHub 报错：{detail}", { detail });
    case "download":
      return t("没能下载：{detail}", { detail });
    case "reading":
      return t("反馈没整理成，都还留着，点「现在收集」再试：{detail}", { detail });
    case "base":
      return t("没能取到最新代码：{detail}", { detail });
    case "checking":
      return t("没能对照代码检查：{detail}", { detail });
    case "tidying":
      return t("做完的 Issue 没能自动处理：{detail}", { detail: devErrorText(detail) });
    case "changed_since":
      return detail ? t("{detail} 在检查之后又有变化，再检查一次", { detail }) : t("检查之后又有变化，再检查一次");
    case "say":
      return t("没能弄懂这句话：{detail}", { detail });
    case "worktree":
      return t("没能建工作副本：{detail}", { detail });
    case "start":
      return t("智能体没能启动：{error}", { error: detail });
    case "agent":
      return t("智能体中途出错：{detail}", { detail });
    case "stopped":
      return t("你停下了它");
    case "interrupted":
      return t("后台服务几次中断了它");
    case "gone":
      return t("它的对话被删掉了");
    case "commit":
      return t("没能提交：{detail}", { detail });
    case "test":
      return detail ? t("测试没跑起来：{detail}", { detail }) : t("测试没通过");
    case "push":
      return t("没能推送：{detail}", { detail });
    case "no_change":
      return t("智能体没有改任何东西。看看它说了什么，可能是在问你。");
    case "nothing_new":
      return t("这次没有新的改动。看看它说了什么。");
    case "pipeline":
      return t("改到了构建、发布或权限相关的文件：{detail}", { detail });
    case "secret":
      return detail ? t("像是包含密钥的文件：{detail}", { detail }) : t("改动里有像密钥的内容");
    case "many_files":
      return t("一次改了 {detail} 个文件", { detail });
    case "many_lines":
      return t("一次改了 {detail} 行", { detail });
    case "time":
      return t("做了 {detail} 分钟还没做完，先停下", { detail });
    case "plan":
      return detail ? t("没列出能用的步骤：{detail}", { detail }) : t("步骤列好了，看看要不要这样做");
    case "draw":
      return t("正在画设计稿，几分钟就好，画好会提醒你");
    case "choose":
      return t("设计稿画好了，挑一张");
    case "no_looks":
      return t("设计稿没画成：{detail}", { detail });
    case "look":
      return t("第 {step} 步做好了，等你看一眼", { step: Number(detail) + 1 });
    case "rounds":
      return t("已经出动 {detail} 次还没做完，先停下。接着做就再点开始", { detail });
    case "budget":
      return t("到了这一项的 token 限额（用了 {detail}）。接着做就再点开始", { detail });
    case "hook":
      return t("仓库自己的提交检查没过：{detail}", { detail });
    case "cannot_run":
      return t("这条命令在这台电脑上跑不起来。装好它，或者在设置里改掉：{detail}", { detail });
    case "gate":
      return t("检查没通过：{detail}", { detail });
    case "step":
      return t("这一步还没算做完：{detail}", { detail });
    case "review":
      return t("另一个智能体看出了问题：{detail}", { detail });
    case "qa":
      return t("功能 Review 实测未通过：{detail}", { detail });
    case "qa_touched":
      return t("实测的智能体动了文件，已经恢复成测试前的样子。");
    case "no_qa":
      return t("未能执行功能 Review：{detail}", { detail });
    case "review_left":
      return t("测试通过了，但另一个智能体还有意见。没有再反复改，意见写在草稿 PR 里，合并前看一眼。");
    case "no_review":
      return t("没能让另一个智能体看：{detail}", { detail });
    case "verify":
      return t("在 {detail} 上没通过", { detail });
    case "host_away":
      return t("连不上 {detail}，那边没验证", { detail });
    case "no_progress":
      return t("自己改了几次，还是同样的问题，要你看看");
    case "stray":
      return t("多出了不该提交的文件：{detail}", { detail });
    case "refit":
      return t("和项目里后来的改动冲突了，正在按最新的代码重新合");
    case "ripple":
      return t("这些地方可能也要跟着改：{detail}", { detail });
    case "companion":
      return t("别的项目可能要跟着改：{detail}", { detail });
    case "one_sided":
      return t("样式写死了左右，从右往左的语言会反：{detail}", { detail });
    case "prepare":
      return t("新版本准备到一半停下了：{detail}", { detail });
    case "merge_checks":
      return t("等 GitHub 上的检查跑完，再决定合不合并。");
    case "merge_judging":
      return t("另一个智能体正在判断要不要合并。");
    case "merge_mending":
      return t("合并前还有要改的，正在改：{detail}", { detail });
    case "merge_updating":
      return t("项目有了新改动，先合进来再测一遍。");
    case "merge_yes":
      return t("智能体决定合并：{detail}", { detail });
    case "merge_person":
      return t("智能体觉得这个该你来定：{detail}", { detail });
    case "merge_mends":
      return t("改了几次还是不能合并，你看一眼：{detail}", { detail });
    case "merge_moving":
      return t("项目一直在变，追了几次都没赶上，你来合并吧。");
    case "merge_others":
      return t("这个 PR 在 GitHub 上被别人改过了，不自动合并。");
    case "merge_asked":
      return t("GitHub 上有人要求先修改，不自动合并。");
    case "merge_copy":
      return t("它的工作副本不在了或者被动过，不自动合并。");
    case "merge_untested":
      return t("没有任何测试能证明它是好的，不自动合并。给项目填上测试命令就行。");
    case "merge_slow":
      return t("GitHub 上的检查几个小时还没跑完，你看一眼。");
    case "merge_long":
      return t("改动太大，智能体看不全，不替你决定。");
    case "merge_judge":
      return t("没能问到判断合并的智能体：{detail}", { detail });
    case "merge_refused":
      return t("GitHub 不让合并：{detail}", { detail });
    case "merge_unknown":
      return t("找不到它的 PR，不能自动合并。");
    case "merge":
      return t("没能合并：{detail}", { detail });
    case "online_elsewhere":
      return t("这次要发到另一个地方：{detail}。看过没问题，再点一次公开。", { detail });
    case "online_not_ours":
      return t("这个网站不是在这里建的，不能从这里下线。");
    case "online_node":
      return detail
        ? t("这台电脑上的 Node.js 太旧（{version}），到 nodejs.org 装新版，再回来试一次。", { version: detail })
        : t("还缺一个免费的工具 Node.js。到 nodejs.org 下载安装，再回来试一次。");
    case "online_sign_in":
      return t("还没登录 Cloudflare。");
    case "online_account":
      return t("你的 Cloudflare 里有几个账号，先选一个。");
    case "online_other_account":
      return t("现在登录的不是放这个网站的那个 Cloudflare 账号。换回原来的账号再试。");
    case "online_build":
      return t("没能打包：{detail}", { detail });
    case "online_test":
      return t("公开之前跑了一遍测试，没通过：{detail}", { detail });
    case "online_missing":
      return t("网页要用的文件不在里面，公开了会打不开：{detail}", { detail });
    case "online_secret":
      return t("这些文件里有像密钥的内容，公开后谁都看得到：{detail}", { detail });
    case "online_too_big":
      return t("放不上去，太大或者文件太多：{detail}", { detail });
    case "online_name":
      return t("网址只能用小写字母、数字和中间的短横线。");
    case "online_name_taken":
      return t("你的账号里已经有一个叫 {name} 的网站了，换个名字，免得盖掉它。", { name: detail });
    case "online_gone":
      return t("Cloudflare 上找不到 {name} 了，可能在那边被删掉了。", { name: detail });
    case "online_went_back":
      return t("新版本放上去后网站打不开，我已经换回上一版。");
    case "online_cut_off":
      return t("做到一半被中断了，不确定有没有完成。打开网站看一眼，再试一次。");
    case "online_nothing":
      return t("刚才准备的那一版不在了，重新准备一次。");
    case "online_busy":
      return t("正在忙，等它做完这一步。");
    case "online_hosting":
      return t("Cloudflare 那边没成功：{detail}", { detail });
    case "online_other":
      return t("中途出了点问题：{detail}", { detail });
    case "check":
      return t("没能检查：{why}", { why: detail });
    default:
      return detail || note.code;
  }
}

/** 运行时拒绝一个请求时说的话。 */
export function devErrorText(failure: unknown): string {
  const raw = failure instanceof Error ? failure.message : String(failure);
  if (NO_GIT.test(raw)) return t("这台电脑上没有 git。先从 git-scm.com 安装，再试一次。");
  const told = /note:([a-z_]+):([\s\S]*)/.exec(raw);
  if (told) return devNoteText({ code: told[1], detail: told[2] });
  if (/\balready_drawing\b/.test(raw)) return t("已经有一份在画，或者在等你挑了");
  if (/not on GitHub/.test(raw)) return t("这个项目不在 GitHub 上");
  if (/\bnot_git\b/.test(raw)) return t("这个文件夹不是 git 项目");
  if (/\bunsaved_changes\b/.test(raw)) return t("项目文件夹里有你没提交的改动。先提交或者撤掉，再放进去。");
  if (/\bchanged_since_check\b/.test(raw)) return t("检查之后副本又变了，先点「重新检查并提交」。");
  const base = /\bnot_on_base:(\S+)/.exec(raw);
  if (base) return t("项目文件夹现在不在 {branch} 分支上，先切回去。", { branch: base[1] });
  if (/already added/.test(raw)) return t("这个项目已经加过了");
  const exists = /exists:([^（(]+)/.exec(raw);
  if (exists) return t("那里已经有同名的文件夹：{path}", { path: exists[1].trim() });
  if (/not a GitHub repository/.test(raw)) return t("这不是 GitHub 仓库地址");
  if (/\bno_versions\b/.test(raw)) return t("没认出版本号写在哪，在设置的「看全部」里填 versions");
  if (/\bnothing_to_open\b/.test(raw)) return t("还没有能打开看的东西。如果它不是网页，用法写在文件夹里的 README 里。");
  if (/\bstill_open\b/.test(raw)) return t("它的终端没关成，过一会儿会自动再试。");
  if (/not a folder/.test(raw)) return t("没有这个文件夹");
  if (/agent is working on it/.test(raw)) return t("有智能体正在做它，先停下来");
  const long = /too_long:(\d+)/.exec(raw);
  if (long) return t("太长了，一次最多 {max} 个字，分几次粘贴", { max: long[1] });
  return raw;
}

/** 一句话说它到哪了。 */
export function nowText(item: Pick<DevItem, "status" | "waiting" | "now">): string {
  const now = item.now;
  const doing = () => {
    const stage = now?.stage;
    switch (stage?.what) {
      case "test":
        return t("正在跑测试");
      case "gate":
        return t("正在跑检查：{name}", { name: stage.name });
      case "step":
        return t("正在验证这一步做完没有");
      case "review":
        return t("另一个智能体正在做代码 Review");
      case "qa":
        return t("另一个智能体正在做功能 Review（实测 Debug）");
      case "verify":
        return t("正在 {name} 上验证", { name: stage.name });
      case "commit":
        return t("正在提交");
      case "push":
        return t("正在推送");
    }
    if (item.waiting) return t("等你确认");
    if (item.status === "checking") return t("正在检查和提交");
    if (now?.planning) return t("正在列步骤");
    return now?.repairs ? t("没通过，正在自己改（第 {n} 次）", { n: now.repairs }) : t("正在写代码");
  };
  return now && now.steps > 1 ? `${t("第 {step} 步，共 {steps} 步", { step: now.step, steps: now.steps })} · ${doing()}` : doing();
}

/** 1:05 这样的用时。 */
export function lasted(ms: number): string {
  const seconds = Math.max(0, Math.floor(ms / 1000));
  const two = (n: number) => String(n).padStart(2, "0");
  const minutes = Math.floor(seconds / 60);
  return minutes >= 60 ? `${Math.floor(minutes / 60)}:${two(minutes % 60)}:${two(seconds % 60)}` : `${minutes}:${two(seconds % 60)}`;
}

export type LogLine = { text: string; bad: boolean };

const BAD = /\b(error|errors|failed|failure|failures|panicked|exception|traceback|fatal)\b|\w+(Error|Exception)\b|^not ok\b|[✖✗✘×]|错误|失败/i;
/** pytest 和 jest 的行首记号，只认大写。 */
const MARKED = /^\s*(FAIL|E)\b/;
/** 说没有出错的那些行。 */
const FINE = /\b(0|no) (errors?|failed|failures?)\b|\b(errors?|failed|failures?)[:=]? ?0\b|\.\.\. ok$/i;
/** 别的数字里还有不是 0 的失败：1 passed; 2 failed; 0 errors。 */
const COUNTED = /\b[1-9]\d* (errors?|failed|failures?)\b|\b(errors?|failed|failures?)[:=] ?[1-9]/i;

/** 输出一行行分开，像是出错的标出来。只是帮人找，不拿它判断过没过。 */
export function logLines(text: string): LogLine[] {
  return text
    .replace(/\s+$/, "")
    .split(/\r?\n/)
    .map((line) => ({ text: line, bad: COUNTED.test(line) || MARKED.test(line) || (BAD.test(line) && !FINE.test(line)) }));
}

/** 只留出错的行和前后两行；中间略过的用 … 表示。 */
export function onlyBad(lines: LogLine[]): LogLine[] {
  const keep = lines.map((_, i) => lines.slice(Math.max(0, i - 2), i + 3).some((line) => line.bad));
  return lines.flatMap((line, i) => (keep[i] ? [line] : keep[i - 1] ? [{ text: "…", bad: false }] : []));
}
