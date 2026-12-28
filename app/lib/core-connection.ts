/**
 * 控制台连到哪个后台服务（Core），拿什么令牌。
 *
 * 两种情况：
 * - **Nissewyn 桌面客户端**：界面打包在客户端里，和 Core 不同源。客户端
 *   外壳（Tauri）负责确保 Core 在跑，从 Core 的发现记录里读出地址和令牌，
 *   通过 `core_connection` 命令交给页面。
 * - **浏览器里打开**（Core 自己提供的页面，远程或调试用）：同源，令牌从
 *   /bootstrap.json 取。
 */

import { t } from "../i18n";

export type CoreConnection = {
  /** 接口地址前缀，如 http://127.0.0.1:19877；同源时为空串。 */
  base: string;
  token: string;
};

type TauriGlobal = {
  core?: { invoke?: (command: string, args?: Record<string, unknown>) => Promise<unknown> };
};

function tauri(): TauriGlobal | null {
  if (typeof window === "undefined") return null;
  return ((window as unknown as { __TAURI__?: TauriGlobal }).__TAURI__ ?? null) as TauriGlobal | null;
}

/** 是否运行在 Nissewyn 桌面客户端里。 */
export function inDesktopApp(): boolean {
  return Boolean(tauri()?.core?.invoke);
}

let pending: Promise<CoreConnection> | null = null;

export function coreConnection(): Promise<CoreConnection> {
  if (!pending) {
    pending = resolve().catch((error: unknown) => {
      // 下次再试：Core 可能还在启动，别把一次失败记成永久失败。
      pending = null;
      throw error;
    });
  }
  return pending;
}

async function resolve(): Promise<CoreConnection> {
  const invoke = tauri()?.core?.invoke;
  if (invoke) {
    const value = (await invoke("core_connection")) as Partial<CoreConnection> | null;
    if (!value?.base || !value.token) throw new Error(t("Nissewyn 的后台服务还没有就绪"));
    return { base: value.base.replace(/\/+$/, ""), token: value.token };
  }
  const response = await fetch("/bootstrap.json");
  if (!response.ok) throw new Error(t("bootstrap.json 返回 {status}", { status: response.status }));
  const body = (await response.json()) as { auth_token?: string };
  if (!body.auth_token) throw new Error(t("bootstrap.json 里没有 auth_token"));
  return { base: "", token: body.auth_token };
}

/** 后台服务上一个接口的完整地址。 */
export function coreUrl(connection: CoreConnection, path: string): string {
  return `${connection.base}${path}`;
}

/** Whether the background service starts at sign-in (desktop app on Windows). */
export async function autostartEnabled(): Promise<boolean> {
  const invoke = tauri()?.core?.invoke;
  if (!invoke) throw new Error(t("只有 Nissewyn 桌面版能设置开机启动"));
  return Boolean(await invoke("autostart_get"));
}

export async function setAutostart(enabled: boolean): Promise<boolean> {
  const invoke = tauri()?.core?.invoke;
  if (!invoke) throw new Error(t("只有 Nissewyn 桌面版能设置开机启动"));
  return Boolean(await invoke("autostart_set", { enabled }));
}

/**
 * Let the person choose a folder with the system's picker (desktop app only),
 * starting in `start`. `null` when they cancel.
 */
export async function pickFolder(start?: string): Promise<string | null> {
  const invoke = tauri()?.core?.invoke;
  if (!invoke) throw new Error(t("只有 Nissewyn 桌面版能选择文件夹"));
  const picked = await invoke("pick_folder", { start: start?.trim() || null });
  return typeof picked === "string" && picked ? picked : null;
}

/** Show a file in the system's file manager (desktop app only). */
export async function revealPath(path: string): Promise<void> {
  const invoke = tauri()?.core?.invoke;
  if (!invoke) throw new Error(t("只有 Nissewyn 桌面版能打开本机文件夹"));
  await invoke("reveal_path", { path });
}

/** 用系统的浏览器打开这台电脑上正在跑的网页。 */
export async function openLocal(url: string): Promise<void> {
  const invoke = tauri()?.core?.invoke;
  if (invoke) await invoke("open_local", { url });
  else window.open(url, "_blank", "noopener");
}

// ---- Upgrades (desktop app only; see src-tauri/src/service.rs and release.rs) -----

/** 升级前留下的旧后台服务还在不在，它在忙什么（`work` 为 null：它没说）。 */
export type ServiceStatus = { outdated: boolean; work: { runs: number; terminals: number } | null };
export type ReleaseCheck = { current: string; latest: string; newer: boolean };

async function desktop<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const invoke = tauri()?.core?.invoke;
  if (!invoke) throw new Error(t("只有 Nissewyn 桌面版能检查更新"));
  return (await invoke(command, args)) as T;
}

export const serviceStatus = () => desktop<ServiceStatus>("service_status");
/** 换上新版的后台服务。有任务在跑时不换；返回换完（或没换）之后的状态。 */
export const replaceService = (closeTerminals: boolean) => desktop<ServiceStatus>("service_replace", { closeTerminals });
/** 重启后台服务。有任务在跑，或开着终端又没说可以关时不动，返回 false。 */
export const restartService = (closeTerminals: boolean) => desktop<boolean>("service_restart", { closeTerminals });
export const appVersion = () => desktop<string>("app_version");
export const checkRelease = () => desktop<ReleaseCheck>("release_check");
export const openRelease = (version: string) => desktop<void>("release_open", { version });

// ---- Settings › Organization (desktop app only; see src-tauri/src/org.rs) --------

export type OrgMembership = {
  server: string;
  device_id: string;
  device_name: string;
  organization: { id: string; name: string };
  /** Who signed in to join; null when it joined with a join code. */
  user?: { email: string | null; name: string | null } | null;
  joined_at: number;
  last_contact: number | null;
  problem: OrgError | null;
};
export type OrgStatus = {
  membership: OrgMembership | null;
  removed: { organization: string; at: number; message: string } | null;
};
/** A stable `code` the page words, and the server's or system's own `detail`. */
export type OrgError = { code: string; detail: string };

/** The `{code, detail}` a failed org command rejects with, from whatever was thrown. */
export function orgError(failure: unknown): OrgError {
  if (failure && typeof failure === "object" && "code" in failure) {
    const { code, detail } = failure as Partial<OrgError>;
    return { code: String(code), detail: String(detail ?? "") };
  }
  return { code: "other", detail: failure instanceof Error ? failure.message : String(failure) };
}

async function org<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const invoke = tauri()?.core?.invoke;
  if (!invoke) throw { code: "desktop_only", detail: "" } satisfies OrgError;
  return (await invoke(command, args)) as T;
}

export const orgStatus = () => org<OrgStatus>("org_status");
export const orgRefresh = () => org<OrgStatus>("org_refresh");
export const orgJoin = (server: string, code: string) => org<OrgStatus>("org_join", { server, code });
/** Joining by signing in: opens the sign-in page in the system browser and returns its address. */
export const orgSsoBegin = (server: string) => org<string>("org_sso_begin", { server });
/** Waits for the browser to come back; `page` is what that tab then says, in the person's language. */
export const orgSsoWait = (page: { done: string; failed: string }) => org<OrgStatus>("org_sso_wait", { page });
export const orgSsoCancel = () => org<void>("org_sso_cancel");
export const orgLeave = () => org<{ status: OrgStatus; server_not_told: boolean }>("org_leave");
export const orgDismissRemoved = () => org<OrgStatus>("org_dismiss_removed");
