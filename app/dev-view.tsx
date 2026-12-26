"use client";

import {
  ClipboardPaste,
  ExternalLink,
  FolderGit2,
  FolderOpen,
  FolderPlus,
  GitPullRequest,
  ListChecks,
  MessageSquare,
  Play,
  RefreshCw,
  Settings2,
  Trash2,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { locale, t } from "./i18n";
import { inDesktopApp, pickFolder } from "./lib/core-connection";
import {
  devErrorText,
  devNoteText,
  groupItems,
  itemActions,
  needsYou,
  type DevAction,
  type DevBoard,
  type DevItem,
  type DevProject,
} from "./lib/dev-work";
import type { RuntimeTaskPort } from "./lib/provider";
import type { RuntimeSchedule } from "./lib/runtime-tasks";

type Port = Pick<RuntimeTaskPort, "dev" | "devPost">;
type Act = (what: () => Promise<unknown>, done?: string) => Promise<boolean>;

/** 写代码的：自带的命令行能关掉，每一步都经过 Nissewyn 的那几个。 */
const WORKERS: { id: string; label: string }[] = [
  { id: "claude-code", label: "Claude Code" },
  { id: "codex-cli", label: "Codex" },
  { id: "opencode", label: "OpenCode" },
  { id: "api", label: "API Model (BYOK)" },
];
/** 读反馈的：能一个工具都不带地启动的那几个。 */
const READERS = WORKERS.filter((agent) => agent.id === "claude-code" || agent.id === "api");

function kindLabel(kind: DevItem["kind"]): string {
  if (kind === "bug") return t("问题");
  if (kind === "request") return t("需求");
  if (kind === "question") return t("疑问");
  return t("其他");
}

function statusLabel(item: DevItem): string {
  switch (item.status) {
    case "queued":
      return t("排队中");
    case "working":
      return item.waiting ? t("等你确认") : t("智能体正在处理");
    case "checking":
      return t("正在检查和提交");
    case "held":
      return t("要你看一眼");
    case "failed":
      return t("没有做成");
    case "branch":
      return item.pushed ? t("已推送分支") : t("已提交到本地分支");
    case "pr":
      return t("草稿 PR #{number}", { number: item.pr ?? "" });
    case "done":
      return t("已合并");
    case "dismissed":
      return t("不做");
    default:
      return t("待选");
  }
}

function when(at: string | null | undefined): string {
  const time = at ? Date.parse(at) : NaN;
  if (Number.isNaN(time)) return "";
  return new Date(time).toLocaleString(locale(), { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" });
}

/**
 * 开发维护：替你看着几个代码项目。
 *
 * 按时间表收集 GitHub 上的 Issue，加上你粘贴进来的群聊反馈，整理成清单；你勾选要做的，智能体
 * 在单独的工作副本里改，测试通过后开草稿 PR。合并永远由你来点。
 */
export function DevView({
  runtime,
  notify,
  onOpenTask,
  onOpenConnectors,
}: {
  runtime: Port;
  notify: (message: string) => void;
  onOpenTask: (taskId: string) => void;
  onOpenConnectors: () => void;
}) {
  const [board, setBoard] = useState<DevBoard | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [tab, setTab] = useState<"list" | "settings">("list");
  const [adding, setAdding] = useState(false);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      setBoard(await runtime.dev());
      setError(null);
    } catch (failure) {
      setError(devErrorText(failure));
    }
  }, [runtime]);

  useEffect(() => {
    const first = window.setTimeout(() => void load(), 0);
    const timer = window.setInterval(() => {
      if (document.visibilityState === "visible") void load();
    }, 3000);
    return () => {
      window.clearTimeout(first);
      window.clearInterval(timer);
    };
  }, [load]);

  const act: Act = useCallback(
    async (what, done) => {
      setBusy(true);
      try {
        await what();
        if (done) notify(done);
        await load();
        return true;
      } catch (failure) {
        notify(t("没有做成：{error}", { error: devErrorText(failure) }));
        return false;
      } finally {
        setBusy(false);
      }
    },
    [load, notify],
  );

  const projects = board?.projects ?? [];
  const project = projects.find((p) => p.id === selected) ?? projects[0] ?? null;
  const items = useMemo(() => (board?.items ?? []).filter((i) => i.project === project?.id), [board, project?.id]);
  const showAdd = adding || (board !== null && projects.length === 0);

  return (
    <section className="plugins-view dev-view" aria-label={t("开发维护")}>
      <aside className="plugins-list">
        <div className="plugins-list-header">
          <span>{t("项目")}</span>
        </div>
        {error ? <p className="plugins-error">{error}</p> : null}
        {projects.map((p) => {
          const mine = (board?.items ?? []).filter((i) => i.project === p.id);
          const running = mine.filter((i) => i.status === "working" || i.status === "checking").length;
          const waiting = mine.filter(needsYou).length;
          return (
            <button
              type="button"
              key={p.id}
              className={`plugins-item${!showAdd && project?.id === p.id ? " is-active" : ""}`}
              onClick={() => {
                setSelected(p.id);
                setAdding(false);
                setTab("list");
              }}
            >
              <span className="plugins-item-icon">
                <FolderGit2 size={15} aria-hidden="true" />
              </span>
              <span className="plugins-item-text">
                <span className="plugins-item-name">{p.name}</span>
                <span className="plugins-item-state">
                  <i className={`plugins-dot is-${p.error || p.folder_missing ? "failed" : running || p.preparing ? "running" : "off"}`} />
                  {p.preparing
                    ? t("正在下载")
                    : running
                      ? t("{count} 项进行中", { count: running })
                      : waiting
                        ? t("{count} 项等你", { count: waiting })
                        : t("空闲")}
                </span>
              </span>
            </button>
          );
        })}
        {projects.length > 0 ? (
          <button type="button" className="plugins-add-open" onClick={() => setAdding(true)}>
            <FolderPlus size={14} aria-hidden="true" />
            {t("添加项目")}
          </button>
        ) : null}
        {board && projects.length > 0 ? (
          <div className="dev-limits">
            <Limit
              label={t("所有项目最多同时做")}
              value={board.max_running}
              most={10}
              onChange={(n) => void act(() => runtime.devPost("limits", { max_running: n }))}
            />
            <Limit
              label={t("每个项目最多同时做")}
              value={board.max_per_project}
              most={5}
              onChange={(n) => void act(() => runtime.devPost("limits", { max_per_project: n }))}
            />
          </div>
        ) : null}
      </aside>

      <div className="plugins-main">
        {showAdd ? (
          <AddProject
            runtime={runtime}
            busy={busy}
            act={act}
            notify={notify}
            onAdded={(id) => {
              setSelected(id);
              setAdding(false);
              setTab("list");
            }}
            onCancel={projects.length > 0 ? () => setAdding(false) : undefined}
          />
        ) : project && board ? (
          <>
            <header className="plugins-header">
              <div className="plugins-title">
                <h2>{project.name}</h2>
                {project.repo ? (
                  <a className="dev-repo" href={`https://github.com/${project.repo}`} target="_blank" rel="noreferrer">
                    {project.repo}
                  </a>
                ) : null}
              </div>
              <nav className="plugins-tabs" aria-label={project.name}>
                <button type="button" className={tab === "list" ? "is-active" : ""} onClick={() => setTab("list")}>
                  <ListChecks size={14} aria-hidden="true" />
                  {t("清单")}
                </button>
                <button type="button" className={tab === "settings" ? "is-active" : ""} onClick={() => setTab("settings")}>
                  <Settings2 size={14} aria-hidden="true" />
                  {t("设置")}
                </button>
              </nav>
              <div className="plugins-actions">
                <button
                  type="button"
                  disabled={busy || project.preparing || project.collecting}
                  onClick={() => void act(() => runtime.devPost("collect", { id: project.id }))}
                >
                  <RefreshCw size={14} aria-hidden="true" className={project.collecting ? "is-spinning" : undefined} />
                  {project.repo ? t("现在收集") : t("重新整理")}
                </button>
              </div>
            </header>
            <Notices project={project} connected={board.github_connected} onOpenConnectors={onOpenConnectors} onOpenTask={onOpenTask} />
            {tab === "list" ? (
              <ItemList key={project.id} project={project} items={items} runtime={runtime} busy={busy} act={act} onOpenTask={onOpenTask} />
            ) : (
              <ProjectSettings key={project.id} project={project} runtime={runtime} busy={busy} act={act} />
            )}
          </>
        ) : null}
      </div>
    </section>
  );
}

function Limit({ label, value, most, onChange }: { label: string; value: number; most: number; onChange: (n: number) => void }) {
  return (
    <label>
      <span>{label}</span>
      <select value={value} onChange={(event) => onChange(Number(event.target.value))}>
        {Array.from({ length: most }, (_, i) => i + 1).map((n) => (
          <option key={n} value={n}>
            {n}
          </option>
        ))}
      </select>
    </label>
  );
}

function AddProject({
  runtime,
  busy,
  act,
  notify,
  onAdded,
  onCancel,
}: {
  runtime: Port;
  busy: boolean;
  act: Act;
  notify: (message: string) => void;
  onAdded: (id: string) => void;
  onCancel?: () => void;
}) {
  const [folder, setFolder] = useState("");
  const [github, setGithub] = useState("");
  const [into, setInto] = useState("");

  async function choose(start: string, take: (picked: string) => void) {
    try {
      const picked = await pickFolder(start);
      if (picked) take(picked);
    } catch (failure) {
      notify(t("没能打开文件夹选择：{error}", { error: devErrorText(failure) }));
    }
  }

  async function add(body: Record<string, unknown>) {
    let id = "";
    const ok = await act(async () => {
      const made = await runtime.devPost("project/add", { ...body, lang: locale() });
      id = String(made.id ?? "");
    });
    if (ok) onAdded(id);
  }

  return (
    <div className="plugins-settings">
      <section className="plugins-card">
        <h3>{t("让智能体替你维护代码项目")}</h3>
        <p className="plugins-card-intro">
          {t("它定时收集 GitHub 上的 Issue 和你粘贴的群聊反馈，整理成清单。你勾选要做的，智能体改好、跑过测试，再开一个草稿 PR 给你看。合并、发布和回复用户都由你来做。")}
        </p>
      </section>
      <form
        className="plugins-card"
        onSubmit={(event) => {
          event.preventDefault();
          if (folder.trim()) void add({ path: folder.trim() });
        }}
      >
        <h3>{t("代码已经在这台电脑上")}</h3>
        <p className="plugins-card-intro">
          {t("选项目的文件夹，GitHub 仓库会自动认出来。智能体在单独的工作副本里改，不动你文件夹里正在写的东西。")}
        </p>
        <div className="dev-row">
          <input value={folder} onChange={(e) => setFolder(e.target.value)} placeholder={t("项目文件夹的路径")} aria-label={t("项目文件夹的路径")} />
          {inDesktopApp() ? (
            <button
              type="button"
              className="dev-button"
              disabled={busy}
              onClick={() =>
                void choose(folder, (picked) => {
                  setFolder(picked);
                  void add({ path: picked });
                })
              }
            >
              <FolderOpen size={14} aria-hidden="true" />
              {t("选择文件夹…")}
            </button>
          ) : null}
          <button type="submit" className="dev-button is-primary" disabled={busy || !folder.trim()}>
            {t("添加")}
          </button>
        </div>
      </form>
      <form
        className="plugins-card"
        onSubmit={(event) => {
          event.preventDefault();
          if (github.trim() && into.trim()) void add({ github: github.trim(), path: into.trim() });
        }}
      >
        <h3>{t("代码只在 GitHub 上")}</h3>
        <p className="plugins-card-intro">{t("填仓库地址，再选一个存放的位置，会下载到那里。")}</p>
        <div className="dev-row">
          <input value={github} onChange={(e) => setGithub(e.target.value)} placeholder="https://github.com/owner/name" aria-label={t("GitHub 仓库地址")} />
        </div>
        <div className="dev-row">
          <input value={into} onChange={(e) => setInto(e.target.value)} placeholder={t("放在哪个文件夹里")} aria-label={t("放在哪个文件夹里")} />
          {inDesktopApp() ? (
            <button type="button" className="dev-button" disabled={busy} onClick={() => void choose(into, setInto)}>
              <FolderOpen size={14} aria-hidden="true" />
              {t("选择文件夹…")}
            </button>
          ) : null}
          <button type="submit" className="dev-button is-primary" disabled={busy || !github.trim() || !into.trim()}>
            {t("下载并添加")}
          </button>
        </div>
      </form>
      {onCancel ? (
        <button type="button" className="dev-button dev-cancel" onClick={onCancel}>
          {t("取消")}
        </button>
      ) : null}
    </div>
  );
}

function Notices({
  project,
  connected,
  onOpenConnectors,
  onOpenTask,
}: {
  project: DevProject;
  connected: boolean;
  onOpenConnectors: () => void;
  onOpenTask: (taskId: string) => void;
}) {
  return (
    <>
      {project.folder_missing ? <p className="dev-notice is-bad">{t("找不到项目文件夹：{path}", { path: project.path })}</p> : null}
      {project.error ? (
        <p className="dev-notice is-bad">
          {devNoteText(project.error)}
          {project.error.code === "reading" ? (
            <button type="button" className="link-button" onClick={() => onOpenTask(project.reading_task)}>
              {t("看它的对话")}
            </button>
          ) : null}
        </p>
      ) : null}
      {project.repo && !connected ? (
        <p className="dev-notice">
          {t("还没连接 GitHub：公开仓库的 Issue 能读，但不能替你开草稿 PR，私有仓库也读不到。")}
          <button type="button" className="link-button" onClick={onOpenConnectors}>
            {t("去连接 GitHub")}
          </button>
        </p>
      ) : null}
      {project.reading.length > 0 ? (
        <p className="dev-notice">
          {t("正在整理 {count} 条反馈…", { count: project.reading.length })}
          <button type="button" className="link-button" onClick={() => onOpenTask(project.reading_task)}>
            {t("看它的对话")}
          </button>
        </p>
      ) : null}
    </>
  );
}

function ItemList({
  project,
  items,
  runtime,
  busy,
  act,
  onOpenTask,
}: {
  project: DevProject;
  items: DevItem[];
  runtime: Port;
  busy: boolean;
  act: Act;
  onOpenTask: (taskId: string) => void;
}) {
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set());
  const [pasted, setPasted] = useState("");
  const [pasting, setPasting] = useState(false);
  const [showEnded, setShowEnded] = useState(false);
  const groups = groupItems(items);
  // 勾选过、但已经不在待选里的不算。
  const chosen = groups.listed.filter((i) => picked.has(i.id));

  const card = (item: DevItem) => (
    <ItemCard
      key={item.id}
      item={item}
      runtime={runtime}
      busy={busy}
      act={act}
      onOpenTask={onOpenTask}
      picked={item.status === "listed" ? picked.has(item.id) : undefined}
      onPick={(on) =>
        setPicked((before) => {
          const next = new Set(before);
          if (on) next.add(item.id);
          else next.delete(item.id);
          return next;
        })
      }
    />
  );

  async function startChosen() {
    await act(async () => {
      for (const item of chosen) await runtime.devPost("item", { id: item.id, action: "start" });
    }, t("{count} 项已排队", { count: chosen.length }));
    setPicked(new Set());
  }

  return (
    <div className="dev-list">
      {pasting ? (
        <form
          className="plugins-card"
          onSubmit={async (event) => {
            event.preventDefault();
            const ok = await act(() => runtime.devPost("paste", { project: project.id, text: pasted }), t("收到了，正在整理"));
            if (ok) {
              setPasted("");
              setPasting(false);
            }
          }}
        >
          <h3>{t("粘贴反馈")}</h3>
          <p className="plugins-card-intro">
            {t("把微信群、钉钉群里的聊天直接复制进来，多少都行。会和 Issue 一起整理、合并重复的；谁说的、联系方式不会写进清单。")}
          </p>
          <textarea autoFocus rows={7} value={pasted} onChange={(e) => setPasted(e.target.value)} aria-label={t("粘贴反馈")} />
          <div className="dev-row">
            <button type="submit" className="dev-button is-primary" disabled={busy || !pasted.trim()}>
              {t("整理进清单")}
            </button>
            <button type="button" className="dev-button" onClick={() => setPasting(false)}>
              {t("取消")}
            </button>
          </div>
        </form>
      ) : (
        <div className="dev-row dev-toolbar">
          <button type="button" className="dev-button" onClick={() => setPasting(true)}>
            <ClipboardPaste size={14} aria-hidden="true" />
            {t("粘贴群聊反馈")}
          </button>
          <span className="plugins-hint">
            {project.collected_at ? t("上次收集：{when}", { when: when(project.collected_at) }) : null}
            {project.pulls.length > 0 ? ` · ${t("{count} 个 PR 开着", { count: project.pulls.length })}` : null}
          </span>
        </div>
      )}

      {groups.attention.length > 0 ? (
        <section>
          <h3>{t("等你处理")}</h3>
          {groups.attention.map(card)}
        </section>
      ) : null}

      <section>
        <h3>
          {t("待选")}
          {chosen.length > 0 ? (
            <button type="button" className="dev-button is-primary" disabled={busy} onClick={() => void startChosen()}>
              <Play size={13} aria-hidden="true" />
              {t("开始做这 {count} 项", { count: chosen.length })}
            </button>
          ) : null}
        </h3>
        {groups.listed.length > 0 ? (
          groups.listed.map(card)
        ) : (
          <p className="plugins-empty">
            {project.unread > 0 || project.collecting
              ? t("还在整理，整理好的会出现在这里。")
              : project.repo
                ? t("没有待选的。点「现在收集」读 GitHub 上的 Issue，或者粘贴群聊反馈。")
                : t("没有待选的。粘贴群聊反馈，整理好的会出现在这里。")}
          </p>
        )}
      </section>

      {groups.active.length > 0 ? (
        <section>
          <h3>{t("进行中")}</h3>
          {groups.active.map(card)}
        </section>
      ) : null}

      {groups.delivered.length > 0 ? (
        <section>
          <h3>{t("做好了，等你合并")}</h3>
          {groups.delivered.map(card)}
        </section>
      ) : null}

      {groups.ended.length > 0 ? (
        <section>
          <h3>
            <button type="button" className="link-button" onClick={() => setShowEnded(!showEnded)}>
              {showEnded ? t("收起已结束的") : t("已结束的 {count} 项", { count: groups.ended.length })}
            </button>
          </h3>
          {showEnded ? groups.ended.map(card) : null}
        </section>
      ) : null}
    </div>
  );
}

function ItemCard({
  item,
  runtime,
  busy,
  act,
  onOpenTask,
  picked,
  onPick,
}: {
  item: DevItem;
  runtime: Port;
  busy: boolean;
  act: Act;
  onOpenTask: (taskId: string) => void;
  /** 待选的才能勾。 */
  picked?: boolean;
  onPick: (on: boolean) => void;
}) {
  const [open, setOpen] = useState(false);
  const [editing, setEditing] = useState<{ title: string; brief: string } | null>(null);
  const [revising, setRevising] = useState<string | null>(null);
  const [diff, setDiff] = useState<{ text: string; truncated: boolean } | null>(null);
  const actions = itemActions(item);
  const can = (action: DevAction) => actions.includes(action);
  const send = (action: DevAction, more: Record<string, unknown> = {}, done?: string) =>
    act(() => runtime.devPost("item", { id: item.id, action, ...more }), done);

  async function toggleDiff() {
    if (diff) {
      setDiff(null);
      return;
    }
    await act(async () => {
      const got = await runtime.devPost("diff", { id: item.id });
      setDiff({ text: String(got.diff ?? ""), truncated: got.truncated === true });
    });
  }

  return (
    <article className={`dev-item is-${item.status}`}>
      <div className="dev-item-head">
        {picked !== undefined ? (
          <input type="checkbox" checked={picked} onChange={(e) => onPick(e.target.checked)} aria-label={t("选中 {title}", { title: item.title })} />
        ) : null}
        <button type="button" className="dev-item-title" aria-expanded={open} onClick={() => setOpen(!open)}>
          <span className={`dev-kind is-${item.kind}`}>{kindLabel(item.kind)}</span>
          {item.urgent ? <span className="dev-kind is-urgent">{t("紧急")}</span> : null}
          <strong>{item.title}</strong>
        </button>
        <span className="dev-item-status">{statusLabel(item)}</span>
      </div>

      {item.error ? <p className="dev-item-why is-bad">{devNoteText(item.error)}</p> : null}
      {item.holds.map((hold) => (
        <p key={hold.code} className="dev-item-why">
          {devNoteText(hold)}
        </p>
      ))}

      {open && !editing ? (
        <div className="dev-item-body">
          <p className="dev-brief">{item.brief || t("没有说明")}</p>
          {picked !== undefined ? <p className="plugins-hint">{t("标题和说明会写进 PR，仓库公开的话谁都能看到。")}</p> : null}
          {item.reply ? (
            <details>
              <summary>{t("智能体说")}</summary>
              <p className="dev-brief">{item.reply}</p>
            </details>
          ) : null}
          {item.test_output ? (
            <details>
              <summary>{item.test === "passed" ? t("测试通过了") : t("测试没通过")}</summary>
              <pre>{item.test_output}</pre>
            </details>
          ) : null}
          <details>
            <summary>{t("来自 {count} 条反馈", { count: item.sources.length })}</summary>
            {item.sources.map((source) => (
              <div key={source.key} className="dev-source">
                {source.url.startsWith("https://") ? (
                  <a href={source.url} target="_blank" rel="noreferrer">
                    #{source.key.replace("issue-", "")}
                  </a>
                ) : (
                  <span>{t("粘贴的反馈")}</span>
                )}
                <p>{source.text}</p>
              </div>
            ))}
          </details>
        </div>
      ) : null}

      {editing ? (
        <form
          className="dev-item-body"
          onSubmit={async (event) => {
            event.preventDefault();
            if (await send("save", editing)) setEditing(null);
          }}
        >
          <input value={editing.title} onChange={(e) => setEditing({ ...editing, title: e.target.value })} aria-label={t("标题")} />
          <textarea rows={6} value={editing.brief} onChange={(e) => setEditing({ ...editing, brief: e.target.value })} aria-label={t("说明")} />
          <div className="dev-row">
            <button type="submit" className="dev-button is-primary" disabled={busy || !editing.title.trim()}>
              {t("保存")}
            </button>
            <button type="button" className="dev-button" onClick={() => setEditing(null)}>
              {t("取消")}
            </button>
          </div>
        </form>
      ) : null}

      {revising !== null ? (
        <form
          className="dev-item-body"
          onSubmit={async (event) => {
            event.preventDefault();
            if (await send("revise", { say: revising }, t("交回给智能体了"))) setRevising(null);
          }}
        >
          <textarea
            autoFocus
            rows={3}
            value={revising}
            onChange={(e) => setRevising(e.target.value)}
            placeholder={t("要改什么，或者回答它的问题")}
            aria-label={t("要改什么，或者回答它的问题")}
          />
          <div className="dev-row">
            <button type="submit" className="dev-button is-primary" disabled={busy || !revising.trim()}>
              {t("交给智能体")}
            </button>
            <button type="button" className="dev-button" onClick={() => setRevising(null)}>
              {t("取消")}
            </button>
          </div>
        </form>
      ) : null}

      {diff ? (
        <>
          <pre className="dev-diff">
            {diff.text.split("\n").map((line, index) => (
              <span key={index} className={line.startsWith("+") ? "is-added" : line.startsWith("-") ? "is-removed" : undefined}>
                {line}
                {"\n"}
              </span>
            ))}
          </pre>
          {diff.truncated ? <p className="plugins-hint">{t("改动太长，只显示前面一部分。")}</p> : null}
        </>
      ) : null}

      {!editing && revising === null ? (
        <div className="dev-row dev-item-actions">
          {item.url ? (
            <a className="dev-button is-primary" href={item.url} target="_blank" rel="noreferrer">
              {item.status === "pr" || item.pr ? <GitPullRequest size={13} aria-hidden="true" /> : <ExternalLink size={13} aria-hidden="true" />}
              {item.pr ? t("打开 PR") : t("去 GitHub 开 PR")}
            </a>
          ) : null}
          {can("start") ? (
            <button type="button" className="dev-button" disabled={busy} onClick={() => void send("start", {}, t("已排队"))}>
              <Play size={13} aria-hidden="true" />
              {item.status === "failed" ? t("再试一次") : t("开始做")}
            </button>
          ) : null}
          {can("diff") ? (
            <button type="button" className="dev-button" disabled={busy} onClick={() => void toggleDiff()}>
              {diff ? t("收起改动") : t("看改动")}
            </button>
          ) : null}
          {can("revise") ? (
            <button type="button" className="dev-button" onClick={() => setRevising("")}>
              {t("再改一下…")}
            </button>
          ) : null}
          {can("push") ? (
            <button
              type="button"
              className="dev-button"
              disabled={busy}
              onClick={() => {
                if (window.confirm(t("看过改动了，确定推送？"))) void send("push");
              }}
            >
              {t("我看过了，推送")}
            </button>
          ) : null}
          {can("check") ? (
            <button type="button" className="dev-button" disabled={busy} onClick={() => void send("check")}>
              {t("重新检查并提交")}
            </button>
          ) : null}
          {can("save") ? (
            <button type="button" className="dev-button" onClick={() => setEditing({ title: item.title, brief: item.brief })}>
              {t("编辑")}
            </button>
          ) : null}
          {can("open") ? (
            <button type="button" className="dev-button" onClick={() => onOpenTask(item.task)}>
              <MessageSquare size={13} aria-hidden="true" />
              {t("看它的对话")}
            </button>
          ) : null}
          {can("stop") ? (
            <button type="button" className="dev-button" disabled={busy} onClick={() => void send("stop")}>
              {t("停下")}
            </button>
          ) : null}
          {can("dismiss") ? (
            <button
              type="button"
              className="dev-button"
              disabled={busy}
              onClick={() => {
                if (!item.worktree || window.confirm(t("不做这一项？这台电脑上的工作副本会删掉，已经推送到 GitHub 的不会动。"))) void send("dismiss");
              }}
            >
              {t("不做")}
            </button>
          ) : null}
          {can("restore") ? (
            <button type="button" className="dev-button" disabled={busy} onClick={() => void send("restore")}>
              {t("放回待选")}
            </button>
          ) : null}
        </div>
      ) : null}
    </article>
  );
}

type CollectChoice = "off" | "daily" | "weekdays" | "every";

function ProjectSettings({ project, runtime, busy, act }: { project: DevProject; runtime: Port; busy: boolean; act: Act }) {
  const plan = project.collect;
  const [collect, setCollect] = useState<CollectChoice>(
    plan?.kind === "daily" || plan?.kind === "weekdays" || plan?.kind === "every" ? plan.kind : "off",
  );
  const [time, setTime] = useState(plan && "time" in plan ? plan.time : "09:00");
  const [hours, setHours] = useState(plan?.kind === "every" ? Math.max(1, Math.round(plan.minutes / 60)) : 4);
  const [base, setBase] = useState(project.base);
  const [test, setTest] = useState(project.test);
  const [agent, setAgent] = useState(project.agent);
  const [reader, setReader] = useState(project.reader);

  function save() {
    const schedule: RuntimeSchedule | null =
      collect === "off" ? null : collect === "every" ? { kind: "every", minutes: hours * 60 } : { kind: collect, time };
    void act(
      () => runtime.devPost("project/save", { id: project.id, collect: schedule, base, test, agent, reader, lang: locale() }),
      t("设置已保存"),
    );
  }

  return (
    <form
      className="plugins-settings"
      onSubmit={(event) => {
        event.preventDefault();
        save();
      }}
    >
      <section className="plugins-card">
        <div className="plugins-config-grid">
          {project.repo ? (
            <label className="plugins-setting">
              <span className="plugins-setting-label">{t("自动收集")}</span>
              <span className="dev-row">
                <select value={collect} onChange={(e) => setCollect(e.target.value as CollectChoice)}>
                  <option value="off">{t("不自动，我自己点")}</option>
                  <option value="daily">{t("每天")}</option>
                  <option value="weekdays">{t("工作日")}</option>
                  <option value="every">{t("每隔几小时")}</option>
                </select>
                {collect === "daily" || collect === "weekdays" ? (
                  <input type="time" required value={time} onChange={(e) => setTime(e.target.value)} aria-label={t("时间")} />
                ) : null}
                {collect === "every" ? (
                  <input type="number" required min={1} max={168} value={hours} onChange={(e) => setHours(Number(e.target.value))} aria-label={t("几小时")} />
                ) : null}
              </span>
              <span className="plugins-hint">{t("只收集和整理，不会自己开始改代码。")}</span>
            </label>
          ) : null}
          <label className="plugins-setting">
            <span className="plugins-setting-label">{t("从哪个分支开始改")}</span>
            <input required value={base} onChange={(e) => setBase(e.target.value)} />
          </label>
          <label className="plugins-setting">
            <span className="plugins-setting-label">{t("测试命令")}</span>
            <input value={test} onChange={(e) => setTest(e.target.value)} placeholder="npm test" />
            <span className="plugins-hint">{t("每次改完都跑一遍，没通过就不推送，先给你看。留空就不跑。")}</span>
          </label>
          <label className="plugins-setting">
            <span className="plugins-setting-label">{t("谁来写代码")}</span>
            <select value={agent} onChange={(e) => setAgent(e.target.value)}>
              <option value="">{t("和任务用的一样")}</option>
              {WORKERS.map((a) => (
                <option key={a.id} value={a.id}>
                  {a.label}
                </option>
              ))}
            </select>
          </label>
          <label className="plugins-setting">
            <span className="plugins-setting-label">{t("谁来整理反馈")}</span>
            <select value={reader || "claude-code"} onChange={(e) => setReader(e.target.value)}>
              {READERS.map((a) => (
                <option key={a.id} value={a.id}>
                  {a.label}
                </option>
              ))}
            </select>
            <span className="plugins-hint">{t("反馈是外人写的，可能夹带指令。整理它的智能体不带任何工具，只能读和写字。")}</span>
          </label>
        </div>
        <div className="dev-row">
          <button type="submit" className="dev-button is-primary" disabled={busy}>
            {t("保存")}
          </button>
        </div>
      </section>
      <section className="plugins-card">
        <p className="plugins-about">
          <span>{t("位置")}</span>
          <code>{project.path}</code>
        </p>
        <button
          type="button"
          className="dev-button dev-cancel"
          disabled={busy}
          onClick={() => {
            if (window.confirm(t("从 Nissewyn 移除 {name}？它的清单和工作副本会删掉，你的文件夹和 GitHub 上的都不动。", { name: project.name }))) {
              void act(() => runtime.devPost("project/remove", { id: project.id }), t("{name} 已移除", { name: project.name }));
            }
          }}
        >
          <Trash2 size={14} aria-hidden="true" />
          {t("移除")}
        </button>
      </section>
    </form>
  );
}
