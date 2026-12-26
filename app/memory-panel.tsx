"use client";

import { Brain, Eye, Lock, Pencil, Trash2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { dateLocale, t } from "./i18n";
import { explainRuntime, type Memory, type RuntimeMore, type Space } from "./lib/runtime-more";

type Draft = { id?: string; text: string; scope: string; private: boolean; until: string };
const empty: Draft = { text: "", scope: "all", private: false, until: "" };

/** 设置 › 记忆：智能体每次都会知道的事。只有你能加、能改、能忘。 */
export function MemoryPanel({
  more,
  tasks,
  notify,
}: {
  more: RuntimeMore;
  tasks: { id: string; title: string }[];
  notify: (message: string) => void;
}) {
  const [entries, setEntries] = useState<Memory[] | null>(null);
  const [spaces, setSpaces] = useState<Space[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [draft, setDraft] = useState<Draft>(empty);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      const [known, places] = await Promise.all([more.memories(), more.spaces()]);
      setEntries(known);
      setSpaces(places);
      setError(null);
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    }
  }, [more]);
  useEffect(() => {
    const first = window.setTimeout(() => void load(), 0);
    return () => window.clearTimeout(first);
  }, [load]);

  async function act(what: () => Promise<Memory[]>, message?: string): Promise<Memory[] | null> {
    setBusy(true);
    try {
      const next = await what();
      setEntries(next);
      if (message) notify(message);
      return next;
    } catch (failure) {
      notify(t("没有做成：{error}", { error: explainRuntime(failure instanceof Error ? failure.message : String(failure)) }));
      return null;
    } finally {
      setBusy(false);
    }
  }
  function scopeName(scope: string): string {
    if (scope === "all") return t("所有任务");
    if (scope.startsWith("space:")) return t("工作区：{name}", { name: spaces.find((s) => `space:${s.id}` === scope)?.name ?? "?" });
    return t("任务：{name}", { name: tasks.find((task) => `task:${task.id}` === scope)?.title ?? "?" });
  }

  return (
    <section className="settings-group clients-group" id="settings-memory" aria-label={t("记忆")}>
      <div className="skills-heading">
        <span>{t("记忆")}</span>
        <h2>{t("每次都会告诉智能体的事")}</h2>
      </div>
      <p className="skills-intro">
        {t("比如你的习惯、常用的格式、项目的规矩。只有你能加：智能体可以提议，你点头才记，网页和邮件里的话进不来。每次运行用了哪几条，都写在记录里。")}
      </p>
      {error ? (
        <p className="skills-empty">{t("读不到记忆：{error}", { error })}</p>
      ) : !entries ? (
        <p className="skills-empty">{t("正在读取…")}</p>
      ) : entries.length === 0 ? (
        <p className="skills-empty">{t("还没有记住什么。")}</p>
      ) : (
        <ul className="clients-list">
          {entries.map((entry) => (
            <li key={entry.id}>
              {entry.private ? <Lock size={15} aria-hidden="true" /> : <Brain size={15} aria-hidden="true" />}
              <span>
                <strong>{entry.text || t("（私密，没有显示）")}</strong>
                <small>
                  {scopeName(entry.scope)}
                  {" · "}
                  {entry.used_at
                    ? t("用过 {count} 次，最近 {at}", { count: entry.uses, at: new Date(entry.used_at).toLocaleDateString(dateLocale()) })
                    : t("还没用过")}
                  {entry.until ? ` · ${t("到 {date} 为止", { date: entry.until })}` : ""}
                </small>
              </span>
              {entry.private && !entry.text && (
                <button type="button" disabled={busy} onClick={() => void act(() => more.memories(entry.id))} aria-label={t("显示")} title={t("显示")}>
                  <Eye size={14} aria-hidden="true" />
                </button>
              )}
              <button
                type="button"
                disabled={busy}
                aria-label={t("修改")}
                title={t("修改")}
                onClick={async () => {
                  const shown = entry.private && !entry.text ? await act(() => more.memories(entry.id)) : null;
                  setDraft({
                    id: entry.id,
                    text: shown?.find((item) => item.id === entry.id)?.text ?? entry.text,
                    scope: entry.scope,
                    private: entry.private,
                    until: entry.until ?? "",
                  });
                }}
              >
                <Pencil size={14} aria-hidden="true" />
              </button>
              <button
                type="button"
                disabled={busy}
                onClick={() => void act(() => more.forget(entry.id), t("已忘掉"))}
                aria-label={t("忘掉")}
                title={t("忘掉")}
              >
                <Trash2 size={14} aria-hidden="true" />
              </button>
            </li>
          ))}
        </ul>
      )}
      <form
        className="memory-form"
        onSubmit={async (event) => {
          event.preventDefault();
          if (!draft.text.trim()) return;
          const saved = await act(() => more.remember({ ...draft, until: draft.until || null }), t("已记住"));
          if (saved) setDraft(empty);
        }}
      >
        <textarea
          value={draft.text}
          rows={2}
          maxLength={1000}
          placeholder={t("比如：报告都用 Word，标题写中文")}
          aria-label={t("要记住的事")}
          onChange={(event) => setDraft((now) => ({ ...now, text: event.target.value }))}
        />
        <div>
          <select aria-label={t("用在哪里")} value={draft.scope} onChange={(event) => setDraft((now) => ({ ...now, scope: event.target.value }))}>
            <option value="all">{t("所有任务")}</option>
            {spaces.map((space) => (
              <option key={space.id} value={`space:${space.id}`}>
                {t("工作区：{name}", { name: space.name })}
              </option>
            ))}
            {tasks.slice(0, 50).map((task) => (
              <option key={task.id} value={`task:${task.id}`}>
                {t("任务：{name}", { name: task.title })}
              </option>
            ))}
          </select>
          <label>
            {t("到期")}
            <input type="date" value={draft.until} onChange={(event) => setDraft((now) => ({ ...now, until: event.target.value }))} />
          </label>
          <label>
            <input
              type="checkbox"
              checked={draft.private}
              onChange={(event) => setDraft((now) => ({ ...now, private: event.target.checked }))}
            />
            {t("私密：存进系统凭据库")}
          </label>
          <button type="submit" disabled={busy || !draft.text.trim()}>
            {draft.id ? t("保存") : t("记住")}
          </button>
          {draft.id && (
            <button type="button" onClick={() => setDraft(empty)}>
              {t("取消")}
            </button>
          )}
        </div>
      </form>
    </section>
  );
}
