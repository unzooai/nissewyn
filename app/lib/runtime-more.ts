/**
 * 运行时的其余能力：网页上选取的一块、排队的话、记忆、工作区、每日上限、
 * 全部停下。都在本机，演示版没有。
 */

import { t } from "../i18n";

/** 在智能体的网页上选中的一块。文字来自网页，不是你说的话。 */
export type PickedElement = {
  selector: string;
  tag: string;
  role: string;
  label: string;
  text: string;
  link: string;
  url: string;
  title: string;
  /** 左、上、宽、高，都是占画面的比例。 */
  box: [number, number, number, number];
  /** 还能不能选大一圈。 */
  more: boolean;
};

/** 跟着一句话一起交给智能体的东西。 */
export type Attached =
  | {
      kind: "element";
      url: string;
      title: string;
      selector: string;
      tag: string;
      role: string;
      label: string;
      text: string;
      link: string;
      picture?: string | null;
    }
  | { kind: "quote"; text: string; source?: string };

export type WaitingMessage = { id: string; prompt: string; attached?: Attached[]; at: string };
export type SkippedChange = { at: string; what: string; why: string };
export type OwnCopy = { branch: string; repo: string; dir?: string; files?: number; names?: string[]; gone?: boolean };

export type Memory = {
  id: string;
  text: string;
  scope: string;
  private: boolean;
  until?: string | null;
  at: string;
  uses: number;
  used_at?: string | null;
};

export type Space = {
  id: string;
  name: string;
  folder: string;
  browser_profile: string;
  archived: boolean;
  trusted: boolean;
  /** 文件夹里会影响智能体的东西（CLAUDE.md 之类）。 */
  brings: string[];
  tasks: number;
  memories: number;
  /** 能用哪些连接器；没有就是全部。 */
  connectors?: string[] | null;
  /** 在自己的哪台服务器上做；空的就是这台电脑。 */
  server?: string;
};
export type SpaceBrought = { id: string; name: string; memories: number; tasks: number; failed: string[] };
/** 工作区的文件。里面没有登录、密钥、私密记忆和本机路径。 */
export type SpaceFile = {
  space: { name: string };
  left_out?: { private_memories?: number; watches?: number; folder?: boolean; browser?: boolean };
};
type SpacesView<Changed = string | null> = { spaces: Space[]; connectors?: { id: string; name: string }[]; changed?: Changed };

export type RunLimits = { runs_per_day: number; tokens_per_day: number; cost_per_day: number; at_once: number };
export type UsageToday = {
  limits: RunLimits;
  today: { runs: number; tokens: number; cost: number; cost_unknown: number; running: number };
  reached: "runs" | "tokens" | "cost" | null;
  held: boolean;
};

/** 这台电脑上存着什么、在哪，和升级前留的底。 */
export type OwnData = {
  version: string;
  folder: string;
  service_folder: string | null;
  kinds: { kind: "tasks" | "results" | "memory" | "records" | "snapshots" | "setup" | "other"; bytes: number }[];
  /** 登录和密钥存在系统的凭据库里的那些服务。 */
  keys: string[];
  snapshots: { id: string; version: string; taken_at: string; automatic: boolean }[];
  restore_next: string | null;
};

export type RunExtras = { fallback_agent: string; accepted_agents: string[] };

export type ShownTab = { tabId: string; url?: string; title?: string; image?: string };

type Post = <T>(path: string, body?: unknown) => Promise<T>;
type Get = <T>(path: string) => Promise<T>;

export function makeRuntimeMore(post: Post, get: Get) {
  const memories = async (body: unknown) => (await post<{ entries?: Memory[] }>("/api/console/memory", body)).entries ?? [];
  const spaces = (body: unknown) => post<SpacesView>("/api/console/spaces", body);
  const extras = (settings: Partial<RunExtras>): RunExtras => ({
    fallback_agent: settings.fallback_agent ?? "",
    accepted_agents: settings.accepted_agents ?? [],
  });
  return {
    elementAt: (tabId: string, x: number, y: number, up: number) =>
      post<PickedElement>("/api/console/computer/tab/element", { tab_id: tabId, x, y, up }),
    /** 任务做完后网页已经关了：重新打开，好在上面选。 */
    reopenTab: async (taskId: string, tabId: string): Promise<ShownTab> => {
      const view = await post<{ tab_id: string; url?: string; title?: string; format?: string; image_base64?: string }>(
        "/api/console/computer/tab/reopen",
        { task_id: taskId, tab_id: tabId },
      );
      return {
        tabId: view.tab_id,
        url: view.url,
        title: view.title,
        image: view.image_base64 ? `data:image/${view.format || "png"};base64,${view.image_base64}` : undefined,
      };
    },
    closeReopened: async (tabId: string) => {
      await post("/api/console/computer/tab/reopen", { tab_id: tabId, close: true });
    },
    /** 把选中那块的截图存进任务的文件夹，返回相对路径。 */
    keepPicture: async (taskId: string, image: string) =>
      (await post<{ path: string }>("/api/console/computer/tab/picture", { task_id: taskId, image })).path,
    /** 这一轮里不再让它用浏览器。 */
    takeBrowserBack: async (taskId: string) =>
      (await post<{ taken_back: boolean }>("/api/console/computer/browser/take-back", { task_id: taskId })).taken_back,
    queue: async (taskId: string, prompt: string, attached: Attached[]) => {
      await post("/api/console/tasks/queue", { task_id: taskId, prompt, attached });
    },
    unqueue: async (taskId: string, id: string) => {
      await post("/api/console/tasks/queue", { task_id: taskId, remove: id });
    },
    runSkipped: async (taskId: string, at: string) => {
      await post("/api/console/tasks/skipped", { task_id: taskId, at });
    },
    copy: async (taskId: string, bringBack = false) =>
      (await post<{ copy: OwnCopy }>("/api/console/tasks/copy", { task_id: taskId, bring_back: bringBack })).copy,
    memories: (reveal?: string) => memories({ op: "list", reveal }),
    remember: (entry: { id?: string; text: string; scope: string; private?: boolean; until?: string | null }) =>
      memories({ op: "put", ...entry }),
    forget: (id: string) => memories({ op: "forget", id }),
    spaces: async () => (await spaces({ op: "list" })).spaces,
    spacesView: () => spaces({ op: "list" }),
    exportSpace: async (id: string) =>
      (await post<{ file: SpaceFile }>("/api/console/spaces", { op: "export", id })).file,
    importSpace: async (file: unknown) => {
      const view = await post<SpacesView<SpaceBrought>>("/api/console/spaces", { op: "import", file });
      return { spaces: view.spaces, brought: view.changed as SpaceBrought };
    },
    /** SSH 设置里写着的服务器。 */
    servers: async () => (await get<{ servers?: string[] }>("/api/console/servers")).servers ?? [],
    /** 给“别的程序发来通知”做一个新地址，只给这一次。 */
    hookKey: () => post<{ key_hash: string; addresses: string[] }>("/api/console/hook-key", {}),
    saveSpace: (space: Partial<Space> & { name: string }, trust: boolean) =>
      spaces({
        op: "put",
        trust,
        space: {
          id: space.id ?? "",
          name: space.name,
          folder: space.folder ?? "",
          browser_profile: space.browser_profile ?? "",
          archived: space.archived ?? false,
          ...(space.connectors ? { connectors: space.connectors } : {}),
          server: space.server ?? "",
        },
      }),
    deleteSpace: async (id: string) => (await spaces({ op: "delete", id })).spaces,
    ownData: () => get<OwnData>("/api/console/own-data"),
    /** 下次后台服务启动时回到这一份；null 是不回了。 */
    restoreAtNextStart: (id: string | null) => post<OwnData>("/api/console/own-data/restore", { id: id ?? "" }),
    usageToday: () => get<UsageToday>("/api/console/usage-today"),
    stopAll: (resume = false) => post<{ held: boolean; stopped?: number }>("/api/console/stop-all", { resume }),
    extras: async () => extras((await get<{ settings: Partial<RunExtras> }>("/api/console/run-settings")).settings),
    /** 只改给出的几项，其余不动。 */
    saveExtras: async (patch: Partial<RunExtras> & { limits?: RunLimits }) =>
      extras((await post<{ settings: Partial<RunExtras> }>("/api/console/run-settings", patch)).settings),
  };
}

export type RuntimeMore = ReturnType<typeof makeRuntimeMore>;

/** 运行时用代号说的几种原因，换成人话；别的原样。 */
export function explainRuntime(message: string): string {
  const code = /\[(\w+)\]\s*([\s\S]*)$/.exec(message);
  switch (code?.[1]) {
    case "daily_limit":
      return code[2].startsWith("runs")
        ? t("今天的运行次数到上限了。可以在 设置 › 用量 里调高，或者明天再做。")
        : code[2].startsWith("cost")
          ? t("今天的花费到上限了。可以在 设置 › 用量 里调高，或者明天再做。")
          : t("今天的 token 用量到上限了。可以在 设置 › 用量 里调高，或者明天再做。");
    case "space_not_trusted":
      return t("还没有信任工作区“{name}”的文件夹。先到 设置 › 能力 › 工作区 里确认。", { name: code[2] });
    case "space_archived":
      return t("工作区“{name}”已归档。先在 设置 › 能力 › 工作区 里恢复它，或者给任务换一个。", { name: code[2] });
    case "needs_acceptance":
      return t("这个智能体用自己的终端和工具，不是每一步都会问你。先在 设置 › 智能体 里选它并确认。");
    default:
      return message;
  }
}

export function describeAttached(item: Attached): string {
  if (item.kind === "quote") return `“${item.text.length > 60 ? `${item.text.slice(0, 60)}…` : item.text}”`;
  const name = item.label || item.text || item.tag;
  return `${item.role || item.tag} · ${name.length > 40 ? `${name.slice(0, 40)}…` : name}`;
}
