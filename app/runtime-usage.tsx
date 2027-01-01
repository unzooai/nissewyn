"use client";

import { Gauge, ShieldCheck } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { dateLocale, t } from "./i18n";
import { dollars, type UsageRow, type UsageSummary } from "./lib/runtime-tasks";
import type { RuntimeTaskPort } from "./lib/provider";

const USAGE_PRESETS: { label: () => string; tokens: number }[] = [
  { label: () => t("省钱（200万/天）"), tokens: 2_000_000 },
  { label: () => t("均衡（1000万/天）"), tokens: 10_000_000 },
  { label: () => t("重度（3000万/天）"), tokens: 30_000_000 },
];

/** 每日用量保护开关：在「设置 › 用量」和「软件开发 › 所有项目」共用同一套限额。 */
export function UsageProtectionControl({
  limit,
  todayTokens,
  busy = false,
  onSave,
}: {
  limit: number;
  todayTokens?: number;
  busy?: boolean;
  onSave: (tokensPerDay: number) => Promise<void> | void;
}) {
  const [draft, setDraft] = useState(String(limit || ""));
  useEffect(() => {
    setDraft(limit > 0 ? String(limit) : "");
  }, [limit]);

  const enabled = limit > 0;
  const used = todayTokens ?? 0;
  const over = enabled && used >= limit;

  return (
    <div className="plugins-card" style={{ marginTop: 12 }}>
      <div className="dev-row" style={{ justifyContent: "space-between", alignItems: "center" }}>
        <strong>
          <ShieldCheck size={15} aria-hidden="true" style={{ verticalAlign: "-2px", marginRight: 6 }} />
          {t("每日用量保护开关")}
        </strong>
        <label className="dev-inline">
          <input
            type="checkbox"
            checked={enabled}
            disabled={busy}
            onChange={(e) => {
              const next = e.target.checked ? (Number(draft) > 0 ? Number(draft) : 10_000_000) : 0;
              void onSave(next);
            }}
          />
          <span>{enabled ? t("已开启（超限自动暂停自动轮次）") : t("已关闭（不限制）")}</span>
        </label>
      </div>
      <p className="plugins-hint">
        {enabled
          ? over
            ? t("今日已用 {used} / 上限 {limit} token，已触发保护并暂停新的自动任务。", {
                used: used.toLocaleString(dateLocale()),
                limit: limit.toLocaleString(dateLocale()),
              })
            : t("今日已用 {used} / 上限 {limit} token；到达上限后自动暂停当天的新自动任务，次日自动恢复。", {
                used: used.toLocaleString(dateLocale()),
                limit: limit.toLocaleString(dateLocale()),
              })
          : t("当前不限每日 token 用量；开启后可一键选档位或填自定义上限。")}
      </p>
      <div className="dev-row">
        <button
          type="button"
          className={`dev-button${!enabled ? " is-primary" : ""}`}
          disabled={busy}
          onClick={() => void onSave(0)}
        >
          {t("不限")}
        </button>
        {USAGE_PRESETS.map((preset) => (
          <button
            key={preset.tokens}
            type="button"
            className={`dev-button${limit === preset.tokens ? " is-primary" : ""}`}
            disabled={busy}
            onClick={() => void onSave(preset.tokens)}
          >
            {preset.label()}
          </button>
        ))}
      </div>
      <div className="dev-row" style={{ marginTop: 8 }}>
        <input
          type="number"
          min={0}
          step={500000}
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          placeholder={t("自定义每日 token 上限（0 为不限）")}
          aria-label={t("所有项目一天最多用多少 token（空着不限）")}
        />
        <button
          type="button"
          className="dev-button"
          disabled={busy}
          onClick={() => void onSave(Math.max(0, Math.floor(Number(draft) || 0)))}
        >
          {t("保存上限")}
        </button>
      </div>
    </div>
  );
}

/**
 * 设置 › 用量（装好的产品）：本月智能体实际报的 token 用量 + 每日用量保护开关。
 *
 * 演示版的“额度、预算、点数”是估出来的，单机版没有计费，也不该假装有；
 * 这里只列真的数字：每次运行结束时智能体自己报的输入、输出 token。
 * 花费也只列智能体自己报的，这里不折算。
 */
export function RuntimeUsagePanel({
  summary,
  devPort,
  notify,
}: {
  summary: UsageSummary | null;
  devPort?: Pick<RuntimeTaskPort, "dev" | "devPost">;
  notify?: (message: string) => void;
}) {
  const [limit, setLimit] = useState<number>(0);
  const [todayTokens, setTodayTokens] = useState<number>(0);
  const [saving, setSaving] = useState(false);

  const loadLimit = useCallback(async () => {
    if (!devPort) return;
    try {
      const board = await devPort.dev();
      setLimit(board.tokens_per_day ?? 0);
      setTodayTokens(board.digest?.tokens ?? 0);
    } catch {
      // ignore if dev backend is still starting
    }
  }, [devPort]);

  useEffect(() => {
    void loadLimit();
  }, [loadLimit]);

  const saveLimit = async (tokensPerDay: number) => {
    if (!devPort) return;
    setSaving(true);
    try {
      await devPort.devPost("limits", { tokens_per_day: tokensPerDay });
      setLimit(tokensPerDay);
      notify?.(
        tokensPerDay > 0
          ? t("已开启每日用量保护：每天上限 {limit} token", { limit: tokensPerDay.toLocaleString(dateLocale()) })
          : t("已关闭每日用量保护（不限制）"),
      );
    } finally {
      setSaving(false);
    }
  };

  const number = (value: number) => value.toLocaleString(dateLocale());
  const since = summary
    ? new Date(summary.since).toLocaleDateString(dateLocale(), { month: "long", day: "numeric" })
    : "";
  return (
    <section className="settings-group runtime-usage" id="settings-usage">
      <div>
        <span>{t("用量")}</span>
        <h2>
          {!summary
            ? t("正在读取用量…")
            : summary.runs === 0
              ? t("本月还没有运行")
              : t("本月 {runs} 次运行，共 {tokens} 个 token", {
                  runs: summary.runs,
                  tokens: number(summary.input + summary.output),
                })}
        </h2>
      </div>

      {summary && summary.runs > 0 && (
        <>
          <div className="runtime-usage-totals" aria-label={t("本月合计")}>
            <span>
              <small>{t("输入")}</small>
              <strong>{number(summary.input)}</strong>
            </span>
            <span>
              <small>{t("输出")}</small>
              <strong>{number(summary.output)}</strong>
            </span>
            <span>
              {/* Claude 把读缓存单独报，Codex 算在输入里：不说"其中"。 */}
              <small>{t("缓存输入")}</small>
              <strong>{number(summary.cached)}</strong>
            </span>
            {summary.cost > 0 && (
              <span>
                <small>{t("智能体报的花费")}</small>
                <strong>{dollars(summary.cost)}</strong>
                {summary.unpriced > 0 && <small>{t("另有 {count} 次没报", { count: summary.unpriced })}</small>}
              </span>
            )}
          </div>
          <UsageTable title={t("按智能体")} rows={summary.byAgent} number={number} />
          <UsageTable title={t("用得最多的任务")} rows={summary.byTask} number={number} />
        </>
      )}

      {devPort ? (
        <UsageProtectionControl limit={limit} todayTokens={todayTokens} busy={saving} onSave={saveLimit} />
      ) : null}

      <p className="runtime-usage-note">
        <Gauge size={14} aria-hidden="true" />
        {t("自 {since} 起，按智能体每次运行结束时自己报的数字统计；费用以各家账户为准。每个任务只计最近 20 次运行。", {
          since,
        })}
      </p>
    </section>
  );
}

function UsageTable({ title, rows, number }: { title: string; rows: UsageRow[]; number: (value: number) => string }) {
  if (rows.length === 0) return null;
  return (
    <div className="runtime-usage-table">
      <table>
        <caption>{title}</caption>
        <thead>
          <tr>
            <th scope="col">{title}</th>
            <th scope="col">{t("运行")}</th>
            <th scope="col">{t("输入")}</th>
            <th scope="col">{t("输出")}</th>
            <th scope="col">{t("花费")}</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={row.key}>
              <th scope="row">{row.label}</th>
              <td>{number(row.runs)}</td>
              <td>{number(row.input)}</td>
              <td>{number(row.output)}</td>
              <td>{row.cost > 0 ? dollars(row.cost) : "—"}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
