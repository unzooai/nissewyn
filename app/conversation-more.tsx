"use client";

import { Brain, Clock3, GitBranch, Octagon, Play, Quote, SquareMousePointer, X } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { dateLocale, t } from "./i18n";
import {
  describeAttached,
  explainRuntime,
  type Attached,
  type OwnCopy,
  type RuntimeMore,
  type SkippedChange,
  type UsageToday,
  type WaitingMessage,
} from "./lib/runtime-more";

const messageOf = (error: unknown) => explainRuntime(error instanceof Error ? error.message : String(error));

/** 跟着这句话一起交给它的：网页上选的一块、引用的一段。 */
export function AttachedChips({ items, onRemove }: { items: Attached[]; onRemove?: (index: number) => void }) {
  if (!items.length) return null;
  return (
    <ul className="conversation-attached" aria-label={t("一起交给它的")}>
      {items.map((item, index) => (
        <li key={index} title={item.kind === "element" ? `${item.url}\n${item.text}` : item.text}>
          {item.kind === "element" ? <SquareMousePointer size={13} aria-hidden="true" /> : <Quote size={13} aria-hidden="true" />}
          <span>{describeAttached(item)}</span>
          {onRemove && (
            <button type="button" onClick={() => onRemove(index)} aria-label={t("去掉")} title={t("去掉")}>
              <X size={12} aria-hidden="true" />
            </button>
          )}
        </li>
      ))}
    </ul>
  );
}

/** 等这一轮做完再说的话。 */
export function QueuedMessages({
  items,
  taskId,
  more,
  onChanged,
}: {
  items: WaitingMessage[];
  taskId: string;
  more: RuntimeMore;
  onChanged: () => void;
}) {
  const [error, setError] = useState<string | null>(null);
  if (!items.length) return null;
  return (
    <div className="conversation-queued" aria-label={t("排队的话")}>
      {items.map((item) => (
        <div key={item.id}>
          <Clock3 size={13} aria-hidden="true" />
          <span>
            {item.prompt}
            <small>{t("这一轮做完就发")}</small>
          </span>
          <button
            type="button"
            aria-label={t("不发了")}
            title={t("不发了")}
            onClick={() => void more.unqueue(taskId, item.id).then(onChanged, (failure: unknown) => setError(messageOf(failure)))}
          >
            <X size={13} aria-hidden="true" />
          </button>
        </div>
      ))}
      {error && <p className="conversation-error">{error}</p>}
    </div>
  );
}

/** 智能体想记住的事。你点头才记。 */
export function ProposedMemories({ items, taskId, more }: { items: string[]; taskId: string; more: RuntimeMore }) {
  const [settled, setSettled] = useState<Record<number, "kept" | "no">>({});
  const [error, setError] = useState<string | null>(null);
  // 之前点过记住的，回来再看就不再问。
  useEffect(() => {
    let alive = true;
    void more.memories().then(
      (known) => {
        if (!alive) return;
        const texts = new Set(known.map((entry) => entry.text));
        setSettled((now) => ({ ...Object.fromEntries(items.flatMap((text, i) => (texts.has(text) ? [[i, "kept"]] : []))), ...now }));
      },
      () => undefined,
    );
    return () => {
      alive = false;
    };
  }, [items, more]);

  function keep(index: number, scope: string) {
    more.remember({ text: items[index], scope }).then(
      () => setSettled((now) => ({ ...now, [index]: "kept" })),
      (failure: unknown) => setError(messageOf(failure)),
    );
  }
  return (
    <>
      {items.map((text, index) =>
        settled[index] === "no" ? null : (
          <div key={text} className="conversation-remember" role="group" aria-label={t("要记住吗")}>
            <Brain size={15} aria-hidden="true" />
            <span>
              {text}
              <small>{settled[index] === "kept" ? t("已记住，可以在 设置 › 能力 › 记忆 里改或忘掉") : t("它想记住这件事，以后的任务都会知道")}</small>
            </span>
            {!settled[index] && (
              <>
                <button type="button" className="primary" onClick={() => keep(index, "all")}>
                  {t("记住")}
                </button>
                <button type="button" onClick={() => keep(index, `task:${taskId}`)}>
                  {t("只在这个任务里")}
                </button>
                <button type="button" onClick={() => setSettled((now) => ({ ...now, [index]: "no" }))}>
                  {t("不用")}
                </button>
              </>
            )}
          </div>
        ),
      )}
      {error && <p className="conversation-error">{error}</p>}
    </>
  );
}

/** 这个任务在自己的副本里改代码：改了什么，要不要合回去。 */
export function OwnCopyBar({ taskId, running, more, version }: { taskId: string; running: boolean; more: RuntimeMore; version: string }) {
  const [copy, setCopy] = useState<OwnCopy | null>(null);
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  useEffect(() => {
    if (running) return;
    let alive = true;
    more.copy(taskId).then(
      (next) => alive && setCopy(next),
      () => undefined,
    );
    return () => {
      alive = false;
    };
  }, [taskId, running, more, version]);
  if (!copy || copy.gone) return null;
  return (
    <div className="conversation-copy">
      <GitBranch size={14} aria-hidden="true" />
      <span title={(copy.names ?? []).join("\n")}>
        {copy.files ? t("在自己的副本里改了 {count} 个文件", { count: copy.files }) : t("在自己的副本里工作，还没有改动")}
        <small>
          {copy.branch} → {copy.repo}
        </small>
        {note && <small role="status">{note}</small>}
      </span>
      {Boolean(copy.files) && (
        <button
          type="button"
          disabled={busy || running}
          onClick={() => {
            setBusy(true);
            setNote(null);
            more
              .copy(taskId, true)
              .then(
                (next) => {
                  setCopy(next);
                  setNote(t("已合进你的项目文件夹"));
                },
                (failure: unknown) => setNote(t("没有合并：{message}", { message: messageOf(failure) })),
              )
              .finally(() => setBusy(false));
          }}
        >
          {t("合进我的项目")}
        </button>
      )}
    </div>
  );
}

/** 先看了一眼、觉得跟任务无关所以没有运行的变化。 */
export function SkippedChanges({ items, taskId, more }: { items: SkippedChange[]; taskId: string; more: RuntimeMore }) {
  const [error, setError] = useState<string | null>(null);
  const [open, setOpen] = useState(false);
  if (!items.length) return null;
  return (
    <div className="conversation-skipped">
      <button type="button" className="conversation-folded" aria-expanded={open} onClick={() => setOpen(!open)}>
        {t("有 {count} 次变化先看过，跟这个任务无关，没有运行", { count: items.length })}
      </button>
      {open &&
        [...items].reverse().map((item) => (
          <div key={item.at}>
            <span title={item.what}>
              {item.why || t("跟任务无关")}
              <small>{new Date(item.at).toLocaleString(dateLocale())}</small>
            </span>
            <button type="button" onClick={() => void more.runSkipped(taskId, item.at).catch((failure: unknown) => setError(messageOf(failure)))}>
              <Play size={12} aria-hidden="true" />
              {t("还是运行")}
            </button>
          </div>
        ))}
      {error && <p className="conversation-error">{error}</p>}
    </div>
  );
}

/** 全部停下，和停下之后怎么恢复；今天的上限到了也在这里说。 */
export function StopEverything({ more, busy, onChanged }: { more: RuntimeMore; busy: boolean; onChanged?: () => void }) {
  const [usage, setUsage] = useState<UsageToday | null>(null);
  const [sure, setSure] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const load = useCallback(() => {
    more.usageToday().then(setUsage, () => undefined);
  }, [more]);
  useEffect(() => {
    const first = window.setTimeout(load, 0);
    const timer = window.setInterval(load, 15_000);
    return () => {
      window.clearTimeout(first);
      window.clearInterval(timer);
    };
  }, [load]);
  useEffect(() => {
    if (!sure) return;
    const timer = window.setTimeout(() => setSure(false), 5000);
    return () => window.clearTimeout(timer);
  }, [sure]);

  function set(resume: boolean) {
    setSure(false);
    setError(null);
    more.stopAll(resume).then(
      () => {
        load();
        onChanged?.();
      },
      (failure: unknown) => setError(messageOf(failure)),
    );
  }
  return (
    <div className="stop-everything">
      {usage?.held ? (
        <p role="status">
          {t("已全部停下，不会再自动开始任何任务。")}
          <button type="button" onClick={() => set(true)}>
            {t("恢复")}
          </button>
        </p>
      ) : (
        <>
          {usage?.reached && (
            <p role="status">
              {usage.reached === "runs"
                ? t("今天的运行次数到上限了，自动任务明天再继续。")
                : usage.reached === "cost"
                  ? t("今天的花费到上限了，自动任务明天再继续。")
                  : t("今天的 token 用量到上限了，自动任务明天再继续。")}
            </p>
          )}
          {busy && (
            <button type="button" className={sure ? "is-sure" : ""} onClick={() => (sure ? set(false) : setSure(true))}>
              <Octagon size={13} aria-hidden="true" />
              {sure ? t("再按一次，全部停下") : t("全部停下")}
            </button>
          )}
        </>
      )}
      {error && <p className="conversation-error">{error}</p>}
    </div>
  );
}
