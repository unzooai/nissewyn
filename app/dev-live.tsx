"use client";

import { ChevronDown, ChevronRight, HandGrab, SquareTerminal } from "lucide-react";
import { createContext, useContext, useEffect, useMemo, useRef, useState } from "react";
import { Question } from "./conversations";
import { TerminalView, type ComputerPanelProps } from "./computer-panel";
import { t } from "./i18n";
import { activityLine } from "./lib/conversation";
import { devErrorText, lasted, logLines, nowText, onlyBad, type DevItem, type DevLive } from "./lib/dev-work";
import type { ApprovalDecision, RuntimeTaskPort } from "./lib/provider";

export type LivePort = Pick<RuntimeTaskPort, "devPost" | "terminalScreen" | "terminalInput">;
type TakeOver = ComputerPanelProps["onOpenTerminal"];
/** 就地回答智能体问的事；答完重新读一次。 */
export const Decide = createContext<(sessionId: string, requestId: string, decision: ApprovalDecision) => Promise<void>>(async () => undefined);

/** 一段输出：出错的行标出来，打开时停在第一处；也可以只看出错的。 */
export function LogView({ text, live = false, label }: { text: string; live?: boolean; label: string }) {
  const box = useRef<HTMLPreElement>(null);
  const [only, setOnly] = useState(false);
  const lines = useMemo(() => logLines(text), [text]);
  const bad = lines.filter((line) => line.bad).length;
  const shown = only && bad > 0 ? onlyBad(lines) : lines;

  // 在跑的跟着最新一行走，除非人往上翻了；跑完的停在第一处出错。
  const follow = useRef(true);
  useEffect(() => {
    const pre = box.current;
    if (!pre) return;
    if (live) {
      if (follow.current) pre.scrollTop = pre.scrollHeight;
      return;
    }
    // pre 自己就是定位的参照（见样式），offsetTop 从它的顶上算起。
    const first = pre.querySelector<HTMLElement>(".is-bad");
    pre.scrollTop = first ? Math.max(0, first.offsetTop - 60) : pre.scrollHeight;
  }, [shown, live]);

  return (
    <div className="dev-log">
      <pre
        ref={box}
        tabIndex={0}
        aria-label={label}
        onScroll={(event) => {
          const pre = event.currentTarget;
          follow.current = pre.scrollHeight - pre.scrollTop - pre.clientHeight < 24;
        }}
      >
        {shown.map((line, index) => (
          <span key={index} className={line.bad ? "is-bad" : undefined}>
            {line.text}
          </span>
        ))}
      </pre>
      {bad > 0 ? (
        <label className="dev-log-only">
          <input type="checkbox" checked={only} onChange={(event) => setOnly(event.target.checked)} />
          {t("只看出错的（{count} 行）", { count: bad })}
        </label>
      ) : null}
    </div>
  );
}

/** 正在做的一项：一句话说到哪了，要看再展开现场。 */
export function LiveWork({
  item,
  runtime,
  onOpenTerminal,
}: {
  item: DevItem;
  runtime: LivePort;
  onOpenTerminal: TakeOver;
}) {
  const [open, setOpen] = useState(false);
  const [clock, setClock] = useState<number | null>(null);
  const started = item.now?.stage?.started_at;
  const decide = useContext(Decide);
  useEffect(() => {
    if (!started) return;
    const tick = () => setClock(Date.now());
    const first = window.setTimeout(tick, 0);
    const timer = window.setInterval(tick, 1000);
    return () => {
      window.clearTimeout(first);
      window.clearInterval(timer);
    };
  }, [started]);
  if (item.status !== "working" && item.status !== "checking") return null;
  const since = started && clock ? lasted(clock - Date.parse(started)) : "";
  return (
    <div className="dev-live">
      {(item.asks ?? []).map((ask) => (
        <Question key={`${ask.session_id}:${ask.request_id}`} item={ask} onDecide={(decision) => decide(ask.session_id, ask.request_id ?? "", decision)} />
      ))}
      <button type="button" className="dev-live-line" aria-expanded={open} onClick={() => setOpen(!open)}>
        {open ? <ChevronDown size={14} aria-hidden="true" /> : <ChevronRight size={14} aria-hidden="true" />}
        <i className="plugins-dot is-running" />
        <span>{nowText(item)}</span>
        {since ? <time>{since}</time> : null}
        <em>{open ? t("收起现场") : t("看现场")}</em>
      </button>
      {open ? <Scene item={item} runtime={runtime} onOpenTerminal={onOpenTerminal} /> : null}
    </div>
  );
}

function Scene({ item, runtime, onOpenTerminal }: Parameters<typeof LiveWork>[0]) {
  const [seen, setSeen] = useState<DevLive | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [picked, setPicked] = useState<string | null>(null);
  const [taken, setTaken] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    let timer: number | undefined;
    const read = async () => {
      if (document.visibilityState === "visible") {
        try {
          const got = (await runtime.devPost("live", { id: item.id })) as unknown as DevLive;
          if (!alive) return;
          setSeen(got);
          setError(null);
        } catch (failure) {
          if (alive) setError(devErrorText(failure));
        }
      }
      if (alive) timer = window.setTimeout(() => void read(), 1200);
    };
    void read();
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [runtime, item.id]);

  if (!seen) return <p className="plugins-hint dev-live-body">{error ?? t("正在读取…")}</p>;
  const { stage, failed, agent } = seen;
  const terminals = agent.running ? agent.terminals : [];
  const terminal = picked && terminals.includes(picked) ? picked : terminals.at(-1);
  const byCommand = stage && stage.what !== "review";
  return (
    <div className="dev-live-body">
      {error ? <p className="dev-item-why is-bad">{error}</p> : null}
      {stage?.command ? <code className="dev-live-command">$ {stage.command}</code> : null}
      {byCommand ? (
        seen.text ? (
          <LogView text={seen.text} live label={t("它现在的输出")} />
        ) : (
          <p className="plugins-hint">{t("还没有输出。")}</p>
        )
      ) : (
        <>
          {agent.activity.length > 0 ? (
            <ol className="dev-live-steps" aria-label={t("刚做的几件事")}>
              {agent.activity.slice(-5).map((did, index) => (
                <li key={`${did.call_id ?? ""}${index}`} className={did.ok === false || did.decision === "deny" ? "is-bad" : undefined}>
                  {activityLine(did)}
                </li>
              ))}
            </ol>
          ) : (
            <p className="plugins-hint">{stage?.what === "review" ? t("它只看改动，不动文件，也不用终端。") : t("它正在想，还没动手。")}</p>
          )}
          {terminal ? (
            <>
              {terminals.length > 1 ? (
                <nav className="computer-tabs" aria-label={t("它用过的终端")}>
                  {terminals.map((id, index) => (
                    <button key={id} type="button" className={id === terminal ? "active" : ""} onClick={() => setPicked(id)}>
                      <SquareTerminal size={13} aria-hidden="true" />
                      {t("终端 {n}", { n: index + 1 })}
                    </button>
                  ))}
                </nav>
              ) : null}
              <TerminalView
                key={terminal}
                id={terminal}
                live
                readOnly={taken !== terminal}
                loadScreen={(id, from) => runtime.terminalScreen(id, from)}
                sendKeys={(id, keys) => runtime.terminalInput(id, keys)}
                onOpenTerminal={onOpenTerminal}
              />
            </>
          ) : null}
        </>
      )}
      {failed && !byCommand ? (
        <details className="dev-live-failed">
          <summary>{t("上一次没通过：{command}", { command: failed.command })}</summary>
          <LogView text={failed.text} label={t("没通过时的输出")} />
        </details>
      ) : null}
      {terminal && !byCommand ? (
        <div className="dev-row">
          <button type="button" className="dev-button" onClick={() => setTaken(taken === terminal ? null : terminal)}>
            <HandGrab size={13} aria-hidden="true" />
            {taken === terminal ? t("交还给它") : t("接手输入")}
          </button>
          {taken !== terminal ? <span className="plugins-hint">{t("现在只能看。接手后，你按的键会直接进它的终端。")}</span> : null}
        </div>
      ) : null}
    </div>
  );
}
