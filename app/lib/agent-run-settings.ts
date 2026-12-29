/**
 * 控制台交给 agent 跑任务时用的设置：在哪个目录干活、用什么模式。
 *
 * 存在本机浏览器里（每台机器的项目路径本来就不一样），读写都包了 try/catch：
 * 隐私窗口或禁用存储时退回默认值，不影响跑任务。
 */

import type { BrainId, BrainMode } from "./provider";

export type AgentRunSettings = {
  /** 任务交给哪个 agent。 */
  agent: BrainId;
  /** agent 的工作目录。空串：不指定，用 unterm 自己的工作目录。 */
  cwd: string;
  /**
   * 受管：CLI 自己的 shell 和联网工具关掉，只能经 Unterm 执行（AGENTS.md
   * 的要求）。关掉则是托管：CLI 用自己的工具，但每次调用都先进收件箱。
   */
  governed: boolean;
  /**
   * 智能体不问人就能做多少（按网关的风险等级）：
   * - cautious（谨慎）：只放行只读；
   * - balanced（平衡，默认）：只读、工作文件夹里改文件、普通命令、在它自己的浏览器身份里操作；
   * - autonomous（放手）：再加上对外发送。
   * - full（完全权限）：删除也直接做，不等人；花钱、账号密钥跳过。
   * 前三档里，删除、读取账号密钥、花钱都要人答。
   */
  autonomy: AgentAutonomy;
  /**
   * 全自动：在“放手”之上，从不停下来等人。本来要问的（删除、账号密钥、花钱）
   * 跳过并在结果里列出来；你明确要求过的删除，核对后照做。
   */
  unattended: boolean;
  /**
   * 智能体在 Unzoo 浏览器里用哪个身份。空串：Nissewyn 给它预留的专用身份；
   * 也可以指定一个现有身份（比如登录了你账号的那个）。
   */
  browserProfile: string;
  /** 你看过说明、同意用的自带终端的智能体。运行时才有。 */
  acceptedAgents?: string[];
};

export type AgentAutonomy = "cautious" | "balanced" | "autonomous" | "full";

export const agentAutonomyLevels: readonly AgentAutonomy[] = ["cautious", "balanced", "autonomous"];

/** 设置里能选的五档：三档自主程度，加上“全自动”（该问的跳过）和“完全权限”（直接做）。 */
export type AgentMode = AgentAutonomy | "unattended";

export const agentModes: readonly AgentMode[] = [...agentAutonomyLevels, "unattended", "full"];

export function agentModeOf(settings: Pick<AgentRunSettings, "autonomy" | "unattended">): AgentMode {
  return settings.autonomy === "full" ? "full" : settings.unattended ? "unattended" : settings.autonomy;
}

export function withAgentMode(settings: AgentRunSettings, mode: AgentMode): AgentRunSettings {
  return mode === "unattended"
    ? { ...settings, autonomy: "autonomous", unattended: true }
    : { ...settings, autonomy: mode, unattended: mode === "full" };
}

export const AGENT_RUN_SETTINGS_KEY = "nissewyn.agent-run";

export const defaultAgentRunSettings: AgentRunSettings = {
  agent: "claude-code",
  cwd: "",
  governed: true,
  autonomy: "balanced",
  unattended: false,
  browserProfile: "",
};

const knownAgents: readonly string[] = ["claude-code", "codex-cli", "opencode", "agy", "qwen-code", "kimi-code", "api"];

export function parseAgentRunSettings(text: string | null): AgentRunSettings {
  if (!text) return { ...defaultAgentRunSettings };
  try {
    const raw = JSON.parse(text) as Partial<AgentRunSettings> & { browser_profile?: unknown; accepted_agents?: unknown };
    const accepted = raw.acceptedAgents ?? raw.accepted_agents;
    const browserProfile = raw.browserProfile ?? raw.browser_profile;
    return {
      agent:
        typeof raw.agent === "string" && knownAgents.includes(raw.agent)
          ? (raw.agent as BrainId)
          : defaultAgentRunSettings.agent,
      cwd: typeof raw.cwd === "string" ? raw.cwd.trim() : defaultAgentRunSettings.cwd,
      governed: typeof raw.governed === "boolean" ? raw.governed : defaultAgentRunSettings.governed,
      autonomy: raw.autonomy === "full" || agentAutonomyLevels.includes(raw.autonomy as AgentAutonomy)
        ? (raw.autonomy as AgentAutonomy)
        : defaultAgentRunSettings.autonomy,
      unattended: raw.autonomy === "full" || (raw.unattended === true && raw.autonomy === "autonomous"),
      browserProfile: typeof browserProfile === "string" ? browserProfile.trim() : "",
      ...(Array.isArray(accepted) ? { acceptedAgents: accepted.filter((id) => typeof id === "string") } : {}),
    };
  } catch {
    return { ...defaultAgentRunSettings };
  }
}

export function readAgentRunSettings(): AgentRunSettings {
  try {
    return parseAgentRunSettings(window.localStorage.getItem(AGENT_RUN_SETTINGS_KEY));
  } catch {
    return { ...defaultAgentRunSettings };
  }
}

export function writeAgentRunSettings(settings: AgentRunSettings): boolean {
  try {
    window.localStorage.setItem(AGENT_RUN_SETTINGS_KEY, JSON.stringify(settings));
    return true;
  } catch {
    return false;
  }
}

/** 能受管的智能体：自带 shell 关掉，终端和浏览器换成我们的。 */
const governedAgents: readonly string[] = ["claude-code", "codex-cli", "opencode", "agy", "api"];

/**
 * 这次运行用什么模式。Claude Code、Codex、OpenCode 支持受管；别的 agent
 * 退回托管，审批照样进收件箱。
 */
export function brainModeFor(agent: BrainId, settings: AgentRunSettings): BrainMode {
  return settings.governed && governedAgents.includes(agent) ? "governed" : "hosted";
}
