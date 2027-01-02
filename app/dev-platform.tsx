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
  linkText,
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
import { devErrorText, devNoteText, itemActions, needsYou, type DevBoard, type DevItem, type DevProject } from "./lib/dev-work";
import { MarkdownView } from "./markdown-view";
import { UsageProtectionControl } from "./runtime-usage";
import type { ApprovalDecision, RuntimeTaskPort } from "./lib/provider";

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
  // 等挑设计稿的，挑中就是同意，不再问一次。
  const asking = goal.state === "proposed" && item.status === "held" && goal.look?.state !== "making" && goal.look?.state !== "choose";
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
  const { got } = useAsked<{ next_version: string | null; prepares: boolean }>(() => runtime.devPost("profile", { id: project.id }), `${project.id}${release?.state ?? ""}`);
  const [typed, setVersion] = useState<string | null>(null);
  const version = typed ?? got?.next_version ?? "";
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
          <p className="plugins-hint">{got?.prepares ? t("有值得发的改动时，智能体会自己改好版本号、跑完检查、写好更新说明、打好安装包，停在草稿等你点「公开」。也可以现在自己开始。") : t("先把各处的版本号改好开 PR，再做发版前的检查。打包和公开都要你点头。")}</p>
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
          {release.prepared && ["raising", "gate", "ready", "making"].includes(release.state) ? <p className="plugins-hint">{t("智能体正在准备这一版，准备好了等你公开。")}</p> : null}
          {release.prepared && release.state === "draft" ? <p className="dev-notice">{t("这一版准备好了。看一眼更新说明，点「公开」就发出去。")}</p> : null}
          {release.error ? <p className="dev-item-why is-bad">{release.error.code === "prepare" ? devNoteText(release.error) : release.error.detail}</p> : null}
          {release.checks.length > 0 && ["blocked", "ready"].includes(release.state) ? <Checks checks={release.checks} project={project} onSettings={onSettings} {...common} /> : null}
          {release.parts.length > 0 ? (
            <ul className="dev-points">
              {release.parts.map((part) => {
                const after = part.kind === "publish" || part.kind === "after" || part.kind === "verify";
                const open = part.state === "waiting" || part.state === "failed";
                return (
                  <li key={`${part.kind}:${part.id}`} className={part.state === "ok" || part.state === "skipped" ? "is-met" : ""}>
                    <span className="dev-row">
                      <strong>{partName(part)}</strong>
                      <span className="plugins-hint">{partState(part.state)}</span>
                      {after && open && (release.state === "public" || part.kind === "verify") ? (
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
                    {part.detail && (part.kind === "package" || part.kind === "verify" || part.state !== "ok") ? <span className="dev-brief">{part.detail}</span> : null}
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
                  const after = release.parts.filter((p) => ["after", "publish", "verify"].includes(p.kind) && p.state === "waiting").map(partName);
                  const words = [t("公开 {version}？公开之后谁都能下载。", { version: release.version }), release.prepared && after.length > 0 ? t("接着会自动做完：{steps}", { steps: after.join("、") }) : ""].filter(Boolean).join("\n\n");
                  if (window.confirm(words)) void send("publish", { confirm: release.version }, t("已公开"));
                }}
              >
                {t("公开")}
              </button>
            ) : null}
            {release.state === "public" && release.parts.some((p) => (p.kind === "after" || p.kind === "publish" || p.kind === "verify") && (p.state === "waiting" || p.state === "failed")) ? (
              <button
                type="button"
                className="dev-button is-primary"
                disabled={busy}
                onClick={() => {
                  if (window.confirm(t("按顺序自动执行剩余发布步骤（包管理器 → 国内镜像 → 官网 → 线上验链 → 商店）？苹果审核中渠道会自动跳过不撞车。"))) {
                    void send("run_after", {}, t("已按顺序启动剩余发布步骤（镜像 → 官网 → 验链 → 商店）"));
                  }
                }}
              >
                {t("一键跑完剩余发布步骤")}
              </button>
            ) : null}
            {release.state === "public" || release.state === "done" ? (
              <button
                type="button"
                className="dev-button"
                disabled={busy}
                onClick={() => void send("verify_links", {}, t("正在验收线上下载链接与校验和"))}
              >
                {t("验收线上下载链接")}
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
                  {f.detail ? <span className="plugins-hint">{f.kind === "link" ? linkText(f.detail) : f.detail}</span> : null}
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
type RoundResult = {
  blocked_by_budget?: boolean;
  today_tokens?: number;
  tokens_per_day?: number;
  projects_checked?: number;
  collected?: number;
  batches_queued?: number;
  items_packed?: number;
  skipped_busy?: number;
  skipped_excluded?: number;
  waiting_decisions?: number;
  report_path?: string;
};

export function Overview({
  board,
  runtime,
  busy,
  act,
  onOpen,
  onDecide,
}: Common & {
  board: DevBoard;
  onOpen: (project: string, tab?: "list" | "release" | "settings" | "plan" | "health") => void;
  onDecide?: (sessionId: string, requestId: string, decision: ApprovalDecision) => Promise<void>;
}) {
  const { got: used } = useAsked<{ today: unknown; projects: Sum[]; agents: Sum[]; cost_unknown: number }>(() => runtime.devPost("ledger", {}), "all");
  const [room, setRoom] = useState<{ free_gb: number | null; copies: { item: string; title: string; bytes: number; unneeded: boolean }[]; cache_bytes: number } | null>(null);
  const [report, setReport] = useState<{ day: string; path: string; markdown: string } | null>(null);
  const [roundResult, setRoundResult] = useState<RoundResult | null>(null);
  const [reviseId, setReviseId] = useState<string | null>(null);
  const [reviseText, setReviseText] = useState("");
  const [confirmCacheClear, setConfirmCacheClear] = useState(false);
  const [reclaimNotice, setReclaimNotice] = useState("");
  const worker = board.worker;
  const set = (body: Record<string, unknown>, done?: string) => void act(() => runtime.devPost("worker", body), done);
  const google = board.agents?.find((a) => a.id === "agy");
  const digest = board.digest;
  const measure = () => act(async () => setRoom((await runtime.devPost("room", {})) as typeof room));
  const todayTokens = digest?.tokens ?? 0;
  const dailyCap = board.tokens_per_day ?? 0;
  const overBudget = dailyCap > 0 && todayTokens >= dailyCap;
  const needsRescue = board.waits === "disk" || board.waits === "paused" || overBudget;
  const reclaimNow = () =>
    void act(async () => {
      const res = (await runtime.devPost("clean", { cache: true })) as {
        removed?: number;
        freed_bytes?: number;
        free_gb?: number | null;
        reclaiming?: boolean;
      };
      const freed = sizeText(res?.freed_bytes ?? 0);
      setReclaimNotice(
        res?.reclaiming
          ? t("已移出构建缓存 {freed}（清理副本 {removed} 个），后台正在释放磁盘空间，稍后自动恢复。", {
              freed,
              removed: res?.removed ?? 0,
            })
          : t("已清理构建缓存释放 {freed}（清理副本 {removed} 个），当前磁盘剩余 {free} GB。", {
              freed,
              removed: res?.removed ?? 0,
              free: res?.free_gb ?? "?",
            }),
      );
      await measure();
    }, t("已释放磁盘空间"));

  const projectMap = new Map(board.projects.map((p) => [p.id, p]));
  const waitingItems = board.items.filter(needsYou);
  const waitingReleases = board.projects.filter((p) => p.release && ["ready", "draft", "blocked"].includes(p.release.state));
  const decisionTotal = waitingItems.length + waitingReleases.length;
  const excluded = new Set(worker?.daily_exclude ?? []);
  const toggleExclude = (projectId: string, off: boolean) => {
    const next = new Set(excluded);
    if (off) next.add(projectId);
    else next.delete(projectId);
    set({ daily_exclude: Array.from(next) });
  };

  return (
    <div className="plugins-settings">
      {needsRescue || reclaimNotice ? (
        <section className="plugins-card">
          <h3>{t("一键自救与恢复")}</h3>
          {board.waits === "disk" ? (
            <div className="dev-item-body">
              <p className="dev-notice is-bad">
                {t("磁盘可用空间低于保护阈值（{gb} GB），自动开发已暂停。清理已完成任务的编译缓存即可释放数 GB 空间并恢复。", {
                  gb: worker?.disk_gb ?? 5,
                })}
              </p>
              <div className="dev-row">
                <button type="button" className="dev-button is-primary" disabled={busy} onClick={reclaimNow}>
                  {t("一键清理构建缓存并继续")}
                </button>
                <button type="button" className="dev-button" disabled={busy} onClick={() => set({ disk_gb: 5 }, t("已将磁盘保护阈值调整为 5 GB"))}>
                  {t("将磁盘阈值调低到 5 GB")}
                </button>
              </div>
            </div>
          ) : null}
          {overBudget ? (
            <div className="dev-item-body">
              <p className="dev-notice is-bad">
                {t("今日已达到每日用量保护上限（已用 {used} / 上限 {limit} token），自动开发已暂停。", {
                  used: todayTokens.toLocaleString(locale()),
                  limit: dailyCap.toLocaleString(locale()),
                })}
              </p>
              <div className="dev-row">
                <button
                  type="button"
                  className="dev-button is-primary"
                  disabled={busy}
                  onClick={() =>
                    void act(
                      () => runtime.devPost("limits", { tokens_per_day: dailyCap + 10_000_000 }),
                      t("已将每日上限提高 10M token，可以继续开工"),
                    )
                  }
                >
                  {t("每日额度 +10M 并继续")}
                </button>
                <button
                  type="button"
                  className="dev-button"
                  disabled={busy}
                  onClick={() => void act(() => runtime.devPost("limits", { tokens_per_day: 0 }), t("已关闭每日用量保护（不限制）"))}
                >
                  {t("关闭每日限额")}
                </button>
              </div>
            </div>
          ) : null}
          {board.waits === "paused" ? (
            <div className="dev-row">
              <span className="plugins-hint">{t("自动开发当前处于手动暂停状态。")}</span>
              <button type="button" className="dev-button is-primary" disabled={busy} onClick={() => void act(() => runtime.devPost("pause", {}), t("已恢复自动开工"))}>
                <Play size={13} aria-hidden="true" />
                {t("立即恢复自动开工")}
              </button>
            </div>
          ) : null}
          {reclaimNotice ? <p className="dev-notice">{reclaimNotice}</p> : null}
        </section>
      ) : null}
      <section className="plugins-card">
        <h3>{t("每日一键总控")}</h3>
        <p className="plugins-card-intro">
          {t("点一次即可对全部 {count} 个项目跑一轮：拉取最新 Issue、把新 Bug 打包进队列、自动走双 AI 审查与实测，并把结果汇总到下方「待我决策」。", {
            count: board.projects.length,
          })}
        </p>
        <div className="dev-row">
          <button
            type="button"
            className="dev-button is-primary"
            disabled={busy || board.projects.length === 0}
            onClick={() =>
              void act(async () => {
                const got = (await runtime.devPost("run-round", { max_batch: worker?.daily_round_batch || 5 })) as RoundResult;
                setRoundResult(got);
              }, t("已启动全部项目新一轮"))
            }
          >
            <Play size={14} aria-hidden="true" />
            {t("全部项目跑一轮")}
          </button>
          <button
            type="button"
            className="dev-button"
            disabled={busy}
            onClick={() =>
              void act(async () => {
                const got = (await runtime.devPost("report", {})) as { day?: string; path?: string; markdown?: string };
                if (got?.markdown) setReport({ day: got.day ?? "", path: got.path ?? "", markdown: got.markdown });
              }, t("今日日报已生成"))
            }
          >
            {t("生成今日日报")}
          </button>
        </div>
        {roundResult ? (
          roundResult.blocked_by_budget ? (
            <p className="dev-notice is-bad">
              {t("已触发每日用量保护（今日已用 {used} / 上限 {limit} token），本轮未排队新任务。可在下方调高上限或关闭保护。", {
                used: (roundResult.today_tokens ?? 0).toLocaleString(locale()),
                limit: (roundResult.tokens_per_day ?? 0).toLocaleString(locale()),
              })}
            </p>
          ) : (
            <p className="dev-notice">
              {t("本轮已扫描 {checked} 个项目（同步 {collected} 个仓库）：新排队 {batches} 批（共 {packed} 个 Bug），跳过忙碌 {busyCount} 个、已排除 {excludedCount} 个；当前有 {decisions} 项等你决策。", {
                checked: roundResult.projects_checked ?? 0,
                collected: roundResult.collected ?? 0,
                batches: roundResult.batches_queued ?? 0,
                packed: roundResult.items_packed ?? 0,
                busyCount: roundResult.skipped_busy ?? 0,
                excludedCount: roundResult.skipped_excluded ?? 0,
                decisions: roundResult.waiting_decisions ?? 0,
              })}
            </p>
          )
        ) : null}
        {worker ? (
          <div className="dev-limits" style={{ marginTop: 12 }}>
            <label>
              <span>{t("每天定时自动跑全部项目一轮")}</span>
              <input
                type="checkbox"
                checked={Boolean(worker.daily_round_enabled)}
                disabled={busy}
                onChange={(e) => set({ daily_round_enabled: e.target.checked }, e.target.checked ? t("已开启每日自动跑一轮") : t("已关闭每日自动跑一轮"))}
              />
            </label>
            <label>
              <span>{t("每天几点自动开始这一轮")}</span>
              <input
                type="time"
                defaultValue={worker.daily_round_at || "09:00"}
                onBlur={(e) => set({ daily_round_at: e.target.value || "09:00" })}
              />
            </label>
            <label>
              <span>{t("每项目每轮最多打包几个 Bug")}</span>
              <select
                value={worker.daily_round_batch || 5}
                onChange={(e) => set({ daily_round_batch: Number(e.target.value) })}
              >
                {[3, 5, 8, 10].map((n) => (
                  <option key={n} value={n}>
                    {t("{count} 个", { count: n })}
                  </option>
                ))}
              </select>
            </label>
          </div>
        ) : null}
        {worker?.last_round_at ? (
          <p className="plugins-hint">{t("上次跑一轮：{at}", { at: day(worker.last_round_at) })}</p>
        ) : null}
        {board.projects.length > 0 ? (
          <details style={{ marginTop: 8 }}>
            <summary>{t("排除不参与总开关的项目（已排除 {count} 个）", { count: excluded.size })}</summary>
            <div className="dev-row" style={{ flexWrap: "wrap", marginTop: 8 }}>
              {board.projects.map((p) => (
                <label key={p.id} className="dev-inline">
                  <input
                    type="checkbox"
                    checked={excluded.has(p.id)}
                    disabled={busy}
                    onChange={(e) => toggleExclude(p.id, e.target.checked)}
                  />
                  <span>{p.name}</span>
                </label>
              ))}
            </div>
          </details>
        ) : null}
        <UsageProtectionControl
          limit={board.tokens_per_day ?? 0}
          todayTokens={digest?.tokens ?? 0}
          busy={busy}
          onSave={async (tokens_per_day) => {
            await act(
              () => runtime.devPost("limits", { tokens_per_day }),
              tokens_per_day > 0
                ? t("已开启每日用量保护：每天上限 {limit} token", { limit: tokens_per_day.toLocaleString(locale()) })
                : t("已关闭每日用量保护（不限制）"),
            );
          }}
        />
      </section>

      <section className="plugins-card">
        <h3>{t("待我决策（{count}）", { count: decisionTotal })}</h3>
        {decisionTotal === 0 ? (
          <p className="plugins-card-intro">{t("现在没有需要你拍板的事项，所有项目都在自动推进或已处理完毕。")}</p>
        ) : (
          <div className="dev-list">
            {waitingReleases.map((p) => (
              <article key={`rel-${p.id}`} className="dev-item">
                <div className="dev-row" style={{ justifyContent: "space-between", alignItems: "center" }}>
                  <div>
                    <strong>[{p.name}]</strong> {t("发版 {version}", { version: p.release?.version ?? "" })} ·{" "}
                    <span className="plugins-hint">{releaseText(p.release!.state)}</span>
                  </div>
                  <button type="button" className="dev-button is-primary" onClick={() => onOpen(p.id, "release")}>
                    {t("去项目确认发版")}
                  </button>
                </div>
              </article>
            ))}
            {waitingItems.map((item) => {
              const proj = projectMap.get(item.project);
              const onlyHere = Boolean(proj && !proj.repo && !proj.has_remote);
              const actions = itemActions(item, onlyHere);
              const can = (a: string) => actions.includes(a as never);
              const send = (action: string, more: Record<string, unknown> = {}, done?: string) =>
                void act(() => runtime.devPost("item", { id: item.id, action, ...more }), done);
              const holdSummary = item.holds.map((h) => devNoteText(h)).filter(Boolean).join("；");
              const isPr = item.status === "pr";
              const isProposedGoal = item.goal?.state === "proposed" && item.status === "held";
              return (
                <article key={item.id} className="dev-item">
                  <div className="dev-row" style={{ justifyContent: "space-between", alignItems: "baseline" }}>
                    <div>
                      <button type="button" className="link-button" onClick={() => onOpen(item.project)}>
                        [{proj?.name ?? item.project}]
                      </button>{" "}
                      <strong>{item.title}</strong>
                      {item.changed > 0 ? <span className="plugins-hint"> · {t("改了 {count} 个文件", { count: item.changed })}</span> : null}
                    </div>
                    <span className="plugins-hint">
                      {item.waiting && item.asks?.length
                        ? t("等待你批准命令")
                        : isPr && item.pr
                          ? t("草稿 PR #{number}", { number: item.pr })
                          : item.status === "branch"
                            ? t("做好了，等你放进项目")
                            : t("要你看一眼")}
                    </span>
                  </div>
                  {holdSummary ? <p className="plugins-hint">{holdSummary}</p> : null}
                  {item.waiting && item.asks && item.asks.length > 0 ? (
                    <div className="dev-item-body">
                      {item.asks.map((ask, idx) => (
                        <div key={`${ask.request_id ?? idx}`} className="dev-row" style={{ justifyContent: "space-between", alignItems: "center" }}>
                          <span className="plugins-hint">
                            {t("请求执行：")} <code>{ask.target || ask.tool}</code>
                          </span>
                          {onDecide && ask.session_id && ask.request_id ? (
                            <div className="dev-row">
                              <button
                                type="button"
                                className="dev-button is-primary"
                                disabled={busy}
                                onClick={() =>
                                  void act(
                                    () => onDecide(ask.session_id, ask.request_id!, { kind: "approve", remember: false }),
                                    t("已批准继续执行"),
                                  )
                                }
                              >
                                {t("批准继续")}
                              </button>
                              <button
                                type="button"
                                className="dev-button"
                                disabled={busy}
                                onClick={() =>
                                  void act(
                                    () => onDecide(ask.session_id, ask.request_id!, { kind: "reject", reason: t("用户拒绝此操作") }),
                                    t("已拒绝该操作"),
                                  )
                                }
                              >
                                {t("拒绝")}
                              </button>
                            </div>
                          ) : null}
                        </div>
                      ))}
                    </div>
                  ) : null}
                  <div className="dev-row">
                    {isPr && item.url ? (
                      <a href={item.url} target="_blank" rel="noreferrer" className="dev-button is-primary">
                        <ExternalLink size={13} aria-hidden="true" />
                        {t("打开 PR 去合并")}
                      </a>
                    ) : null}
                    {isProposedGoal ? (
                      <button type="button" className="dev-button is-primary" disabled={busy} onClick={() => send("agree", {}, t("已同意，开始按步骤执行"))}>
                        {t("同意，开始做")}
                      </button>
                    ) : null}
                    {can("take") ? (
                      <button type="button" className="dev-button is-primary" disabled={busy} onClick={() => send("take", {}, t("已放进项目文件夹"))}>
                        {t("放进项目文件夹")}
                      </button>
                    ) : null}
                    {can("push") ? (
                      <button type="button" className="dev-button is-primary" disabled={busy} onClick={() => send("push", {}, t("正在推送并开草稿 PR"))}>
                        {t("照样推送")}
                      </button>
                    ) : null}
                    {can("mend") ? (
                      <button type="button" className="dev-button" disabled={busy} onClick={() => send("mend", {}, t("已打回智能体继续修复"))}>
                        {t("让它自己再修")}
                      </button>
                    ) : null}
                    {can("start") && !isProposedGoal ? (
                      <button type="button" className="dev-button is-primary" disabled={busy} onClick={() => send("start", {}, t("已重新排队继续做"))}>
                        {t("继续做")}
                      </button>
                    ) : null}
                    {can("next") ? (
                      <button type="button" className="dev-button is-primary" disabled={busy} onClick={() => send("next", {}, t("开始下一步"))}>
                        {t("做下一步")}
                      </button>
                    ) : null}
                    {can("revise") ? (
                      <button
                        type="button"
                        className="dev-button"
                        disabled={busy}
                        onClick={() => {
                          setReviseId(reviseId === item.id ? null : item.id);
                          setReviseText("");
                        }}
                      >
                        {t("退回重改")}
                      </button>
                    ) : null}
                    {can("dismiss") ? (
                      <button type="button" className="dev-button" disabled={busy} onClick={() => send("dismiss", {}, t("已标为不做"))}>
                        {t("不做")}
                      </button>
                    ) : null}
                    <button type="button" className="link-button" onClick={() => onOpen(item.project)}>
                      {t("进项目看详情")}
                    </button>
                  </div>
                  {reviseId === item.id ? (
                    <div className="dev-row" style={{ marginTop: 6 }}>
                      <input
                        value={reviseText}
                        onChange={(e) => setReviseText(e.target.value)}
                        placeholder={t("告诉它哪里不对、怎么改")}
                        aria-label={t("退回说明")}
                      />
                      <button
                        type="button"
                        className="dev-button is-primary"
                        disabled={busy || !reviseText.trim()}
                        onClick={() => {
                          send("revise", { say: reviseText.trim() }, t("已把修改意见交给智能体"));
                          setReviseId(null);
                          setReviseText("");
                        }}
                      >
                        {t("发给它重改")}
                      </button>
                    </div>
                  ) : null}
                </article>
              );
            })}
          </div>
        )}
      </section>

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
        <div className="dev-row">
          <button
            type="button"
            className="dev-button"
            disabled={busy}
            onClick={() =>
              void act(async () => {
                const got = (await runtime.devPost("report", {})) as { day?: string; path?: string; markdown?: string };
                if (got?.markdown) setReport({ day: got.day ?? "", path: got.path ?? "", markdown: got.markdown });
              }, t("今日日报已生成"))
            }
          >
            {t("生成今日日报")}
          </button>
          {report ? (
            <button type="button" className="dev-button" onClick={() => setReport(null)}>
              {t("收起")}
            </button>
          ) : null}
        </div>
        {report ? (
          <>
            <p className="plugins-hint">{t("已保存到：{path}", { path: report.path })}</p>
            <pre className="dev-output">{report.markdown}</pre>
          </>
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
                className={`dev-button${confirmCacheClear ? " is-primary" : ""}`}
                disabled={busy || room.cache_bytes === 0}
                onClick={() => {
                  if (!confirmCacheClear) {
                    setConfirmCacheClear(true);
                    return;
                  }
                  setConfirmCacheClear(false);
                  void act(() => runtime.devPost("clean", { cache: true }), t("已清掉编译缓存")).then(measure);
                }}
              >
                {confirmCacheClear ? t("再点一次确认清掉缓存") : t("清掉编译缓存")}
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
          t("无论哪一种，发版和回复用户都要你点。合并由谁定，在项目设置里选。"),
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
  const releasePolicy = profile.release ?? {
    tag: "v{version}",
    tag_first: false,
    most_mb: 0,
    bump_type: "patch",
    require_new_commits: true,
    min_hour: null,
    release_paths: [],
    include_app_store: false,
    include_china_mirrors: false,
    include_website: false,
    after: [],
  };
  const setReleasePolicy = (patch: Partial<NonNullable<DevProfile["release"]>>) =>
    setProfile({ ...profile, release: { ...releasePolicy, ...patch } });
  const hasPlatformEnabled = (id: string) => profile.platforms.some((p) => p.id === id && p.enabled && !p.paused);
  const togglePlatform = (id: string, on: boolean) => {
    const exists = profile.platforms.some((p) => p.id === id);
    if (exists) {
      setProfile({ ...profile, platforms: profile.platforms.map((p) => (p.id === id ? { ...p, enabled: on, paused: !on } : p)) });
    } else if (on) {
      const blank = { id, enabled: true, paused: false, build: "", workflow: "", files: [], secrets: [], publish: "", checksum: true, queue_check: "" };
      setProfile({ ...profile, platforms: [...profile.platforms, blank] });
    }
  };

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
            {p.id === "ios" || p.id === "macos-mas" ? (
              <label className="dev-inline">
                <input
                  type="checkbox"
                  checked={p.queue_check === "auto"}
                  onChange={(e) => platform(p.id, { queue_check: e.target.checked ? "auto" : "" })}
                />
                <span>{t("商店审核中自动跳过（不撞车）")}</span>
              </label>
            ) : null}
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
      <h4>{t("发版策略")}</h4>
      <div className="plugins-config-grid">
        <label className="plugins-setting">
          <span className="plugins-setting-label">{t("新版本由谁准备")}</span>
          <select value={releasePolicy.prepare ?? ""} onChange={(e) => setReleasePolicy({ prepare: e.target.value as "" | "agent" | "me" })}>
            <option value="">{t("跟着权限：完全权限由智能体准备，其余由我")}</option>
            <option value="agent">{t("智能体准备好，我点一下公开")}</option>
            <option value="me">{t("我自己一步步来")}</option>
          </select>
          <span className="plugins-hint">{t("要先填好测试命令，并至少有一个能打包的平台。第一个版本由你自己发。下面几项只管自动准备的。")}</span>
        </label>
        <label className="plugins-setting">
          <span className="plugins-setting-label">{t("版本号策略")}</span>
          <select value={releasePolicy.bump_type || "patch"} onChange={(e) => setReleasePolicy({ bump_type: e.target.value as "patch" | "minor" | "manual" })}>
            <option value="patch">{t("自动升补丁版 (patch)")}</option>
            <option value="minor">{t("升功能版 (minor)")}</option>
            <option value="manual">{t("每次手动指定")}</option>
          </select>
        </label>
        <label className="plugins-setting">
          <span className="plugins-setting-label">{t("每日最早发版时间")}</span>
          <select
            value={releasePolicy.min_hour ?? ""}
            onChange={(e) => setReleasePolicy({ min_hour: e.target.value === "" ? null : Number(e.target.value) })}
          >
            <option value="">{t("不限时间")}</option>
            <option value="16">{t("16:00 之后")}</option>
            <option value="18">{t("18:00 之后")}</option>
            <option value="20">{t("20:00 之后")}</option>
            <option value="22">{t("22:00 之后")}</option>
          </select>
          <span className="plugins-hint">{t("把白天修好的多个改动攒成一版发，避免一天频繁发多个小版本。")}</span>
        </label>
        <label className="plugins-setting">
          <span className="plugins-setting-label">{t("触发发版的代码路径")}</span>
          <input
            defaultValue={(releasePolicy.release_paths ?? []).join(", ")}
            onChange={(e) => setReleasePolicy({ release_paths: e.target.value.split(/[,，\s]+/).filter(Boolean) })}
            placeholder="app/, mcp-server/, web-clipper/"
          />
          <span className="plugins-hint">{t("仅当这些目录下有新改动时才发版；只改文档或官网不会误升版本号。")}</span>
        </label>
        <div className="plugins-setting" role="group" aria-label={t("发版提交渠道")}>
          <span className="plugins-setting-label">{t("发版提交渠道")}</span>
          <div className="dev-row">
            <label className="dev-inline">
              <input type="checkbox" checked={hasPlatformEnabled("macos-dmg")} onChange={(e) => togglePlatform("macos-dmg", e.target.checked)} />
              <span>{t("提交 macOS (DMG)")}</span>
            </label>
            <label className="dev-inline">
              <input
                type="checkbox"
                checked={Boolean(releasePolicy.include_app_store) && hasPlatformEnabled("macos-mas")}
                onChange={(e) => {
                  togglePlatform("macos-mas", e.target.checked);
                  if (e.target.checked) setReleasePolicy({ include_app_store: true });
                }}
              />
              <span>{t("提交 Mac App Store")}</span>
            </label>
            <label className="dev-inline">
              <input
                type="checkbox"
                checked={Boolean(releasePolicy.include_app_store) && hasPlatformEnabled("ios")}
                onChange={(e) => {
                  togglePlatform("ios", e.target.checked);
                  if (e.target.checked) setReleasePolicy({ include_app_store: true });
                }}
              />
              <span>{t("提交 iOS")}</span>
            </label>
            <label className="dev-inline">
              <input type="checkbox" checked={hasPlatformEnabled("android")} onChange={(e) => togglePlatform("android", e.target.checked)} />
              <span>{t("提交 Android")}</span>
            </label>
            <label className="dev-inline">
              <input type="checkbox" checked={Boolean(releasePolicy.include_china_mirrors)} onChange={(e) => setReleasePolicy({ include_china_mirrors: e.target.checked })} />
              <span>{t("同步国内镜像")}</span>
            </label>
            <label className="dev-inline">
              <input type="checkbox" checked={Boolean(releasePolicy.include_website)} onChange={(e) => setReleasePolicy({ include_website: e.target.checked })} />
              <span>{t("发版后更新官网")}</span>
            </label>
          </div>
          <span className="plugins-hint">{t("可随时勾选或取消 iOS / Mac App Store / macOS DMG / Android / 官网与国内镜像；审核中渠道不会阻塞其他端。")}</span>
        </div>
      </div>
      <div className="dev-row">
        <button type="button" className="dev-button is-primary" disabled={busy} onClick={() => void save(whole)}>
          {t("保存")}
        </button>
        <button type="button" className="dev-button" onClick={() => setRaw(raw === null ? JSON.stringify(whole(), null, 2) : null)}>
          {raw === null ? t("看全部（JSON）") : t("收起")}
        </button>
        <button type="button" className="dev-button" disabled={busy} onClick={() => void act(() => runtime.devPost("export", { id: project.id }), t("正在准备，做好会开一个草稿 PR"))}>
          {t("把规矩写进仓库")}
        </button>
      </div>
      {raw !== null ? (
        <>
          <p className="plugins-hint">{t("其他电脑（hosts）、相关项目（companions）、发版后的步骤（release.after）在这里改。不要写密钥。")}</p>
          <textarea rows={18} value={raw} onChange={(e) => setRaw(e.target.value)} aria-label="JSON" spellCheck={false} />
          <button type="button" className="dev-button dev-cancel" disabled={busy} onClick={() => void save(() => JSON.parse(raw) as DevProfile)}>
            {t("保存 JSON")}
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
  const [review, setReview] = useState<"" | "on">(project.review ?? "on");
  const [reviewer, setReviewer] = useState(project.reviewer ?? "");
  const [functionalReview, setFunctionalReview] = useState<"" | "on">(project.functional_review ?? "on");
  const [functionalReviewer, setFunctionalReviewer] = useState(project.functional_reviewer ?? "");
  const [level, setLevel] = useState<"look" | "">("");
  const [auto, setAuto] = useState(false);
  const [budget, setBudget] = useState(0);
  const [shipMacDmg, setShipMacDmg] = useState<boolean | null>(null);
  const [shipMacMas, setShipMacMas] = useState<boolean | null>(null);
  const [shipIos, setShipIos] = useState<boolean | null>(null);
  const [shipAndroid, setShipAndroid] = useState<boolean | null>(null);
  // 没动过的跟着认出来的走。
  const found = (id: string) => Boolean(got?.profile?.platforms.some((p) => p.id === id && p.enabled && !p.paused));
  const [shipMirrors, setShipMirrors] = useState(false);
  const [shipWebsite, setShipWebsite] = useState(false);
  const { got } = useAsked<{ profile: DevProfile }>(() => runtime.devPost("profile", { id: project.id }), `${project.id}${project.health?.at ?? ""}`);
  const usable = (board.agents ?? []).filter((a) => a.usable && a.allowed);
  const titles = [t("看看认得对不对"), t("谁来做"), t("做到哪一步")];

  async function finish() {
    const ok = await act(async () => {
      await runtime.devPost("project/save", {
        id: project.id,
        test,
        agent,
        review,
        reviewer,
        functional_review: functionalReview,
        functional_reviewer: functionalReviewer,
        level,
        tokens_per_day: budget,
        ...(auto ? { auto: { schedule: { kind: "daily", time: "22:00" }, label: "agent", most: 2 } } : {}),
      });
      if (got?.profile) {
        const nextPlatforms = [...got.profile.platforms];
        const setPlat = (id: string, on: boolean) => {
          const idx = nextPlatforms.findIndex((p) => p.id === id);
          if (idx >= 0) {
            nextPlatforms[idx] = { ...nextPlatforms[idx], enabled: on, paused: !on };
          } else if (on) {
            nextPlatforms.push({ id, enabled: true, paused: false, build: "", workflow: "", files: [], secrets: [], publish: "", checksum: true, queue_check: "" });
          }
        };
        if (shipMacDmg !== null) setPlat("macos-dmg", shipMacDmg);
        if (shipMacMas !== null) setPlat("macos-mas", shipMacMas);
        if (shipIos !== null) setPlat("ios", shipIos);
        if (shipAndroid !== null) setPlat("android", shipAndroid);
        const baseRel = got.profile.release ?? { tag: "v{version}", tag_first: false, most_mb: 0, after: [] };
        await runtime.devPost("profile/save", {
          id: project.id,
          profile: {
            ...got.profile,
            platforms: nextPlatforms,
            release: {
              ...baseRel,
              include_app_store: (shipMacMas ?? found("macos-mas")) || (shipIos ?? found("ios")),
              include_china_mirrors: shipMirrors,
              include_website: shipWebsite,
            },
          },
        });
      }
    }, t("好了，可以开始了"));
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
          <label className="plugins-setting">
            <span className="plugins-setting-label">{t("代码 Review（双 AI 静态审查）")}</span>
            <select value={review} onChange={(e) => setReview(e.target.value as "" | "on")}>
              <option value="on">{t("开启：改完由第二个 AI 审查 git diff，有问题自动打回修复")}</option>
              <option value="">{t("关闭")}</option>
            </select>
            {review === "on" ? <AgentPicker agents={board.agents ?? []} value={reviewer} empty={t("自动选第二个可用的 AI")} onChange={setReviewer} /> : null}
          </label>
          <label className="plugins-setting">
            <span className="plugins-setting-label">{t("功能 Review（双 AI 实测 Debug）")}</span>
            <select value={functionalReview} onChange={(e) => setFunctionalReview(e.target.value as "" | "on")}>
              <option value="on">{t("开启：代码 Review 通过后，由第二个 AI 驱动 Unzoo 实测交互，失败自动打回 Debug")}</option>
              <option value="">{t("关闭")}</option>
            </select>
            {functionalReview === "on" ? (
              <AgentPicker agents={board.agents ?? []} value={functionalReviewer} empty={t("自动选第二个可用的 AI")} onChange={setFunctionalReviewer} />
            ) : null}
          </label>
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
          <div className="plugins-setting" role="group" aria-label={t("发版提交渠道")}>
            <span className="plugins-setting-label">{t("发版提交渠道")}</span>
            <div className="dev-row">
              <label className="dev-inline">
                <input type="checkbox" checked={shipMacDmg ?? found("macos-dmg")} onChange={(e) => setShipMacDmg(e.target.checked)} />
                <span>{t("提交 macOS (DMG)")}</span>
              </label>
              <label className="dev-inline">
                <input type="checkbox" checked={shipMacMas ?? found("macos-mas")} onChange={(e) => setShipMacMas(e.target.checked)} />
                <span>{t("提交 Mac App Store")}</span>
              </label>
              <label className="dev-inline">
                <input type="checkbox" checked={shipIos ?? found("ios")} onChange={(e) => setShipIos(e.target.checked)} />
                <span>{t("提交 iOS")}</span>
              </label>
              <label className="dev-inline">
                <input type="checkbox" checked={shipAndroid ?? found("android")} onChange={(e) => setShipAndroid(e.target.checked)} />
                <span>{t("提交 Android")}</span>
              </label>
              <label className="dev-inline">
                <input type="checkbox" checked={shipMirrors} onChange={(e) => setShipMirrors(e.target.checked)} />
                <span>{t("同步国内镜像")}</span>
              </label>
              <label className="dev-inline">
                <input type="checkbox" checked={shipWebsite} onChange={(e) => setShipWebsite(e.target.checked)} />
                <span>{t("发版后更新官网")}</span>
              </label>
            </div>
          </div>
          <label className="plugins-setting">
            <span className="plugins-setting-label">{t("这个项目一天最多用多少 token")}</span>
            <input type="number" min={0} value={budget} onChange={(e) => setBudget(Number(e.target.value))} />
            <span className="plugins-hint">{t("0 是不限。")}</span>
          </label>
          <p className="plugins-hint">{t("无论哪一种，发版和回复用户都要你点。合并由谁定，在项目设置里选。")}</p>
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
