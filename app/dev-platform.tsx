"use client";

import { ExternalLink, FileText, HeartPulse, Pause, Play, RefreshCw, Target } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { locale, t } from "./i18n";
import {
  agentName,
  agentText,
  checkName,
  eventText,
  linesOf,
  pairsOf,
  partName,
  partState,
  releaseText,
  sizeText,
  sortChecks,
  waitsText,
  type DevAgent,
  type DevCheck,
  type DevGrowth,
  type DevProfile,
  type DevPullReview,
} from "./lib/dev-platform";
import { devErrorText, devNoteText, needsYou, type DevBoard, type DevItem, type DevProject } from "./lib/dev-work";
import { MarkdownView } from "./markdown-view";
import type { RuntimeTaskPort } from "./lib/provider";

type Port = Pick<RuntimeTaskPort, "devPost">;
type Act = (what: () => Promise<unknown>, done?: string) => Promise<boolean>;
type Common = { runtime: Port; busy: boolean; act: Act };

function day(at: string | null | undefined): string {
  const time = at ? Date.parse(at) : NaN;
  if (Number.isNaN(time)) return "";
  return new Date(time).toLocaleString(locale(), { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" });
}

/** 向运行时要一样东西；要不到就说为什么。 */
function useAsked<T>(ask: () => Promise<unknown>, again: string): { got: T | null; failed: string; refresh: () => Promise<void> } {
  const [got, setGot] = useState<T | null>(null);
  const [failed, setFailed] = useState("");
  const refresh = useCallback(async () => {
    try {
      setGot((await ask()) as T);
      setFailed("");
    } catch (failure) {
      setFailed(devErrorText(failure));
    }
    // ask 每次渲染都是新的；什么时候重要，由 again 说了算。
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [again]);
  useEffect(() => {
    const first = window.setTimeout(() => void refresh(), 0);
    return () => window.clearTimeout(first);
  }, [refresh]);
  return { got, failed, refresh };
}

// ---- 智能体的下拉 ----------------------------------------------------------

export function AgentPicker({ agents, value, empty, onChange, label }: { agents: DevAgent[]; value: string; empty: string; onChange: (id: string) => void; label?: string }) {
  return (
    <select value={value} onChange={(e) => onChange(e.target.value)} aria-label={label}>
      <option value="">{empty}</option>
      {agents.map((a) => (
        <option key={a.id} value={a.id} disabled={!a.allowed && a.id !== value}>
          {agentText(a)}
        </option>
      ))}
    </select>
  );
}

// ---- 目标 ------------------------------------------------------------------

export function GoalForm({ project, runtime, busy, act }: Common & { project: DevProject }) {
  const [text, setText] = useState("");
  const [open, setOpen] = useState(false);
  if (!open) {
    return (
      <button type="button" className="dev-button dev-cancel" onClick={() => setOpen(true)}>
        <Target size={14} aria-hidden="true" />
        {t("给一个目标，让它自己一步步做完")}
      </button>
    );
  }
  return (
    <form
      className="dev-talk"
      onSubmit={async (event) => {
        event.preventDefault();
        if (await act(() => runtime.devPost("goal", { project: project.id, text }), t("它先看代码、列出步骤，等你同意再动手"))) {
          setText("");
          setOpen(false);
        }
      }}
    >
      <strong>{t("给一个目标，让它自己一步步做完")}</strong>
      <div className="dev-row">
        <textarea
          autoFocus
          rows={2}
          value={text}
          onChange={(e) => setText(e.target.value)}
          placeholder={t("比如：支持深色模式，所有页面都要能看清")}
          aria-label={t("目标")}
        />
        <button type="submit" className="dev-button is-primary" disabled={busy || !text.trim()}>
          <Target size={14} aria-hidden="true" />
          {t("开始")}
        </button>
      </div>
    </form>
  );
}

/** 目标的步骤；等你同意的时候能改。 */
export function GoalSteps({ item, runtime, busy, act, simple = false }: Common & { item: DevItem; simple?: boolean }) {
  const goal = item.goal;
  const [steps, setSteps] = useState<string[] | null>(null);
  if (!goal || goal.steps.length === 0) return null;
  const asking = goal.state === "proposed" && item.status === "held";
  const commands = new Set([...goal.steps.map((step) => step.check), goal.test ?? ""].filter(Boolean)).size;
  // 从零做的：每步只说做成什么样；怎么做、跑什么命令，点开看。
  const folded = simple && !steps;
  const all = (
    <>

      <ol className="dev-points">
        {goal.steps.map((step, i) => (
          <li key={i} className={step.done ? "is-met" : ""}>
            {steps ? (
              <input value={steps[i] ?? ""} onChange={(e) => setSteps(steps.map((s, n) => (n === i ? e.target.value : s)))} aria-label={t("第 {n} 步", { n: i + 1 })} />
            ) : (
              <strong>
                {i + 1}. {step.title}
                {goal.state === "going" && i === goal.at && !step.done ? ` · ${t("正在做")}` : ""}
              </strong>
            )}
            <span>{step.what}</span>
            {step.proof ? <span className="plugins-hint">{t("怎么算做完：{proof}", { proof: step.proof })}</span> : null}
            {/* 会在你电脑上跑的命令，同意之前先看到。 */}
            {step.check ? <code>{step.check}</code> : null}
          </li>
        ))}
      </ol>
      {goal.test ? (
        <p className="plugins-hint">
          {t("以后每次改完都会跑这条测试命令：")} <code>{goal.test}</code>
        </p>
      ) : null}
    </>
  );
  return (
    <div className="dev-item-body">
      {goal.summary ? <p className="dev-brief">{goal.summary}</p> : null}
      {folded ? (
        <>
          <ol className="dev-points">
            {goal.steps.map((step, i) => (
              <li key={i} className={step.done ? "is-met" : ""}>
                <strong>
                  {i + 1}. {step.title}
                </strong>
              </li>
            ))}
          </ol>
          <details>
            <summary>{commands > 0 ? t("看细节：每步怎么做，会在你电脑上运行哪 {count} 条检查命令", { count: commands }) : t("看细节：每步怎么做")}</summary>
            {all}
          </details>
        </>
      ) : (
        all
      )}
      {asking ? (
        <div className="dev-row">
          <button
            type="button"
            className="dev-button is-primary"
            disabled={busy}
            onClick={() =>
              void act(
                () =>
                  runtime.devPost("item", {
                    id: item.id,
                    action: "agree",
                    ...(steps ? { steps: goal.steps.map((s, i) => ({ ...s, title: steps[i] ?? "" })).filter((s) => s.title.trim()) } : {}),
                  }),
                t("开始做了，每一步都要检查通过才做下一步"),
              )
            }
          >
            <Play size={13} aria-hidden="true" />
            {t("同意，开始做")}
          </button>
          <button type="button" className="dev-button" onClick={() => setSteps(steps ? null : goal.steps.map((s) => s.title))}>
            {steps ? t("不改了") : simple ? t("改步骤") : t("改步骤（清空的不做）")}
          </button>
          {simple ? null : <span className="plugins-hint">{t("最多让智能体出动 {count} 次", { count: goal.most_rounds })}</span>}
        </div>
      ) : null}
    </div>
  );
}

// ---- 一项的审查和记录 -------------------------------------------------------

export function ItemEvidence({ item, runtime }: { item: DevItem; runtime: Port }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      {item.review ? (
        <details>
          <summary>
            {item.review.fine ? t("{name} 看过，没有大问题", { name: agentName(item.review.by) }) : t("{name} 看出了问题", { name: agentName(item.review.by) })}
          </summary>
          <p className="dev-brief">{item.review.summary}</p>
          <ul className="dev-points">
            {item.review.problems.map((p, i) => (
              <li key={i} className={p.level === "must" ? "" : "is-met"}>
                <code>{p.where}</code>
                <span>{p.what}</span>
              </li>
            ))}
          </ul>
        </details>
      ) : null}
      {(item.tokens ?? 0) > 0 ? <p className="plugins-hint">{t("这一项用了 {tokens} 个 token", { tokens: (item.tokens ?? 0).toLocaleString(locale()) })}</p> : null}
      {item.worktree || item.tokens ? (
        <button type="button" className="link-button" onClick={() => setOpen(!open)}>
          {open ? t("收起经过") : t("看每一步的经过")}
        </button>
      ) : null}
      {open ? <Runs id={item.id} runtime={runtime} stamp={item.updated_at} /> : null}
    </>
  );
}

type Run = { run: number; agent: string; started_at: string; outcome: string; events: { at: string; event: string; detail: { ok?: boolean; text?: string; command?: string; host?: string } }[] };

function Runs({ id, runtime, stamp }: { id: string; runtime: Port; stamp: string }) {
  const { got, failed } = useAsked<{ runs: Run[]; folder: string }>(() => runtime.devPost("runs", { id }), `${id}${stamp}`);
  if (failed) return <p className="dev-item-why is-bad">{failed}</p>;
  if (!got) return <p className="plugins-hint">{t("正在取…")}</p>;
  return (
    <>
      {got.runs.map((run) => (
        <details key={run.run} open={run === got.runs[0]}>
          <summary>
            {t("第 {n} 轮", { n: run.run })} · {agentName(run.agent)} · {day(run.started_at)}
          </summary>
          <ul className="dev-points">
            {run.events.map((e, i) => (
              <li key={i} className={e.detail.ok === false ? "" : "is-met"}>
                <span>
                  {day(e.at)} {eventText(e.event, e.detail.ok)}
                  {e.detail.host ? ` · ${e.detail.host}` : ""}
                </span>
                {e.detail.command ? <code>{e.detail.command}</code> : null}
                {e.detail.text ? (
                  <details>
                    <summary>{t("原文")}</summary>
                    <pre>{e.detail.text}</pre>
                  </details>
                ) : null}
              </li>
            ))}
          </ul>
        </details>
      ))}
      <p className="plugins-hint">{t("记录只在这台电脑上：{path}", { path: got.folder })}</p>
    </>
  );
}

// ---- 体检 ------------------------------------------------------------------

function Checks({ checks, project, runtime, busy, act, onSettings }: Common & { checks: DevCheck[]; project: DevProject; onSettings: () => void }) {
  return (
    <ul className="dev-points">
      {sortChecks(checks).map((c) => (
        <li key={c.id} className={c.state === "ok" || c.state === "exempt" ? "is-met" : ""}>
          <span className="dev-row">
            <strong>
              {c.state === "ok" ? "✓" : c.state === "exempt" ? "–" : c.state === "unknown" ? "?" : "✕"} {checkName(c.id, c.fix)}
            </strong>
            {c.state !== "ok" ? <span className="dev-kind">{c.level === "must" ? t("必须") : t("建议有")}</span> : null}
            {c.state === "unknown" ? <span className="plugins-hint">{t("没法确定")}</span> : null}
            {c.state !== "ok" && c.fix === "settings" ? (
              <button type="button" className="link-button" onClick={onSettings}>
                {t("去设置")}
              </button>
            ) : null}
            {c.state === "failed" && c.fix === "export" ? (
              <button type="button" className="link-button" disabled={busy} onClick={() => void act(() => runtime.devPost("export", { id: project.id }), t("正在准备，做好会开一个草稿 PR"))}>
                {t("帮我补上")}
              </button>
            ) : null}
            {(c.state === "failed" || c.state === "unknown") && c.id !== "secret_files" ? (
              <button
                type="button"
                className="link-button"
                disabled={busy}
                onClick={() => {
                  const why = window.prompt(t("为什么这一条不用管？会记下来。"));
                  if (why?.trim()) void act(() => runtime.devPost("exempt", { id: project.id, check: c.id, why }), t("记下了，下次检查起生效"));
                }}
              >
                {t("不用管")}
              </button>
            ) : null}
            {c.state === "exempt" ? (
              <button type="button" className="link-button" disabled={busy} onClick={() => void act(() => runtime.devPost("exempt", { id: project.id, check: c.id, why: "" }), t("下次检查起恢复"))}>
                {t("恢复检查")}
              </button>
            ) : null}
          </span>
          {c.why ? <span className="plugins-hint">{c.why}</span> : null}
          {c.detail && c.state !== "ok" ? <span className="dev-brief">{c.detail}</span> : null}
        </li>
      ))}
    </ul>
  );
}

export function HealthTab({ project, onSettings, ...common }: Common & { project: DevProject; onSettings: () => void }) {
  const health = project.health;
  return (
    <div className="dev-list">
      <section>
        <h3>
          {t("体检")}
          <button
            type="button"
            className="dev-button"
            disabled={common.busy || project.checking_health || project.preparing}
            onClick={() => void common.act(() => common.runtime.devPost("health", { id: project.id }))}
          >
            <HeartPulse size={14} aria-hidden="true" />
            {project.checking_health ? t("正在检查") : t("重新检查")}
          </button>
        </h3>
        <p className="plugins-hint">
          {t("只看文件和 GitHub，不跑项目里的命令。")} {health?.at ? t("上次：{at}", { at: day(health.at) }) : ""}
        </p>
        {health?.error ? <p className="dev-item-why is-bad">{health.error}</p> : null}
        {health ? <Checks checks={health.checks} project={project} onSettings={onSettings} {...common} /> : <p className="plugins-empty">{t("还没检查过。")}</p>}
      </section>
      {project.serve ? (
        <section>
          <h3>
            {t("开发服务")}
            <button type="button" className="dev-button" disabled={common.busy} onClick={() => void common.act(() => common.runtime.devPost("serve", { id: project.id, on: !project.bench }))}>
              {project.bench ? t("停下") : t("启动")}
            </button>
          </h3>
          <p className="plugins-hint">{project.bench ? t("在「终端」里开着：{command}", { command: project.serve }) : t("会在你的项目文件夹里运行：{command}", { command: project.serve })}</p>
        </section>
      ) : null}
      <Pulls project={project} {...common} />
    </div>
  );
}

function Pulls({ project, runtime, busy, act }: Common & { project: DevProject }) {
  if (project.pulls.length === 0) return null;
  return (
    <section>
      <h3>{t("开着的 PR")}</h3>
      <p className="plugins-hint">{t("外人的 PR 只读改动，不下载也不运行里面的代码。")}</p>
      {project.pulls.map((pull) => {
        const told: DevPullReview | undefined = project.pull_reviews?.[String(pull.number)];
        return <PullCard key={pull.number} project={project} pull={pull} told={told} runtime={runtime} busy={busy} act={act} />;
      })}
    </section>
  );
}

function PullCard({ project, pull, told, runtime, busy, act }: Common & { project: DevProject; pull: DevProject["pulls"][number]; told?: DevPullReview }) {
  const [words, setWords] = useState<string | null>(null);
  return (
    <article className="dev-item">
      <div className="dev-item-head">
        <span className="dev-item-title">
          <a href={pull.url} target="_blank" rel="noreferrer">
            #{pull.number}
          </a>
          <strong>{pull.title}</strong>
          {pull.outside ? <span className="dev-kind is-urgent">{t("外人的")}</span> : null}
        </span>
        <button type="button" className="dev-button" disabled={busy || told?.state === "running"} onClick={() => void act(() => runtime.devPost("pull", { id: project.id, number: pull.number }))}>
          {told?.state === "running" ? t("正在看") : told ? t("再看一遍") : t("帮我审一遍")}
        </button>
      </div>
      {told?.error ? <p className="dev-item-why is-bad">{told.error}</p> : null}
      {told?.holds?.map((hold) => (
        <p key={hold.code} className="dev-item-why">
          {devNoteText(hold)}
        </p>
      ))}
      {told?.verdict ? (
        <div className="dev-item-body">
          <p className="dev-brief">{told.verdict.summary}</p>
          <ul className="dev-points">
            {told.verdict.problems.map((p, i) => (
              <li key={i} className={p.level === "must" ? "" : "is-met"}>
                <code>{p.where}</code>
                <span>{p.what}</span>
              </li>
            ))}
          </ul>
          {told.files !== undefined && told.all_files !== undefined && told.files < told.all_files ? (
            <p className="dev-item-why">{t("改动太多，只看了 {files}/{all} 个文件", { files: told.files, all: told.all_files })}</p>
          ) : null}
          {words === null ? (
            <button
              type="button"
              className="link-button"
              onClick={() => setWords([told.verdict?.summary, ...(told.verdict?.problems ?? []).map((p) => `- \`${p.where}\` ${p.what}`)].filter(Boolean).join("\n"))}
            >
              {t("留言到 GitHub…")}
            </button>
          ) : (
            <form
              onSubmit={async (event) => {
                event.preventDefault();
                if (await act(() => runtime.devPost("pull/comment", { id: project.id, number: pull.number, text: words }), t("留言已发出"))) setWords(null);
              }}
            >
              <textarea rows={6} value={words} onChange={(e) => setWords(e.target.value)} aria-label={t("留言")} />
              <div className="dev-row">
                <button type="submit" className="dev-button is-primary" disabled={busy || !words.trim()}>
                  {t("发出")}
                </button>
                <button type="button" className="dev-button" onClick={() => setWords(null)}>
                  {t("取消")}
                </button>
              </div>
            </form>
          )}
        </div>
      ) : null}
    </article>
  );
}

// ---- 发版 ------------------------------------------------------------------

export function ReleaseTab({ project, onSettings, ...common }: Common & { project: DevProject; onSettings: () => void }) {
  const { runtime, busy, act } = common;
  const release = project.release;
  const [version, setVersion] = useState("");
  const [notes, setNotes] = useState<string | null>(null);
  const send = (action: string, more: Record<string, unknown> = {}, done?: string) => act(() => runtime.devPost("release", { id: project.id, action, ...more }), done);
  const confirmed = (words: string) => window.prompt(words)?.trim() ?? "";
  const over = !release || release.state === "done";

  if (!project.repo) return <p className="plugins-empty">{t("想在 GitHub 上发带版本号的正式版，先把项目放到 GitHub。给别人用不一定要这一步。")}</p>;
  return (
    <div className="dev-list">
      {over ? (
        <section>
          <h3>{t("发一个新版本")}</h3>
          <form
            className="dev-row"
            onSubmit={(event) => {
              event.preventDefault();
              void send("begin", { version: version.trim() });
            }}
          >
            <input value={version} onChange={(e) => setVersion(e.target.value)} placeholder="1.2.3" aria-label={t("版本号")} pattern="\d+\.\d+\.\d+(-[0-9A-Za-z.]+)?" required />
            <button type="submit" className="dev-button is-primary" disabled={busy}>
              {t("准备")}
            </button>
          </form>
          <p className="plugins-hint">{t("先把各处的版本号改好开 PR，再做发版前的检查。打包和公开都要你点头。")}</p>
        </section>
      ) : null}
      {release ? (
        <section>
          <h3>
            {release.version} · {releaseText(release.state)}
            {release.url ? (
              <a className="dev-button" href={release.url} target="_blank" rel="noreferrer">
                <ExternalLink size={13} aria-hidden="true" />
                {t("在 GitHub 上看")}
              </a>
            ) : null}
          </h3>
          {release.error ? <p className="dev-item-why is-bad">{release.error.detail}</p> : null}
          {release.checks.length > 0 && ["blocked", "ready"].includes(release.state) ? <Checks checks={release.checks} project={project} onSettings={onSettings} {...common} /> : null}
          {release.parts.length > 0 ? (
            <ul className="dev-points">
              {release.parts.map((part) => {
                const after = part.kind === "publish" || part.kind === "after";
                const open = part.state === "waiting" || part.state === "failed";
                return (
                  <li key={`${part.kind}:${part.id}`} className={part.state === "ok" || part.state === "skipped" ? "is-met" : ""}>
                    <span className="dev-row">
                      <strong>{partName(part)}</strong>
                      <span className="plugins-hint">{partState(part.state)}</span>
                      {after && open && release.state === "public" ? (
                        <button
                          type="button"
                          className="link-button"
                          disabled={busy}
                          onClick={() => {
                            if (window.confirm(t("现在做「{name}」？", { name: partName(part) }))) void send("part", { kind: part.kind, name: part.id });
                          }}
                        >
                          {part.state === "failed" ? t("再试一次") : t("现在做")}
                        </button>
                      ) : null}
                      {open && part.kind !== "sums" ? (
                        <button
                          type="button"
                          className="link-button"
                          disabled={busy}
                          onClick={() => {
                            const why = confirmed(t("这次为什么不做？会记下来。"));
                            if (why) void send("skip", { kind: part.kind, name: part.id, why });
                          }}
                        >
                          {t("这次不做")}
                        </button>
                      ) : null}
                    </span>
                    {part.detail && (part.kind === "package" || part.state !== "ok") ? <span className="dev-brief">{part.detail}</span> : null}
                  </li>
                );
              })}
            </ul>
          ) : null}
          {release.state === "ready" || release.state === "draft" ? (
            <textarea
              rows={5}
              value={notes ?? release.notes}
              onChange={(e) => setNotes(e.target.value)}
              onBlur={() => {
                if (release.state === "draft" && notes !== null) void send("notes", { notes });
              }}
              placeholder={t("更新说明；留空就列出这一版做完的")}
              aria-label={t("更新说明")}
            />
          ) : null}
          <div className="dev-row">
            {release.state === "blocked" || release.state === "ready" ? (
              <button type="button" className="dev-button" disabled={busy} onClick={() => void send("gate")}>
                <RefreshCw size={13} aria-hidden="true" />
                {t("重新检查")}
              </button>
            ) : null}
            {release.state === "ready" ? (
              <button
                type="button"
                className="dev-button is-primary"
                disabled={busy}
                onClick={() => {
                  const confirm = confirmed(t("开始打包，会在 GitHub 上建一个草稿版本，别人还看不到。输入版本号 {version} 确认：", { version: release.version }));
                  if (confirm) void send("go", { confirm, notes: notes ?? "" });
                }}
              >
                {t("开始打包")}
              </button>
            ) : null}
            {release.state === "making" ? (
              <button type="button" className="dev-button" disabled={busy} onClick={() => void send("again")}>
                {t("没成的再做一次")}
              </button>
            ) : null}
            {release.state === "draft" ? (
              <button
                type="button"
                className="dev-button is-primary"
                disabled={busy}
                onClick={() => {
                  const confirm = confirmed(t("公开之后谁都能下载。输入版本号 {version} 确认：", { version: release.version }));
                  if (confirm) void send("publish", { confirm }, t("已公开"));
                }}
              >
                {t("公开")}
              </button>
            ) : null}
            {!over ? (
              <button
                type="button"
                className="dev-button"
                disabled={busy}
                onClick={() => {
                  if (window.confirm(t("不发这一版了？GitHub 上已经建好的标签和草稿会留着。"))) void send("give_up");
                }}
              >
                {t("不发了")}
              </button>
            ) : null}
          </div>
          {["public", "done"].includes(release.state) && release.answers.some((a) => !a.sent) ? (
            <>
              <h3>{t("告诉提 Issue 的人")}</h3>
              {release.answers
                .filter((a) => !a.sent)
                .map((a) => (
                  <Answer key={a.issue} issue={a.issue} text={a.text} busy={busy} onSend={(text) => void send("answer", { issue: a.issue, text }, t("留言已发出"))} />
                ))}
            </>
          ) : null}
        </section>
      ) : null}
    </div>
  );
}

function Answer({ issue, text, busy, onSend }: { issue: number; text: string; busy: boolean; onSend: (text: string) => void }) {
  const [words, setWords] = useState(text);
  return (
    <div className="dev-row">
      <span>#{issue}</span>
      <input value={words} onChange={(e) => setWords(e.target.value)} aria-label={t("留言")} />
      <button type="button" className="dev-button" disabled={busy || !words.trim()} onClick={() => onSend(words)}>
        {t("发出")}
      </button>
    </div>
  );
}

// ---- 增长 ------------------------------------------------------------------

export function GrowthTab({ project, runtime, busy, act }: Common & { project: DevProject }) {
  const { got, failed, refresh } = useAsked<{ growth: DevGrowth }>(() => runtime.devPost("profile", { id: project.id }), project.id);
  useEffect(() => {
    const timer = window.setInterval(() => void refresh(), 5000);
    return () => window.clearInterval(timer);
  }, [refresh]);
  const kinds: [string, string][] = [
    ["links", t("检查网页和下载链接")],
    ["search", t("写什么能让人搜到")],
    ["store", t("改商店页文案")],
    ["feedback", t("看同类产品的用户在要什么")],
    ["social", t("写几条更新动态")],
  ];
  const growth = got?.growth;
  return (
    <div className="dev-list">
      <section>
        <h3>{t("增长")}</h3>
        <p className="plugins-hint">{t("只写草稿，不会替你发布。要看的链接和同类产品在设置里填。")}</p>
        <div className="dev-row">
          {kinds.map(([kind, label]) => (
            <button key={kind} type="button" className="dev-button" disabled={busy} onClick={() => void act(() => runtime.devPost("grow", { id: project.id, kind }), t("开始了，好了会列在下面"))}>
              {label}
            </button>
          ))}
        </div>
        {failed ? <p className="dev-item-why is-bad">{failed}</p> : null}
        {growth?.error ? <p className="dev-item-why">{growth.error === "nothing_new" ? t("没有新的内容，没有动用智能体。") : growth.error.replaceAll("not_a_feed", t("不是订阅源，要在浏览器里看"))}</p> : null}
        {growth?.looked_at ? (
          <>
            <p className="plugins-hint">{t("上次：{at}", { at: day(growth.looked_at) })}</p>
            <ul className="dev-points">
              {growth.found.map((f) => (
                <li key={`${f.kind}${f.what}`} className={f.ok ? "is-met" : ""}>
                  <span>{f.what}</span>
                  {f.detail ? <span className="plugins-hint">{f.kind === "link" && f.detail === "not_a_download" ? t("应该是安装包或压缩包，打开却是一个网页") : f.kind === "link" && !f.detail.startsWith("HTTP") ? t("缺：{what}", { what: f.detail }) : f.detail}</span> : null}
                </li>
              ))}
            </ul>
          </>
        ) : null}
      </section>
      {growth?.drafts.map((draft) => (
        <article key={draft.id} className="dev-item">
          <details>
            <summary>
              <FileText size={13} aria-hidden="true" /> {kinds.find(([k]) => k === draft.kind)?.[1] ?? draft.kind} · {day(draft.at)}
            </summary>
            <MarkdownView text={draft.text} />
          </details>
          <div className="dev-row">
            <button type="button" className="dev-button" onClick={() => void act(() => navigator.clipboard.writeText(draft.text), t("已复制"))}>
              {t("复制")}
            </button>
            <button type="button" className="dev-button" disabled={busy} onClick={() => void act(() => runtime.devPost("grow/drop", { id: project.id, draft: draft.id })).then(refresh)}>
              {t("删掉")}
            </button>
          </div>
        </article>
      ))}
    </div>
  );
}

// ---- 总览 ------------------------------------------------------------------

type Sum = { key: string; tokens: number; cost: number; runs: number };

export function Overview({ board, runtime, busy, act, onOpen }: Common & { board: DevBoard; onOpen: (project: string) => void }) {
  const { got: used } = useAsked<{ today: unknown; projects: Sum[]; agents: Sum[]; cost_unknown: number }>(() => runtime.devPost("ledger", {}), "all");
  const [room, setRoom] = useState<{ free_gb: number | null; copies: { item: string; title: string; bytes: number; unneeded: boolean }[]; cache_bytes: number } | null>(null);
  const [budget, setBudget] = useState(String(board.tokens_per_day || ""));
  const worker = board.worker;
  const set = (body: Record<string, unknown>) => void act(() => runtime.devPost("worker", body));
  const google = board.agents?.find((a) => a.id === "agy");
  const digest = board.digest;
  const measure = () => act(async () => setRoom((await runtime.devPost("room", {})) as typeof room));

  return (
    <div className="plugins-settings">
      <section className="plugins-card">
        <h3>{t("所有项目")}</h3>
        {digest ? (
          <p className="plugins-card-intro">
            {t("过去一天：做完 {done}，草稿 PR {pulls}，等你看 {held}，没做成 {failed}", { done: digest.done, pulls: digest.pulls, held: digest.held, failed: digest.failed })}
          </p>
        ) : null}
        <table className="dev-table">
          <thead>
            <tr>
              <th>{t("代码项目")}</th>
              <th>{t("进行中")}</th>
              <th>{t("等你")}</th>
              <th>{t("体检")}</th>
              <th>{t("发版")}</th>
              <th>{t("30 天 token")}</th>
            </tr>
          </thead>
          <tbody>
            {board.projects.map((p) => {
              const mine = board.items.filter((i) => i.project === p.id);
              const bad = p.health?.checks.filter((c) => c.level === "must" && c.state === "failed").length ?? 0;
              return (
                <tr key={p.id}>
                  <td>
                    <button type="button" className="link-button" onClick={() => onOpen(p.id)}>
                      {p.name}
                    </button>
                  </td>
                  <td>{mine.filter((i) => i.status === "working" || i.status === "checking" || i.status === "queued").length}</td>
                  <td>{mine.filter(needsYou).length}</td>
                  <td>{!p.health ? "—" : bad ? t("{count} 项没过", { count: bad }) : "✓"}</td>
                  <td>{p.release && p.release.state !== "done" ? p.release.version : "—"}</td>
                  <td>{(used?.projects.find((u) => u.key === p.id)?.tokens ?? 0).toLocaleString(locale())}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
        {used && used.agents.length > 0 ? (
          <p className="plugins-hint">{used.agents.map((a) => `${agentName(a.key)}: ${a.tokens.toLocaleString(locale())}${a.cost ? ` ($${a.cost.toFixed(2)})` : ""}`).join(" · ")}</p>
        ) : null}
      </section>

      <section className="plugins-card">
        <h3>{t("什么时候自动开工")}</h3>
        <p className="plugins-card-intro">{t("只管到点自己开始的；你亲手点的马上就做。")}</p>
        <div className="dev-row">
          {worker?.paused_until && board.waits === "paused" ? (
            <button type="button" className="dev-button is-primary" disabled={busy} onClick={() => void act(() => runtime.devPost("pause", {}))}>
              <Play size={13} aria-hidden="true" />
              {t("接着做（现在歇到 {at}）", { at: day(worker.paused_until) })}
            </button>
          ) : (
            <>
              <button type="button" className="dev-button" disabled={busy} onClick={() => void act(() => runtime.devPost("pause", { for: "2h" }))}>
                <Pause size={13} aria-hidden="true" />
                {t("歇 2 小时")}
              </button>
              <button type="button" className="dev-button" disabled={busy} onClick={() => void act(() => runtime.devPost("pause", { for: "tomorrow" }))}>
                {t("歇到明天早上")}
              </button>
            </>
          )}
        </div>
        {worker ? (
          <div className="dev-limits">
            <label>
              <span>{t("用电池时先等着")}</span>
              <input type="checkbox" checked={worker.power_only} onChange={(e) => set({ power_only: e.target.checked })} />
            </label>
            <label>
              <span>{t("等我不用电脑了再开始")}</span>
              <select value={worker.idle_minutes} onChange={(e) => set({ idle_minutes: Number(e.target.value) })}>
                <option value={0}>{t("不用等")}</option>
                {[5, 15, 30].map((n) => (
                  <option key={n} value={n}>
                    {t("闲了 {count} 分钟", { count: n })}
                  </option>
                ))}
              </select>
            </label>
            <label>
              <span>{t("几点以后才开新的（空着不限）")}</span>
              <input type="time" defaultValue={worker.from ?? ""} onBlur={(e) => set({ from: e.target.value })} />
            </label>
            <label>
              <span>{t("几点以后不再开新的（空着不限）")}</span>
              <input type="time" defaultValue={worker.until ?? ""} onBlur={(e) => set({ until: e.target.value })} />
            </label>
            <label>
              <span>{t("磁盘少于多少 GB 就先停")}</span>
              <input type="number" min={0} max={500} defaultValue={worker.disk_gb} onBlur={(e) => set({ disk_gb: Number(e.target.value) })} />
            </label>
            <label>
              <span>{t("每天几点往手机上发一条总结（空着不发）")}</span>
              <input type="time" defaultValue={worker.digest_at} onBlur={(e) => set({ digest_at: e.target.value })} />
            </label>
            <label>
              <span>{t("所有项目一天最多用多少 token（空着不限）")}</span>
              <input
                type="number"
                min={0}
                value={budget}
                onChange={(e) => setBudget(e.target.value)}
                onBlur={() => void act(() => runtime.devPost("limits", { tokens_per_day: Number(budget) || 0 }))}
              />
            </label>
          </div>
        ) : null}
      </section>

      <section className="plugins-card">
        <h3>{t("用谁的订阅")}</h3>
        <p className="plugins-card-intro">
          {t("有一个能用就能自动开发：写代码、读反馈、互相审查都用它。有几个的话，一个额度用完，换下一个接着做。")}
        </p>
        <ul className="dev-points">
          {(board.agents ?? []).map((a) => (
            <li key={a.id} className={a.usable && a.allowed && !a.resting ? "is-met" : ""}>
              {agentText(a)}
            </li>
          ))}
        </ul>
        {google?.usable ? (
          <div className="dev-item-body">
            <p className="dev-brief">
              {t(
                "Google 的订阅只能通过它自己的程序 agy 用，这里就是这么做的：启动它，不碰你的登录。但 Google 对「在后台自动运行」的说法前后不一，按较严的说法，个人登录可能因此被限制。用 Gemini 的 API 密钥没有这个问题。",
              )}{" "}
              <a href="https://antigravity.google/terms" target="_blank" rel="noreferrer">
                {t("看 Google 的条款")}
              </a>
            </p>
            <label className="dev-inline">
              <input type="checkbox" checked={board.google_accepted ?? false} disabled={busy} onChange={(e) => void act(() => runtime.devPost("limits", { google_accepted: e.target.checked }))} />
              {t("我看过了，自己承担，允许后台开发用它")}
            </label>
          </div>
        ) : null}
        <p className="plugins-hint">{t("Qwen、Kimi 等：在 OpenCode 里登录，或者填它们的 API 密钥。")}</p>
      </section>

      <section className="plugins-card">
        <h3>{t("占了多少地方")}</h3>
        {room ? (
          <>
            <p className="plugins-card-intro">
              {t("磁盘还剩 {free} GB。工作副本 {copies}，编译缓存 {cache}。", {
                free: room.free_gb ?? "?",
                copies: sizeText(room.copies.reduce((all, c) => all + c.bytes, 0)),
                cache: sizeText(room.cache_bytes),
              })}
            </p>
            <div className="dev-row">
              <button type="button" className="dev-button" disabled={busy || !room.copies.some((c) => c.unneeded)} onClick={() => void act(() => runtime.devPost("clean", {})).then(measure)}>
                {t("清掉 {count} 个做完的副本", { count: room.copies.filter((c) => c.unneeded).length })}
              </button>
              <button
                type="button"
                className="dev-button"
                disabled={busy || room.cache_bytes === 0}
                onClick={() => {
                  if (window.confirm(t("清掉编译缓存？下次编译会慢一些。"))) void act(() => runtime.devPost("clean", { cache: true })).then(measure);
                }}
              >
                {t("清掉编译缓存")}
              </button>
            </div>
          </>
        ) : (
          <button type="button" className="dev-button dev-cancel" disabled={busy} onClick={() => void measure()}>
            {t("算一下")}
          </button>
        )}
      </section>
    </div>
  );
}

// ---- 设置里的其余 -----------------------------------------------------------

/** 怎么把关、用多少、谁来接替。每一样都有合适的默认，不用全看。 */
export function MoreSettings({ project, agents, runtime, busy, act }: Common & { project: DevProject; agents: DevAgent[] }) {
  const [form, setForm] = useState({
    level: project.level ?? "",
    tier: project.tier ?? "",
    review: project.review ?? "",
    reviewer: project.reviewer ?? "",
    fallback: project.fallback ?? "",
    hooks: project.hooks ?? true,
    repairs: project.repairs ?? (project.mode === "go" || project.mode === "step" ? 5 : 2),
    most_files: project.most_files ?? 60,
    most_lines: project.most_lines ?? 1500,
    item_minutes: project.item_minutes ?? 120,
    skip_labels: project.skip_labels ?? "",
    tokens_per_day: project.tokens_per_day ?? 0,
    item_tokens: project.item_tokens ?? 0,
    author: project.author ?? "",
    serve: project.serve ?? "",
  });
  const set = (more: Partial<typeof form>) => setForm({ ...form, ...more });
  const field = (label: string, input: React.ReactNode, hint?: string) => (
    <label className="plugins-setting">
      <span className="plugins-setting-label">{label}</span>
      {input}
      {hint ? <span className="plugins-hint">{hint}</span> : null}
    </label>
  );
  const number = (key: "repairs" | "most_files" | "most_lines" | "item_minutes" | "tokens_per_day" | "item_tokens", min: number, max?: number) => (
    <input type="number" min={min} max={max} value={form[key]} onChange={(e) => set({ [key]: Number(e.target.value) })} />
  );
  return (
    <form
      className="plugins-card"
      onSubmit={(event) => {
        event.preventDefault();
        void act(() => runtime.devPost("project/save", { id: project.id, ...form }), t("设置已保存"));
      }}
    >
      <h3>{t("怎么把关")}</h3>
      <div className="plugins-config-grid">
        {field(
          t("自动到什么程度"),
          <select value={form.level} onChange={(e) => set({ level: e.target.value as typeof form.level })}>
            <option value="look">{t("只看不动：收集、整理、体检")}</option>
            <option value="">{t("到点开工，做到草稿 PR")}</option>
          </select>,
          t("无论哪一种，合并、发版、回复用户都要你点。"),
        )}
        {field(
          t("轮到谁先做"),
          <select value={form.tier} onChange={(e) => set({ tier: e.target.value as typeof form.tier })}>
            <option value="high">{t("优先")}</option>
            <option value="">{t("一般")}</option>
            <option value="low">{t("靠后")}</option>
          </select>,
        )}
        {field(
          t("改完让另一个智能体挑错"),
          <select value={form.review} onChange={(e) => set({ review: e.target.value as typeof form.review })}>
            <option value="on">{t("要")}</option>
            <option value="">{t("不要")}</option>
          </select>,
          t("它只能看改动，不能动手。只有一个订阅时，由它换个身份重新看。"),
        )}
        {form.review ? field(t("谁来挑错"), <AgentPicker agents={agents} value={form.reviewer} empty={t("自动选，尽量不是写的那个")} onChange={(reviewer) => set({ reviewer })} />) : null}
        {field(t("额度用完换谁"), <AgentPicker agents={agents} value={form.fallback} empty={t("自动换下一个能用的")} onChange={(fallback) => set({ fallback })} />)}
        {field(t("没通过时自己再改几次"), number("repairs", 0, 10), t("工作方式选「拿不准就停」时，同样的错误出现两次就停下来找你。"))}
        {field(t("一次最多改几个文件"), number("most_files", 1, 2000), t("超过就先给你看。"))}
        {field(t("一次最多改几行"), number("most_lines", 0), t("加的和删的都算，自动生成的锁文件不算。超过就先给你看，0 是不限。"))}
        {field(t("一项最多做几分钟"), number("item_minutes", 0, 1440), t("只算它干活的时间，等你确认的不算；目标是每一步各算各的。到了就停下来问你，0 是不限。"))}
        {field(t("一项最多用多少 token"), number("item_tokens", 0), t("0 是不限。"))}
        {field(t("这个项目一天最多用多少 token"), number("tokens_per_day", 0))}
        {project.repo ? field(t("不理会带这些标签的 Issue"), <input value={form.skip_labels} onChange={(e) => set({ skip_labels: e.target.value })} placeholder="wontfix, question" />, t("机器人提的也不理会。")) : null}
        {field(t("提交时署谁的名"), <input value={form.author} onChange={(e) => set({ author: e.target.value })} placeholder="Name <name@example.com>" />, t("留空用 git 里设的。"))}
        {field(t("启动开发服务的命令"), <input value={form.serve} onChange={(e) => set({ serve: e.target.value })} placeholder="npm run dev" />)}
        {field(t("提交时跑仓库自带的检查（git hooks）"), <input type="checkbox" checked={form.hooks} onChange={(e) => set({ hooks: e.target.checked })} />)}
      </div>
      <div className="dev-row">
        <button type="submit" className="dev-button is-primary" disabled={busy}>
          {t("保存")}
        </button>
      </div>
    </form>
  );
}

/** 从代码里认出来的：语言、平台、检查、到期的证书。 */
export function ProfileSettings({ project, platforms, runtime, busy, act }: Common & { project: DevProject; platforms: string[] }) {
  const { got, failed, refresh } = useAsked<{ profile: DevProfile }>(() => runtime.devPost("profile", { id: project.id }), project.id);
  if (failed) return <p className="dev-notice is-bad">{failed}</p>;
  if (!got) return null;
  return <ProfileForm key={JSON.stringify(got.profile)} given={got.profile} project={project} platforms={platforms} runtime={runtime} busy={busy} act={act} refresh={refresh} />;
}

function ProfileForm({ given, project, platforms, runtime, busy, act, refresh }: Common & { given: DevProfile; project: DevProject; platforms: string[]; refresh: () => Promise<void> }) {
  const [profile, setProfile] = useState(given);
  const [gates, setGates] = useState(given.gates.map((g) => `${g.stage === "release" ? "release: " : ""}${g.name} = ${g.command}`).join("\n"));
  const [expiries, setExpiries] = useState(given.expiries.map((e) => `${e.name} = ${e.on}`).join("\n"));
  const [links, setLinks] = useState(given.growth.links.join("\n"));
  const [watch, setWatch] = useState(given.growth.watch.join("\n"));
  const [raw, setRaw] = useState<string | null>(null);
  const [imported, setImported] = useState<string | null>(null);
  const [adding, setAdding] = useState("");

  function whole(): DevProfile {
    return {
      ...profile,
      gates: pairsOf(gates).map(([name, command]) => {
        const release = name.startsWith("release: ");
        const plain = release ? name.slice(9) : name;
        const before = given.gates.find((g) => g.name === plain);
        return { required: true, ...before, name: plain, command: command.replace(/^release: /, ""), stage: release ? "release" : "change" };
      }),
      expiries: pairsOf(expiries).map(([name, on]) => ({ name, on })),
      growth: { ...profile.growth, links: linesOf(links), watch: linesOf(watch) },
    };
  }
  const save = (next: () => DevProfile) =>
    act(async () => {
      await runtime.devPost("profile/save", { id: project.id, profile: next() });
      await refresh();
    }, t("设置已保存"));
  const platform = (id: string, more: Partial<DevProfile["platforms"][number]>) =>
    setProfile({ ...profile, platforms: profile.platforms.map((p) => (p.id === id ? { ...p, ...more } : p)) });

  return (
    <section className="plugins-card">
      <h3>{t("这是个什么项目")}</h3>
      <p className="plugins-card-intro">
        {profile.kinds.length > 0 ? profile.kinds.join(" · ") : t("没认出来")}
        {profile.versions.length > 0 ? ` · ${t("版本号写在 {files}", { files: profile.versions.map((v) => v.file).join(", ") })}` : ""}
      </p>
      <div className="plugins-config-grid">
        <label className="plugins-setting">
          <span className="plugins-setting-label">{t("支持的语言")}</span>
          <input
            defaultValue={profile.i18n.targets.join(", ")}
            onChange={(e) => setProfile({ ...profile, i18n: { ...profile.i18n, targets: e.target.value.split(/[,，\s]+/).filter(Boolean) } })}
            placeholder="de, fr, ja"
          />
          <span className="plugins-hint">{t("加一句界面上的话，每种语言都要有，缺了就不算做完。")}</span>
        </label>
        <div className="plugins-setting" role="group" aria-label={t("除了界面还要能怎么用")}>
          <span className="plugins-setting-label">{t("除了界面还要能怎么用")}</span>
          <div className="dev-row">
            {(
              [
                ["mcp", "MCP"],
                ["cli", t("命令行（CLI）")],
                ["api", "API"],
              ] as const
            ).map(([id, name]) => (
              <label key={id} className="dev-inline">
                <input
                  type="checkbox"
                  checked={(profile.ways_in ?? []).includes(id)}
                  onChange={(e) => setProfile({ ...profile, ways_in: [...(profile.ways_in ?? []).filter((w) => w !== id), ...(e.target.checked ? [id] : [])] })}
                />
                {name}
              </label>
            ))}
          </div>
          <span className="plugins-hint">{t("勾上后，加新功能时要同时能从这里用，审查也看这一条。项目里还没有的接口，先单独加一个目标把它做出来。游戏、展示网页一般不需要。")}</span>
        </div>
        <label className="plugins-setting">
          <span className="plugins-setting-label">{t("除了测试还要过的检查")}</span>
          <textarea rows={3} value={gates} onChange={(e) => setGates(e.target.value)} placeholder={"lint = npm run lint\nrelease: size = ./check-size.sh"} />
          <span className="plugins-hint">{t("一行一个：名字 = 命令。前面写 release: 的只在发版前跑。")}</span>
        </label>
        <label className="plugins-setting">
          <span className="plugins-setting-label">{t("会到期的证书")}</span>
          <textarea rows={2} value={expiries} onChange={(e) => setExpiries(e.target.value)} placeholder="Apple Developer ID = 2027-03-01" />
          <span className="plugins-hint">{t("提前 30 天提醒你。")}</span>
        </label>
        <label className="plugins-setting">
          <span className="plugins-setting-label">{t("要能打开的网页和下载链接")}</span>
          <textarea rows={2} value={links} onChange={(e) => setLinks(e.target.value)} placeholder="https://example.com" />
        </label>
        <label className="plugins-setting">
          <span className="plugins-setting-label">{t("留意哪些同类产品")}</span>
          <textarea rows={2} value={watch} onChange={(e) => setWatch(e.target.value)} placeholder={"owner/name\nhttps://example.com/feed.xml"} />
          <span className="plugins-hint">{t("GitHub 仓库或订阅源，一行一个。")}</span>
        </label>
      </div>
      <h3>{t("发到哪些平台")}</h3>
      {profile.platforms.map((p) => (
        <details key={p.id} open={p.enabled && !p.build && !p.workflow}>
          <summary>
            <input type="checkbox" checked={p.enabled} onChange={(e) => platform(p.id, { enabled: e.target.checked })} aria-label={p.id} /> {p.id}
          </summary>
          <div className="plugins-config-grid">
            <label className="plugins-setting">
              <span className="plugins-setting-label">{t("在这台电脑上打包的命令")}</span>
              <input value={p.build} onChange={(e) => platform(p.id, { build: e.target.value })} />
            </label>
            <label className="plugins-setting">
              <span className="plugins-setting-label">{t("或者 GitHub 上哪个工作流打包")}</span>
              <input value={p.workflow} onChange={(e) => platform(p.id, { workflow: e.target.value })} placeholder="release.yml" />
            </label>
            <label className="plugins-setting">
              <span className="plugins-setting-label">{t("打出来的文件")}</span>
              <input defaultValue={p.files.join(", ")} onChange={(e) => platform(p.id, { files: e.target.value.split(",").map((f) => f.trim()).filter(Boolean) })} placeholder="dist/*.msi" />
            </label>
            <label className="plugins-setting">
              <span className="plugins-setting-label">{t("公开后送到商店的命令")}</span>
              <input value={p.publish} onChange={(e) => platform(p.id, { publish: e.target.value })} />
            </label>
          </div>
        </details>
      ))}
      <div className="dev-row">
        <select value={adding} onChange={(e) => setAdding(e.target.value)} aria-label={t("加一个平台")}>
          <option value="">{t("加一个平台")}</option>
          {platforms
            .filter((id) => !profile.platforms.some((p) => p.id === id))
            .map((id) => (
              <option key={id} value={id}>
                {id}
              </option>
            ))}
        </select>
        <button
          type="button"
          className="dev-button"
          disabled={!adding}
          onClick={() => {
            const blank = { id: adding, enabled: true, paused: false, build: "", workflow: "", files: [], secrets: [], publish: "", checksum: true, queue_check: "" };
            setProfile({ ...profile, platforms: [...profile.platforms, blank] });
            setAdding("");
          }}
        >
          {t("添加")}
        </button>
      </div>
      <div className="dev-row">
        <button type="button" className="dev-button is-primary" disabled={busy} onClick={() => void save(whole)}>
          {t("保存")}
        </button>
        <button type="button" className="dev-button" onClick={() => setRaw(raw === null ? JSON.stringify(whole(), null, 2) : null)}>
          {raw === null ? t("看全部（JSON）") : t("收起")}
        </button>
        <button type="button" className="dev-button" onClick={() => setImported(imported === null ? "" : null)}>
          {t("导入 agy-autopilot 的配置")}
        </button>
        <button type="button" className="dev-button" disabled={busy} onClick={() => void act(() => runtime.devPost("export", { id: project.id }), t("正在准备，做好会开一个草稿 PR"))}>
          {t("把规矩写进仓库")}
        </button>
      </div>
      {profile.not_used.length > 0 ? <p className="plugins-hint">{t("导入时没用上的：{names}", { names: profile.not_used.join(", ") })}</p> : null}
      {raw !== null ? (
        <>
          <p className="plugins-hint">{t("其他电脑（hosts）、相关项目（companions）、发版后的步骤（release.after）在这里改。不要写密钥。")}</p>
          <textarea rows={18} value={raw} onChange={(e) => setRaw(e.target.value)} aria-label="JSON" spellCheck={false} />
          <button type="button" className="dev-button dev-cancel" disabled={busy} onClick={() => void save(() => JSON.parse(raw) as DevProfile)}>
            {t("保存 JSON")}
          </button>
        </>
      ) : null}
      {imported !== null ? (
        <>
          <textarea rows={8} value={imported} onChange={(e) => setImported(e.target.value)} placeholder={t("把 projects.json 里这个项目的那一段贴进来")} aria-label={t("要导入的配置")} spellCheck={false} />
          <button
            type="button"
            className="dev-button dev-cancel"
            disabled={busy || !imported.trim()}
            onClick={() =>
              void act(async () => {
                await runtime.devPost("profile/import", { id: project.id, text: imported });
                await refresh();
              }, t("已导入"))
            }
          >
            {t("导入")}
          </button>
        </>
      ) : null}
    </section>
  );
}

// ---- 加完项目之后的三步 ------------------------------------------------------

/** 认出了什么、谁来做、做到哪；都有默认，一路点下去也行。 */
export function Setup({ project, board, runtime, busy, act, onDone }: Common & { project: DevProject; board: DevBoard; onDone: () => void }) {
  const [step, setStep] = useState(0);
  const [test, setTest] = useState(project.test);
  const [agent, setAgent] = useState(project.agent);
  const [level, setLevel] = useState<"look" | "">("");
  const [auto, setAuto] = useState(false);
  const [budget, setBudget] = useState(0);
  const { got } = useAsked<{ profile: DevProfile }>(() => runtime.devPost("profile", { id: project.id }), `${project.id}${project.health?.at ?? ""}`);
  const usable = (board.agents ?? []).filter((a) => a.usable && a.allowed);
  const titles = [t("看看认得对不对"), t("谁来做"), t("做到哪一步")];

  async function finish() {
    const ok = await act(
      () =>
        runtime.devPost("project/save", {
          id: project.id,
          test,
          agent,
          level,
          tokens_per_day: budget,
          ...(auto ? { auto: { schedule: { kind: "daily", time: "22:00" }, label: "agent", most: 2 } } : {}),
        }),
      t("好了，可以开始了"),
    );
    if (ok) onDone();
  }

  return (
    <section className="plugins-card">
      <p className="plugins-hint">{t("第 {n} 步，共 {all} 步", { n: step + 2, all: 4 })}</p>
      <h3>{titles[step]}</h3>
      {step === 0 ? (
        <>
          <p className="plugins-card-intro">{got?.profile.kinds.length ? got.profile.kinds.join(" · ") : project.checking_health ? t("正在看项目里的文件") : t("没认出是哪类项目，不影响使用。")}</p>
          <label className="plugins-setting">
            <span className="plugins-setting-label">{t("测试命令")}</span>
            <input value={test} onChange={(e) => setTest(e.target.value)} placeholder="npm test" />
            <span className="plugins-hint">{t("每次改完都跑一遍，没通过就不推送，先给你看。留空就不跑。")}</span>
          </label>
          {project.health ? (
            <Checks checks={project.health.checks.filter((c) => c.state !== "ok")} project={project} runtime={runtime} busy={busy} act={act} onSettings={onDone} />
          ) : null}
        </>
      ) : null}
      {step === 1 ? (
        <>
          <p className="plugins-card-intro">
            {usable.length > 0
              ? t("现在能用：{names}。有一个就够。", { names: usable.map((a) => agentName(a.id)).join(", ") })
              : t("还没有能用的智能体。先在设置里登录任意一个订阅，或者填一个 API 密钥。")}
          </p>
          <AgentPicker agents={board.agents ?? []} value={agent} empty={t("自动选")} onChange={setAgent} label={t("谁来写代码")} />
        </>
      ) : null}
      {step === 2 ? (
        <>
          <label className="dev-inline">
            <input type="radio" name="level" checked={level === "look"} onChange={() => { setLevel("look"); setAuto(false); }} />
            {t("只看不动：收集、整理、体检")}
          </label>
          <label className="dev-inline">
            <input type="radio" name="level" checked={level === "" && !auto} onChange={() => { setLevel(""); setAuto(false); }} />
            {t("我点了才做，做到草稿 PR")}
          </label>
          <label className="dev-inline">
            <input type="radio" name="level" checked={level === "" && auto} onChange={() => { setLevel(""); setAuto(true); }} />
            {t("每晚 10 点自己开工，做到草稿 PR")}
          </label>
          <label className="plugins-setting">
            <span className="plugins-setting-label">{t("这个项目一天最多用多少 token")}</span>
            <input type="number" min={0} value={budget} onChange={(e) => setBudget(Number(e.target.value))} />
            <span className="plugins-hint">{t("0 是不限。")}</span>
          </label>
          <p className="plugins-hint">{t("无论哪一种，合并、发版、回复用户都要你点。")}</p>
        </>
      ) : null}
      <div className="dev-row">
        {step > 0 ? (
          <button type="button" className="dev-button" onClick={() => setStep(step - 1)}>
            {t("上一步")}
          </button>
        ) : null}
        <button type="button" className="dev-button is-primary" disabled={busy} onClick={() => (step < 2 ? setStep(step + 1) : void finish())}>
          {step < 2 ? t("下一步") : t("完成")}
        </button>
        <button type="button" className="link-button" onClick={onDone}>
          {t("先跳过")}
        </button>
      </div>
    </section>
  );
}

export function WaitsNotice({ board }: { board: DevBoard }) {
  const words = waitsText(board.waits);
  if (!words || !board.projects.some((p) => p.auto)) return null;
  return <p className="dev-notice">{words}</p>;
}
