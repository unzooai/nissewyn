"use client";

import { useCallback, useEffect, useState } from "react";
import { dateLocale, t } from "./i18n";
import type { BrainAgent } from "./lib/provider";
import { dollars } from "./lib/runtime-tasks";
import { explainRuntime, type RunExtras, type RunLimits, type RuntimeMore, type UsageToday } from "./lib/runtime-more";

/** 设置 › 用量：一天最多用多少，和智能体用不了时谁接手。 */
export function RunLimitsPanel({
  more,
  agents,
  notify,
}: {
  more: RuntimeMore;
  agents: BrainAgent[];
  notify: (message: string) => void;
}) {
  const [usage, setUsage] = useState<UsageToday | null>(null);
  const [extras, setExtras] = useState<RunExtras | null>(null);
  const [draft, setDraft] = useState<Record<keyof RunLimits, string>>({ runs_per_day: "", tokens_per_day: "", cost_per_day: "", at_once: "" });

  const load = useCallback(async () => {
    try {
      const [today, kept] = await Promise.all([more.usageToday(), more.extras()]);
      setUsage(today);
      setExtras(kept);
      const text = (value: number) => (value ? String(value) : "");
      setDraft({
        runs_per_day: text(today.limits.runs_per_day),
        tokens_per_day: text(today.limits.tokens_per_day),
        cost_per_day: text(today.limits.cost_per_day),
        at_once: text(today.limits.at_once),
      });
    } catch {
      // 老版本的后台没有这些，整块不显示。
    }
  }, [more]);
  useEffect(() => {
    const first = window.setTimeout(() => void load(), 0);
    return () => window.clearTimeout(first);
  }, [load]);
  if (!usage || !extras) return null;

  const number = (value: number) => value.toLocaleString(dateLocale());
  const value = (text: string) => Math.max(0, Math.floor(Number(text) || 0));
  async function save(patch: Parameters<RuntimeMore["saveExtras"]>[0], message: string) {
    try {
      await more.saveExtras(patch);
      notify(message);
    } catch (error) {
      notify(t("没有保存：{error}", { error: explainRuntime(error instanceof Error ? error.message : String(error)) }));
    }
    await load();
  }
  const fields: [keyof RunLimits, string][] = [
    ["runs_per_day", t("一天最多运行几次")],
    ["tokens_per_day", t("一天最多用多少 token")],
    ["cost_per_day", t("一天最多花多少美元")],
    ["at_once", t("自动任务最多同时跑几个")],
  ];
  return (
    <section className="settings-group run-limits" id="settings-limits" aria-label={t("每天的上限")}>
      <div>
        <span>{t("上限")}</span>
        <h2>
          {t("今天运行了 {runs} 次，用了 {tokens} 个 token", { runs: usage.today.runs, tokens: number(usage.today.tokens) })}
        </h2>
      </div>
      <form
        className="run-limits-form"
        onSubmit={(event) => {
          event.preventDefault();
          void save(
            {
              limits: {
                runs_per_day: value(draft.runs_per_day),
                tokens_per_day: value(draft.tokens_per_day),
                cost_per_day: Math.max(0, Number(draft.cost_per_day) || 0),
                at_once: value(draft.at_once),
              },
            },
            t("上限已保存"),
          );
        }}
      >
        {fields.map(([key, label]) => (
          <label key={key}>
            <span>{label}</span>
            <input
              type="number"
              min={0}
              step={key === "cost_per_day" ? "any" : 1}
              value={draft[key]}
              placeholder={t("不限")}
              onChange={(event) => setDraft((now) => ({ ...now, [key]: event.target.value }))}
            />
          </label>
        ))}
        <button type="submit">{t("保存")}</button>
      </form>
      <p className="skills-intro">
        {t("到了上限，自动任务等到第二天，期间的变化不会丢；你自己发起的会告诉你原因，不会悄悄接着用。token 按智能体每次运行结束时报的算，所以正在跑的那次可能会超一点。")}
      </p>
      <p className="skills-intro">
        {t("花费按智能体自己报的算：Claude Code 报的是按 API 价折算的估计，用订阅的不会真的扣这笔钱；Codex 等不报花费的，只受次数和 token 的上限管。")}
        {usage.today.cost > 0 && ` ${t("今天报了 {cost}。", { cost: dollars(usage.today.cost) })}`}
        {usage.today.cost_unknown > 0 && ` ${t("今天有 {count} 次没报花费。", { count: usage.today.cost_unknown })}`}
      </p>
      <label className="setting-row">
        <span>
          <strong>{t("用不了时换谁")}</strong>
          <small>
            {t("智能体没登录、额度用完或服务过载时，同一个任务自动换这个接着做。它看不到前一个的对话，只拿到一份摘要和文件夹里的文件。")}
          </small>
        </span>
        <select
          aria-label={t("用不了时换谁")}
          value={extras.fallback_agent}
          onChange={(event) => void save({ fallback_agent: event.target.value }, t("已保存"))}
        >
          <option value="">{t("不换，告诉我就行")}</option>
          {agents
            .filter((agent) => agent.installed && agent.hosted && (agent.governed || extras.accepted_agents.includes(agent.id)))
            .map((agent) => (
              <option key={agent.id} value={agent.id}>
                {agent.name}
              </option>
            ))}
        </select>
      </label>
    </section>
  );
}
