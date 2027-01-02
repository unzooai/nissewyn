"use client";

import {
  ClipboardPaste,
  ExternalLink,
  FolderGit2,
  FolderInput,
  FolderOpen,
  FolderPlus,
  HeartPulse,
  GitPullRequest,
  Lightbulb,
  ListChecks,
  Palette,
  MessageSquare,
  Play,
  Rocket,
  RefreshCw,
  Send,
  Settings2,
  Trash2,
  TrendingUp,
} from "lucide-react";
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Decide, LiveWork, LogView } from "./dev-live";
import { Making } from "./dev-making";
import { DevFindings } from "./dev-findings";
import { GoLive } from "./dev-online";
import { ComparePages, DesignTab, Looks, ProductTab } from "./dev-product";
import {
  AgentPicker,
  GoalForm,
  GoalSteps,
  GrowthTab,
  HealthTab,
  ItemEvidence,
  MoreSettings,
  Overview,
  ProfileSettings,
  ReleaseTab,
  Setup,
  WaitsNotice,
} from "./dev-platform";
import { locale, t } from "./i18n";
import { inDesktopApp, pickFolder } from "./lib/core-connection";
import {
  checkText,
  currentTalk,
  decision,
  devErrorText,
  devNoteText,
  didText,
  groupItems,
  isDrawing,
  itemActions,
  makingOf,
  modeOf,
  needsYou,
  type DevAction,
  type DevBoard,
  type DevItem,
  type DevProject,
  type DevSaid,
  type DevTidy,
} from "./lib/dev-work";
import { NewProjectFields, plainNewProject, startNewProject } from "./new-project";
import { AccessPicker, ModePicker } from "./work-mode";
import { MarkdownView } from "./markdown-view";
import type { DevAgent } from "./lib/dev-platform";
import type { ApprovalDecision, RuntimeTaskPort } from "./lib/provider";
import type { RuntimeSchedule } from "./lib/runtime-tasks";

type Port = Pick<RuntimeTaskPort, "dev" | "devPost" | "githubCli" | "terminalScreen" | "terminalInput">;
/** 到终端页接手；清单里隔着好几层才用到。 */
const OpenTerminal = createContext<(sessionId: string) => Promise<void>>(async () => undefined);
export type DevTab = "list" | "plan" | "design" | "health" | "release" | "growth" | "settings" | "setup";
type Act = (what: () => Promise<unknown>, done?: string) => Promise<boolean>;

function kindLabel(kind: DevItem["kind"]): string {
  if (kind === "bug") return t("问题");
  if (kind === "request") return t("需求");
  if (kind === "question") return t("疑问");
  if (kind === "goal") return t("目标");
  return t("其他");
}

function statusLabel(item: DevItem): string {
  if (needsYou(item) && item.waiting) return t("等你确认");
  if (isDrawing(item)) return t("正在画设计稿");
  if (item.status === "held" && item.goal?.look?.state === "choose") return t("等你挑设计稿");
  switch (item.status) {
    case "queued":
      return t("排队中");
    case "working":
      return t("智能体正在处理");
    case "checking":
      return t("正在检查和提交");
    case "talking":
      return item.changed > 0 ? t("改了 {count} 个文件，等你说下一步", { count: item.changed }) : t("等你说下一步");
    case "held":
      return t("要你看一眼");
    case "failed":
      return item.not_before ? t("断了一下，{time} 自己再试", { time: when(item.not_before) }) : t("没有做成");
    case "branch":
      return item.pushed ? t("已推送分支") : t("做好了，等你放进项目");
    case "pr":
      if (item.merging) return t("PR #{number}，智能体在定合并", { number: item.pr ?? "" });
      if (item.merge?.state === "person") return t("PR #{number}，等你定合不合并", { number: item.pr ?? "" });
      return t("草稿 PR #{number}", { number: item.pr ?? "" });
    case "done":
      if (item.ended === "closed") return t("Issue 已经关闭");
      if (item.ended === "found") return t("代码里已经有了");
      return item.pr ? t("已合并") : item.ended === "merged" ? t("已放进项目") : t("做完了");
    case "dismissed":
      return t("不做");
    default:
      return checkText(item.check) || t("待选");
  }
}

function when(at: string | null | undefined): string {
  const time = at ? Date.parse(at) : NaN;
  if (Number.isNaN(time)) return "";
  return new Date(time).toLocaleString(locale(), { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" });
}

/**
 * 软件开发：从零做一个新的，或者替你看着几个代码项目。
 *
 * 最上面是和开发智能体的对话：它在单独的副本里读代码、改代码，记得前面说过的，改动由你决定
 * 什么时候开 PR。
 *
 * 下面是清单：按时间表收集 GitHub 上的 Issue，加上你粘贴进来的群聊反馈，整理好，再对照代码把
 * 已经做完的挑出来；你勾选要做的，或者到了设定的时间，智能体各自去做，测试通过后开草稿 PR。
 * 合并由谁定看项目设置：给了完全权限的由另一个智能体判断，其余由你来点。
 */
export function DevView({
  runtime,
  notify,
  onOpenTask,
  onOpenTerminal,
  onOpenConnectors,
  onDecide,
  focus,
  focusTab = null,
  onTabShown,
  overviewOnly = false,
  onOpenProject,
}: {
  runtime: Port;
  notify: (message: string) => void;
  onDecide: (sessionId: string, requestId: string, decision: ApprovalDecision) => Promise<void>;
  /** 一打开就看哪个项目。 */
  focus?: string | null;
  /** 直接看它的体检。 */
  focusTab?: DevTab | null;
  /** 已经打开了：下次从别处进来照平常显示。 */
  onTabShown?: () => void;
  /** 仅渲染总台概览（不重复渲染左侧项目栏）。 */
  overviewOnly?: boolean;
  /** 总台点击项目时跳转到工坊并选中该项目。 */
  onOpenProject?: (projectId: string, tab?: DevTab | null) => void;
  onOpenTask: (taskId: string) => void;
  /** 到“终端”页接手它的终端。 */
  onOpenTerminal: (sessionId: string) => Promise<void>;
  onOpenConnectors: () => void;
}) {
  const [board, setBoard] = useState<DevBoard | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [selected, setSelected] = useState<string | null>(focus ?? null);
  const [tab, setTab] = useState<DevTab>(focusTab ?? "list");
  const [adding, setAdding] = useState(false);
  const [overview, setOverview] = useState(overviewOnly);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (focus) {
      setSelected(focus);
      setAdding(false);
      if (!overviewOnly) setOverview(false);
    }
  }, [focus, overviewOnly]);

  useEffect(() => {
    if (focusTab) {
      setTab(focusTab);
      if (!overviewOnly) setOverview(false);
    }
  }, [focusTab, overviewOnly]);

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

  const decide = useCallback(
    async (sessionId: string, requestId: string, decision: ApprovalDecision) => {
      await onDecide(sessionId, requestId, decision);
      await load();
    },
    [load, onDecide],
  );

  const projects = board?.projects ?? [];
  const project = projects.find((p) => p.id === selected) ?? projects[0] ?? null;
  const items = useMemo(() => (board?.items ?? []).filter((i) => i.project === project?.id), [board, project?.id]);
  const talking = currentTalk(items);
  useEffect(() => {
    if (focusTab) onTabShown?.();
  }, [focusTab, onTabShown]);
  // 从零做的，只看到哪了、下一步做什么；全部工具要看再打开。
  const [full, setFull] = useState<ReadonlySet<string>>(new Set(focusTab && focus ? [focus] : []));
  const making = makingOf(items);
  const simple = making !== null && project !== null && !full.has(project.id);
  const listed = items.filter((i) => i !== talking || !["queued", "working", "talking"].includes(i.status));
  const showAdd = adding || (board !== null && projects.length === 0);

  if (overviewOnly) {
    return (
      <OpenTerminal.Provider value={onOpenTerminal}>
      <Decide.Provider value={decide}>
      <section className="workbench-overview-host" aria-label={t("工坊总台")}>
        {error ? <p className="plugins-error">{error}</p> : null}
        {board ? (
          <Overview
            board={board}
            runtime={runtime}
            busy={busy}
            act={act}
            onDecide={decide}
            onOpen={(id, nextTab) => {
              if (onOpenProject) {
                onOpenProject(id, nextTab ?? "list");
              } else {
                setSelected(id);
                setOverview(false);
                setTab(nextTab ?? "list");
              }
            }}
          />
        ) : (
          <p className="plugins-hint">{t("正在读取工坊状态…")}</p>
        )}
      </section>
      </Decide.Provider>
      </OpenTerminal.Provider>
    );
  }

  return (
    <OpenTerminal.Provider value={onOpenTerminal}>
    <Decide.Provider value={decide}>
    <section className="plugins-view dev-view" aria-label={t("工坊")}>
      <aside className="plugins-list">
        <div className="plugins-list-header">
          <span>{t("工坊项目")}</span>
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
              className={`plugins-item${!showAdd && !overview && project?.id === p.id ? " is-active" : ""}`}
              onClick={() => {
                setSelected(p.id);
                setAdding(false);
                setOverview(false);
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
                    : waiting
                      ? t("{count} 项等你", { count: waiting })
                      : running
                        ? t("{count} 项进行中", { count: running })
                        : t("空闲")}
                </span>
              </span>
            </button>
          );
        })}
        {projects.length > 0 ? (
          <button type="button" className="plugins-add-open" onClick={() => setAdding(true)}>
            <FolderPlus size={14} aria-hidden="true" />
            {t("新建或添加项目")}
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
            board={board}
            busy={busy}
            act={act}
            notify={notify}
            onAdded={(id, fresh) => {
              setSelected(id);
              setAdding(false);
              setOverview(false);
              // 从零开始的，直接看它列步骤。
              setTab(fresh ? "list" : "setup");
            }}
            onCancel={projects.length > 0 ? () => setAdding(false) : undefined}
          />
        ) : overview && board ? (
          <Overview
            board={board}
            runtime={runtime}
            busy={busy}
            act={act}
            onDecide={decide}
            onOpen={(id, nextTab) => {
              setSelected(id);
              setOverview(false);
              setTab(nextTab ?? "list");
            }}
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
              <nav className="plugins-tabs" aria-label={project.name} hidden={simple}>
                <button type="button" className={tab === "list" ? "is-active" : ""} onClick={() => setTab("list")}>
                  <ListChecks size={14} aria-hidden="true" />
                  {t("生产")}
                </button>
                <button
                  type="button"
                  className={tab === "plan" || tab === "design" ? "is-active" : ""}
                  onClick={() => setTab(items.some((i) => i.status === "held" && i.goal?.look?.state === "choose") && !project.product_asks ? "design" : "plan")}
                >
                  <Lightbulb size={14} aria-hidden="true" />
                  {t("策划")}
                  {project.product_asks || items.some((i) => i.status === "held" && i.goal?.look?.state === "choose") ? (
                    <i className="dev-dot" role="img" aria-label={t("等你点头")} />
                  ) : null}
                </button>
                <button
                  type="button"
                  className={tab === "release" || tab === "growth" ? "is-active" : ""}
                  onClick={() => setTab("release")}
                >
                  <Rocket size={14} aria-hidden="true" />
                  {t("发版与官网")}
                </button>
                <button
                  type="button"
                  className={tab === "settings" || tab === "health" ? "is-active" : ""}
                  onClick={() => setTab("settings")}
                >
                  <Settings2 size={14} aria-hidden="true" />
                  {t("配置与体检")}
                </button>
              </nav>
              <div className="plugins-actions">
                {making ? (
                  <button
                    type="button"
                    onClick={() => {
                      setTab("list");
                      setFull((now) => {
                        const next = new Set(now);
                        if (!next.delete(project.id)) next.add(project.id);
                        return next;
                      });
                    }}
                  >
                    {simple ? t("更多工具") : t("回到简单页面")}
                  </button>
                ) : null}
                <button
                  type="button"
                  hidden={simple}
                  disabled={busy || project.preparing || project.collecting}
                  onClick={() => void act(() => runtime.devPost("collect", { id: project.id }))}
                >
                  <RefreshCw size={14} aria-hidden="true" className={project.collecting ? "is-spinning" : undefined} />
                  {project.repo ? t("现在收集") : t("重新整理")}
                </button>
              </div>
            </header>
            <Notices project={project} connected={board.github_connected} onOpenConnectors={onOpenConnectors} onOpenTask={onOpenTask} />
            <WaitsNotice board={board} />
            {project.product_asks && tab !== "plan" ? (
              <p className="dev-notice">
                {project.product_asks === "direction" ? t("我想了想接下来做什么，产品方向要你先看一眼。") : t("接下来做什么，有几件要你点头。")}
                <button
                  type="button"
                  className="link-button"
                  onClick={() => {
                    setFull((now) => new Set(now).add(project.id));
                    setTab("plan");
                  }}
                >
                  {t("去看看")}
                </button>
              </p>
            ) : null}
            {tab === "list" ? (
              <>
                {simple && making ? (
                  <Making
                    key={`making-${making.item.id}`}
                    project={project}
                    item={making.item}
                    stage={making.stage}
                    runtime={runtime}
                    busy={busy}
                    act={act}
                    onOpenTerminal={onOpenTerminal}
                  >
                    <ItemCard
                      item={making.item}
                      scheduled={false}
                      onlyHere={!project.has_remote}
                      runtime={runtime}
                      busy={busy}
                      act={act}
                      onOpenTask={onOpenTask}
                      picked={undefined}
                      onPick={() => undefined}
                    />
                  </Making>
                ) : null}
                {/* 还没做好时，要说的话都在上面说给它；做好以后才从这里接着提。 */}
                {!simple || making?.stage === "taken" || board.talk.some((said) => said.project === project.id) ? (
                <Talk
                  key={`talk-${project.id}`}
                  simple={simple}
                  project={project}
                  talk={board.talk.filter((said) => said.project === project.id)}
                  items={items}
                  runtime={runtime}
                  busy={busy}
                  act={act}
                  onOpenTask={onOpenTask}
                />
                ) : null}
                {simple ? null : <GoalForm key={`goal-${project.id}`} project={project} runtime={runtime} busy={busy} act={act} />}
                <ItemList
                  key={project.id}
                  project={project}
                  // 正在对话里做的，上面已经有了。
                  items={simple ? listed.filter((i) => i !== making?.item) : listed}
                  simple={simple}
                  runtime={runtime}
                  busy={busy}
                  act={act}
                  onOpenTask={onOpenTask}
                  findings={
                    <DevFindings
                      key={`findings-${project.id}`}
                      project={project}
                      findings={(board.findings ?? []).filter((finding) => finding.project === project.id)}
                      runtime={runtime}
                      busy={busy}
                      act={act}
                    />
                  }
                />
              </>
            ) : tab === "plan" || tab === "design" ? (
              <>
                <div className="dev-subtabs" role="tablist" aria-label={t("策划")}>
                  <button type="button" role="tab" aria-selected={tab === "plan"} className={tab === "plan" ? "is-active" : ""} onClick={() => setTab("plan")}>
                    <Lightbulb size={13} aria-hidden="true" />
                    {t("规划")}
                    {project.product_asks ? <i className="dev-dot" role="img" aria-label={t("等你点头")} /> : null}
                  </button>
                  <button type="button" role="tab" aria-selected={tab === "design"} className={tab === "design" ? "is-active" : ""} onClick={() => setTab("design")}>
                    <Palette size={13} aria-hidden="true" />
                    {t("设计")}
                    {items.some((i) => i.status === "held" && i.goal?.look?.state === "choose") ? <i className="dev-dot" role="img" aria-label={t("等你挑设计稿")} /> : null}
                  </button>
                </div>
                {tab === "plan" ? (
                  <ProductTab key={project.id} project={project} runtime={runtime} busy={busy} act={act} onOpenList={() => setTab("list")} />
                ) : (
                  <DesignTab key={project.id} project={project} items={items} runtime={runtime} busy={busy} act={act} />
                )}
              </>
            ) : tab === "release" || tab === "growth" ? (
              <>
                <div className="dev-subtabs" role="tablist" aria-label={t("发版与官网")}>
                  <button type="button" role="tab" aria-selected={tab === "release"} className={tab === "release" ? "is-active" : ""} onClick={() => setTab("release")}>
                    <Rocket size={13} aria-hidden="true" />
                    {t("发版与官网")}
                  </button>
                  <button type="button" role="tab" aria-selected={tab === "growth"} className={tab === "growth" ? "is-active" : ""} onClick={() => setTab("growth")}>
                    <TrendingUp size={13} aria-hidden="true" />
                    {t("增长")}
                  </button>
                </div>
                {tab === "release" ? (
                  <>
                    <GoLive key={`online-${project.id}`} project={project} runtime={runtime} busy={busy} act={act} />
                    <ReleaseTab key={project.id} project={project} runtime={runtime} busy={busy} act={act} onSettings={() => setTab("settings")} />
                  </>
                ) : (
                  <GrowthTab key={project.id} project={project} runtime={runtime} busy={busy} act={act} />
                )}
              </>
            ) : tab === "setup" ? (
              <Setup key={project.id} project={project} board={board} runtime={runtime} busy={busy} act={act} onDone={() => setTab("list")} />
            ) : (
              <>
                <div className="dev-subtabs" role="tablist" aria-label={t("配置与体检")}>
                  <button type="button" role="tab" aria-selected={tab === "settings"} className={tab === "settings" ? "is-active" : ""} onClick={() => setTab("settings")}>
                    <Settings2 size={13} aria-hidden="true" />
                    {t("项目配置")}
                  </button>
                  <button type="button" role="tab" aria-selected={tab === "health"} className={tab === "health" ? "is-active" : ""} onClick={() => setTab("health")}>
                    <HeartPulse size={13} aria-hidden="true" />
                    {t("体检")}
                  </button>
                </div>
                {tab === "health" ? (
                  <HealthTab key={project.id} project={project} runtime={runtime} busy={busy} act={act} onSettings={() => setTab("settings")} />
                ) : (
                  <>
                    <ProjectSettings
                      key={project.id}
                      project={project}
                      fresh={Boolean(making)}
                      agents={board.agents ?? []}
                      connected={board.github_connected}
                      runtime={runtime}
                      busy={busy}
                      act={act}
                    />
                    <MoreSettings key={`more-${project.id}`} project={project} agents={board.agents ?? []} runtime={runtime} busy={busy} act={act} />
                    <ProfileSettings key={`profile-${project.id}`} project={project} platforms={board.platforms ?? []} runtime={runtime} busy={busy} act={act} />
                    <RemoveProject project={project} connected={board.github_connected} runtime={runtime} busy={busy} act={act} />
                  </>
                )}
              </>
            )}
          </>
        ) : null}
      </div>
    </section>
    </Decide.Provider>
    </OpenTerminal.Provider>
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
  board,
  busy,
  act,
  notify,
  onAdded,
  onCancel,
}: {
  runtime: Port;
  board: DevBoard | null;
  busy: boolean;
  act: Act;
  notify: (message: string) => void;
  onAdded: (id: string, fresh?: boolean) => void;
  onCancel?: () => void;
}) {
  const [folder, setFolder] = useState("");
  const [github, setGithub] = useState("");
  const [into, setInto] = useState("");
  const [idea, setIdea] = useState("");
  const [options, setOptions] = useState(plainNewProject);

  async function begin() {
    if (!idea.trim() || busy) return;
    let made = { id: "", warning: "" };
    const ok = await act(async () => {
      made = await startNewProject(runtime, idea.trim(), options);
    });
    if (made.warning) notify(made.warning);
    if (ok) onAdded(made.id, true);
  }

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
        <h3>{t("让智能体替你做软件")}</h3>
        <p className="plugins-card-intro">
          {t("可以从零做一个新的，也可以接手现有的：收集反馈、改问题、加功能、跑测试。每次改完先给你看，合并和发布由你来点。")}
        </p>
      </section>
      <form
        className="plugins-card"
        onSubmit={(event) => {
          event.preventDefault();
          void begin();
        }}
      >
        <h3>{t("从零开始")}</h3>
        <textarea
          className="new-project-idea"
          rows={3}
          value={idea}
          onChange={(e) => setIdea(e.target.value)}
          placeholder={t("想做什么、给谁用，比如：做一个记账网页，能记收支、按月看统计")}
          aria-label={t("想做什么")}
        />
        <NewProjectFields board={board} value={options} onChange={setOptions} notify={notify} />
        <div className="dev-row">
          <button type="submit" className="dev-button is-primary" disabled={busy || !idea.trim()}>
            {t("开始")}
          </button>
        </div>
      </form>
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

/** 对项目直接说话：让它做事、问进度、调整先后。 */
function Talk({
  simple,
  project,
  talk,
  items,
  runtime,
  busy,
  act,
  onOpenTask,
}: {
  /** 从零做的：话说得简单些。 */
  simple: boolean;
  project: DevProject;
  talk: DevSaid[];
  items: DevItem[];
  runtime: Port;
  busy: boolean;
  act: Act;
  onOpenTask: (taskId: string) => void;
}) {
  const [text, setText] = useState("");
  const [all, setAll] = useState(false);
  const lines = useRef<HTMLDivElement>(null);
  const shown = all ? talk : talk.slice(-6);
  const last = talk.at(-1)?.id;
  const current = currentTalk(items);
  const decide = (id: string, yes: boolean) => void act(() => runtime.devPost("say/decide", { id, yes }));

  // 来了新的一句，就看着它。
  useEffect(() => {
    const box = lines.current;
    if (box) box.scrollTop = box.scrollHeight;
  }, [last]);

  async function send() {
    const words = text.trim();
    if (!words || busy) return;
    if (await act(() => runtime.devPost("say", { project: project.id, text: words }))) setText("");
  }

  return (
    <section className="dev-talk" aria-label={t("一起开发")}>
      {talk.length > 6 ? (
        <button type="button" className="link-button" onClick={() => setAll(!all)}>
          {all ? t("只看最近的") : t("更早的 {count} 条", { count: talk.length - 6 })}
        </button>
      ) : null}
      {shown.length > 0 ? (
        <div className="dev-talk-lines" aria-live="polite" ref={lines}>
          {shown.map((said) => (
            <div key={said.id} className={`dev-said${said.mine ? " is-mine" : ""}`}>
              {said.text ? said.item ? <MarkdownView text={said.text} /> : <p>{said.text}</p> : null}
              {said.item && said.error ? <p className="dev-did is-refused">{devNoteText(said.error)}</p> : null}
              {said.did.map((did, index) => {
                const now = items.find((item) => item.id === did.item);
                return (
                  <p key={index} className={`dev-did is-${did.state}`}>
                    {didText(did)}
                    {did.state === "done" && now && did.what !== "dismiss" ? <span className="dev-item-status">{statusLabel(now)}</span> : null}
                  </p>
                );
              })}
              {said.did.some((did) => did.state === "asking") ? (
                <span className="dev-row">
                  <button type="button" className="dev-button is-primary" disabled={busy} onClick={() => decide(said.id, true)}>
                    {t("好")}
                  </button>
                  <button type="button" className="dev-button" disabled={busy} onClick={() => decide(said.id, false)}>
                    {t("先不要")}
                  </button>
                </span>
              ) : null}
              {said.state === "waiting" || said.state === "asked" ? <span className="plugins-hint">{t("正在看…")}</span> : null}
              {said.state === "failed" ? (
                <>
                  {said.error ? <p className="dev-did is-refused">{devNoteText(said.error)}</p> : null}
                  <span className="dev-row">
                    <button type="button" className="dev-button" disabled={busy} onClick={() => decide(said.id, true)}>
                      {t("交给开发智能体")}
                    </button>
                    <button type="button" className="dev-button" disabled={busy} onClick={() => decide(said.id, false)}>
                      {t("算了")}
                    </button>
                  </span>
                </>
              ) : null}
            </div>
          ))}
        </div>
      ) : null}
      {current ? (
        <TalkState key={current.id} project={project} item={current} runtime={runtime} busy={busy} act={act} onOpenTask={onOpenTask} />
      ) : null}
      <form
        className="dev-row"
        onSubmit={(event) => {
          event.preventDefault();
          void send();
        }}
      >
        <textarea
          rows={2}
          value={text}
          disabled={project.preparing}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            // 输入法选字时的回车不算。
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
              e.preventDefault();
              void send();
            }
          }}
          placeholder={
            current?.status === "working"
              ? t("它在做，也可以接着说，做完手上这一轮就看")
              : simple
                ? t("想加什么、改什么，直接说，比如：加一个深色模式")
                : t("一起开发：问代码、说想法、让它改，比如「导出为什么乱码？先说说打算怎么修」")
          }
          aria-label={t("一起开发")}
        />
        <button type="submit" className="dev-button is-primary" disabled={busy || project.preparing || !text.trim()}>
          <Send size={13} aria-hidden="true" />
          {t("发送")}
        </button>
      </form>
      <span className="plugins-hint">
        {simple
          ? items.some((item) => item.full) && !project.has_remote
            ? t("你给了完全权限：它改完自己检查，通过了就直接放进你的文件夹。")
            : t("它做好了会先给你看，你点头才放进文件夹。") : t("它在单独的副本里读代码、改代码，记得前面说过的；改动由你决定什么时候交出去。也可以问「现在进展怎样」，或者说「先做登录那个」。")}
      </span>
    </section>
  );
}

/** 对话做到哪了，和改动怎么交出去。 */
function TalkState({
  project,
  item,
  runtime,
  busy,
  act,
  onOpenTask,
}: {
  project: DevProject;
  item: DevItem;
  runtime: Port;
  busy: boolean;
  act: Act;
  onOpenTask: (taskId: string) => void;
}) {
  const openTerminal = useContext(OpenTerminal);
  const [diff, setDiff] = useState<Diff | null>(null);
  const [handing, setHanding] = useState<{ title: string; brief: string } | null>(null);
  const send = (action: DevAction, more: Record<string, unknown> = {}, done?: string) =>
    act(() => runtime.devPost("item", { id: item.id, action, ...more }), done);
  const resting = item.status === "talking";
  const changed = resting && item.changed > 0;
  const handOver = item.pr ? t("更新 PR") : project.repo ? t("开草稿 PR…") : t("提交到分支…");

  async function toggleDiff() {
    if (diff) {
      setDiff(null);
      return;
    }
    await act(async () => setDiff(diffOf(await runtime.devPost("diff", { id: item.id }))));
  }

  return (
    <div className="dev-talk-state">
      <div className="dev-row">
        <span className="dev-item-status">{statusLabel(item)}</span>
        {item.more ? <span className="plugins-hint">{t("你后来说的，它做完这一轮就看")}</span> : null}
        {item.status === "working" ? (
          <>
            <button type="button" className={`dev-button${item.waiting ? " is-primary" : ""}`} onClick={() => onOpenTask(item.task)}>
              <MessageSquare size={13} aria-hidden="true" />
              {item.waiting ? t("去看它要做什么") : t("看它的对话")}
            </button>
            <button type="button" className="dev-button" disabled={busy} onClick={() => void send("stop")}>
              {t("停下")}
            </button>
          </>
        ) : null}
        {changed ? (
          <>
            <button type="button" className="dev-button" disabled={busy} onClick={() => void toggleDiff()}>
              {diff ? t("收起改动") : t("看改动")}
            </button>
            {handing ? null : (
              <button
                type="button"
                className="dev-button is-primary"
                disabled={busy}
                onClick={() => (item.pr ? void send("check", {}, t("正在检查和提交")) : setHanding({ title: item.title, brief: item.brief }))}
              >
                <GitPullRequest size={13} aria-hidden="true" />
                {handOver}
              </button>
            )}
          </>
        ) : null}
        {item.status === "branch" && !project.has_remote ? (
          <button type="button" className="dev-button is-primary" disabled={busy} onClick={() => void send("take")}>
            <FolderInput size={13} aria-hidden="true" />
            {t("放进项目文件夹")}
          </button>
        ) : null}
        {item.url ? (
          <a className="dev-button" href={item.url} target="_blank" rel="noreferrer">
            <ExternalLink size={13} aria-hidden="true" />
            {item.pr ? t("打开 PR") : t("去 GitHub 开 PR")}
          </a>
        ) : null}
        {item.status === "working" || item.status === "queued" ? null : (
          <button
            type="button"
            className="dev-button"
            disabled={busy}
            title={t("下一句开始一段新的对话。这一段有改动的会留在下面的清单里。")}
            onClick={() => void act(() => runtime.devPost("topic", { project: project.id }), t("好，说新的吧"))}
          >
            {t("换个话题")}
          </button>
        )}
      </div>
      <LiveWork item={item} runtime={runtime} onOpenTerminal={openTerminal} />
      {handing ? (
        <form
          className="dev-item-body"
          onSubmit={async (event) => {
            event.preventDefault();
            const ok = await act(async () => {
              await runtime.devPost("item", { id: item.id, action: "save", ...handing });
              await runtime.devPost("item", { id: item.id, action: "check" });
            }, t("正在检查和提交"));
            if (ok) setHanding(null);
          }}
        >
          <span className="plugins-hint">{t("标题和说明会写进 PR，仓库公开的话谁都能看到。")}</span>
          <input value={handing.title} onChange={(e) => setHanding({ ...handing, title: e.target.value })} aria-label={t("标题")} />
          <textarea rows={4} value={handing.brief} onChange={(e) => setHanding({ ...handing, brief: e.target.value })} aria-label={t("说明")} />
          <div className="dev-row">
            <button type="submit" className="dev-button is-primary" disabled={busy || !handing.title.trim()}>
              {t("检查并提交")}
            </button>
            <button type="button" className="dev-button" onClick={() => setHanding(null)}>
              {t("取消")}
            </button>
          </div>
        </form>
      ) : null}
      {diff && changed ? <DiffView diff={diff} /> : null}
    </div>
  );
}

type Diff = { text: string; truncated: boolean };

function diffOf(got: Record<string, unknown>): Diff {
  return { text: String(got.diff ?? ""), truncated: got.truncated === true };
}

function DiffView({ diff }: { diff: Diff }) {
  return (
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
  );
}

function ItemList({
  simple,
  project,
  items,
  runtime,
  busy,
  act,
  onOpenTask,
  findings,
}: {
  /** 只列正在做的和等人的。 */
  simple: boolean;
  project: DevProject;
  items: DevItem[];
  /** 可以收尾的，排在等人和进行中的后面。 */
  findings: ReactNode;
  runtime: Port;
  busy: boolean;
  act: Act;
  onOpenTask: (taskId: string) => void;
}) {
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set());
  const [pasted, setPasted] = useState("");
  const [pasting, setPasting] = useState(false);
  const [showEnded, setShowEnded] = useState(false);
  const [bulkConfirm, setBulkConfirm] = useState<"batch" | "all" | null>(null);
  const groups = groupItems(items);
  // 勾选过、但已经不在待选里的不算。
  const chosen = groups.listed.filter((i) => picked.has(i.id));

  const card = (item: DevItem) => (
    <ItemCard
      key={item.id}
      item={item}
      scheduled={project.auto !== null}
      onlyHere={!project.has_remote}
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
      {groups.attention.length > 0 ? (
        <section>
          <h3>{t("等你处理")}</h3>
          {groups.attention.map(card)}
        </section>
      ) : null}

      {groups.active.length > 0 ? (
        <section>
          <h3>{t("进行中")}</h3>
          {groups.active.map(card)}
        </section>
      ) : null}

      {simple ? null : findings}

      {simple ? null : pasting ? (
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

      <section hidden={simple && groups.listed.length === 0}>
        <h3>
          {t("待选")}
          {chosen.length > 0 ? (
            <button type="button" className="dev-button is-primary" disabled={busy} onClick={() => void startChosen()}>
              <Play size={13} aria-hidden="true" />
              {t("开始做这 {count} 项", { count: chosen.length })}
            </button>
          ) : (() => {
            const listedBugs = groups.listed.filter((item) => item.kind === "bug");
            const packCount = Math.min(listedBugs.length, 5);
            if (listedBugs.length === 0) return null;
            if (bulkConfirm === "batch") {
              return (
                <>
                  <button
                    type="button"
                    className="dev-button is-primary"
                    disabled={busy}
                    onClick={() => {
                      setBulkConfirm(null);
                      void act(
                        () => runtime.devPost("project/batch-fix", { id: project.id, kind: "bug", batch_size: packCount }),
                        t("已把前 {count} 个 Bug 打包加入队列", { count: packCount }),
                      );
                    }}
                  >
                    <Play size={13} aria-hidden="true" />
                    {t("确认打包修复前 {count} 个 Bug（1 个草稿 PR）", { count: packCount })}
                  </button>
                  <button type="button" className="dev-button" disabled={busy} onClick={() => setBulkConfirm(null)}>
                    {t("取消")}
                  </button>
                </>
              );
            }
            if (bulkConfirm === "all") {
              return (
                <>
                  <button
                    type="button"
                    className="dev-button is-primary"
                    disabled={busy}
                    onClick={() => {
                      setBulkConfirm(null);
                      void act(
                        () => runtime.devPost("project/start-all", { id: project.id, kind: "bug" }),
                        t("已将 {count} 个 Bug 加入队列", { count: listedBugs.length }),
                      );
                    }}
                  >
                    <Play size={13} aria-hidden="true" />
                    {t("确认全部加入队列（{count} 个 Bug）", { count: listedBugs.length })}
                  </button>
                  <button type="button" className="dev-button" disabled={busy} onClick={() => setBulkConfirm(null)}>
                    {t("取消")}
                  </button>
                </>
              );
            }
            return (
              <>
                {listedBugs.length >= 2 ? (
                  <button type="button" className="dev-button is-primary" disabled={busy} onClick={() => setBulkConfirm("batch")}>
                    <Play size={13} aria-hidden="true" />
                    {t("打包修复前 {count} 个 Bug", { count: packCount })}
                  </button>
                ) : null}
                <button type="button" className="dev-button" disabled={busy} onClick={() => setBulkConfirm("all")}>
                  <Play size={13} aria-hidden="true" />
                  {t("全部修复 Bug ({count})", { count: listedBugs.length })}
                </button>
              </>
            );
          })()}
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

      {groups.delivered.length > 0 ? (
        <section>
          <h3>{project.has_remote ? project.agent_merges ? t("做好了，智能体在定合并") : t("做好了，等你合并") : t("做好了，等你放进项目")}</h3>
          {groups.delivered.map(card)}
        </section>
      ) : null}

      {!simple && groups.ended.length > 0 ? (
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

/** 收起来的一段，点开才画里面的东西。 */
function Fold({ label, children }: { label: string; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  return (
    <details className="dev-fold" onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary>{label}</summary>
      {open ? children : null}
    </details>
  );
}

function ItemCard({
  item,
  scheduled,
  runtime,
  busy,
  act,
  onOpenTask,
  picked,
  onPick,
  onlyHere,
}: {
  item: DevItem;
  /** 这个项目开了定时开工。 */
  scheduled: boolean;
  /** 代码只在这台电脑上，没有放到别处。 */
  onlyHere: boolean;
  runtime: Port;
  busy: boolean;
  act: Act;
  onOpenTask: (taskId: string) => void;
  /** 待选的才能勾。 */
  picked?: boolean;
  onPick: (on: boolean) => void;
}) {
  const openTerminal = useContext(OpenTerminal);
  const [open, setOpen] = useState(false);
  const [editing, setEditing] = useState<{ title: string; brief: string } | null>(null);
  const [revising, setRevising] = useState<string | null>(null);
  const [diff, setDiff] = useState<Diff | null>(null);
  const actions = itemActions(item, onlyHere);
  const toDecide = decision(item);
  const can = (action: DevAction) => actions.includes(action);
  const failedTest = item.status === "held" && item.test === "failed" && Boolean(item.test_output);
  const answered = item.status === "held" && Boolean(item.reply) && item.holds.some((hold) => hold.code === "no_change");
  const send = (action: DevAction, more: Record<string, unknown> = {}, done?: string) =>
    act(() => runtime.devPost("item", { id: item.id, action, ...more }), done);

  async function toggleDiff() {
    if (diff) {
      setDiff(null);
      return;
    }
    await act(async () => {
      setDiff(diffOf(await runtime.devPost("diff", { id: item.id })));
    });
  }

  // 做什么的按钮和它打开的东西。点开看细节时排在细节前面，不用翻到底去找；
  // 还在等人看计划、挑设计稿、读回答的，先看内容，按钮在后面。
  const controls = (
    <>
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
            if (await send("revise", { say: revising }, item.status === "working" ? t("它做完手上这一轮就看") : t("交回给智能体了"))) setRevising(null);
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

      {diff ? <DiffView diff={diff} /> : null}

      {!editing && revising === null ? (
        <div className="dev-row dev-item-actions">
          {item.url ? (
            <a className="dev-button is-primary" href={item.url} target="_blank" rel="noreferrer">
              {item.status === "pr" || item.pr ? <GitPullRequest size={13} aria-hidden="true" /> : <ExternalLink size={13} aria-hidden="true" />}
              {item.pr ? t("打开 PR") : t("去 GitHub 开 PR")}
            </a>
          ) : null}
          {can("take") ? (
            <button type="button" className="dev-button is-primary" disabled={busy} onClick={() => void send("take")}>
              <FolderInput size={13} aria-hidden="true" />
              {t("放进项目文件夹")}
            </button>
          ) : null}
          {can("mend") ? (
            <button type="button" className="dev-button is-primary" disabled={busy} onClick={() => void send("mend", {}, t("它带着这些问题接着改了"))}>
              {t("让它接着改")}
            </button>
          ) : null}
          {can("next") ? (
            <button type="button" className="dev-button is-primary" disabled={busy} onClick={() => void send("next")}>
              {t("可以，做下一步")}
            </button>
          ) : null}
          {can("pass") ? (
            <button type="button" className="dev-button" disabled={busy} onClick={() => void send("pass", {}, t("记下了，最后一起改"))}>
              {t("先这样，做下一步")}
            </button>
          ) : null}
          {can("start") ? (
            <button type="button" className="dev-button" disabled={busy} onClick={() => void send("start", {}, t("已排队"))}>
              <Play size={13} aria-hidden="true" />
              {item.status === "failed" ? t("再试一次") : item.status === "held" ? t("接着做") : t("开始做")}
            </button>
          ) : null}
          {can("ready") && scheduled ? (
            <button type="button" className="dev-button" disabled={busy} onClick={() => void send("ready", { on: !item.ready })}>
              {item.ready ? t("到点不做") : t("到点再做")}
            </button>
          ) : null}
          {can("first") ? (
            <button type="button" className="dev-button" disabled={busy} onClick={() => void send("first", {}, t("排到最前面了"))}>
              {t("先做这个")}
            </button>
          ) : null}
          {can("diff") ? (
            <button type="button" className="dev-button" disabled={busy} onClick={() => void toggleDiff()}>
              {diff ? t("收起改动") : t("看改动")}
            </button>
          ) : null}
          {can("diff") ? <ComparePages item={item} runtime={runtime} /> : null}
          {can("revise") ? (
            <button type="button" className="dev-button" onClick={() => setRevising("")}>
              {item.status === "working" ? t("插一句…") : t("再改一下…")}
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
              {item.status === "talking" ? t("检查并提交") : t("重新检查并提交")}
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
    </>
  );
  const readFirst = answered || item.goal?.state === "proposed" || item.goal?.look?.state === "choose";
  const controlsFirst = open && !readFirst;
  const stepsDone = item.goal?.state === "done" && item.goal.steps.length > 0;

  return (
    <article className={`dev-item is-${item.status}`}>
      <div className="dev-item-head">
        {picked !== undefined ? (
          <input type="checkbox" checked={picked} onChange={(e) => onPick(e.target.checked)} aria-label={t("选中 {title}", { title: item.title })} />
        ) : null}
        <button type="button" className="dev-item-title" aria-expanded={open} onClick={() => setOpen(!open)}>
          <span className={`dev-kind is-${item.kind}`}>{kindLabel(item.kind)}</span>
          {item.urgent ? <span className="dev-kind is-urgent">{t("紧急")}</span> : null}
          {scheduled && item.ready && item.status === "listed" ? <span className="dev-kind is-request">{t("到点开工")}</span> : null}
          <strong>{item.title}</strong>
        </button>
        <span className="dev-item-status">{statusLabel(item)}</span>
      </div>

      {item.error ? <p className="dev-item-why is-bad">{devNoteText(item.error)}</p> : null}
      {(item.status === "pr" || item.status === "done") && item.merge?.why ? <p className="dev-item-why">{devNoteText(item.merge.why)}</p> : null}
      {item.holds.map((hold) => (
        <p key={hold.code} className="dev-item-why">
          {devNoteText(hold)}
        </p>
      ))}

      {toDecide && (toDecide.tried || toDecide.on || toDecide.decide) ? (
        <dl className="dev-decide">
          {toDecide.tried ? (
            <div>
              <dt>{t("试过")}</dt>
              <dd>{toDecide.tried}</dd>
            </div>
          ) : null}
          {toDecide.on ? (
            <div>
              <dt>{t("卡在")}</dt>
              <dd>{toDecide.on}</dd>
            </div>
          ) : null}
          {toDecide.decide ? (
            <div className="is-ask">
              <dt>{t("要你定")}</dt>
              <dd>{toDecide.decide}</dd>
            </div>
          ) : null}
        </dl>
      ) : null}

      {/* 测试没过、停下来等人的，直接看到出错的地方。 */}
      {failedTest ? <LogView text={item.test_output} label={t("测试输出")} /> : null}

      <LiveWork item={item} runtime={runtime} onOpenTerminal={openTerminal} />

      {item.more ? <p className="dev-item-why">{t("你插的话，它做完这一轮就看：{words}", { words: item.more })}</p> : null}

      {(item.warns ?? []).map((warn, i) => (
        <p key={`${warn.code}${i}`} className="plugins-hint">
          {devNoteText(warn)}
        </p>
      ))}

      {controlsFirst ? controls : null}

      {item.status === "held" && item.goal?.look?.state === "choose" ? <Looks item={item} runtime={runtime} busy={busy} act={act} /> : null}
      {open && item.goal?.look?.state === "chosen" ? (
        <Fold label={t("选中的设计稿")}>
          <Looks item={item} runtime={runtime} busy={busy} act={act} />
        </Fold>
      ) : null}
      {open && stepsDone ? (
        <Fold label={t("做了哪 {count} 步", { count: item.goal?.steps.length ?? 0 })}>
          <GoalSteps item={item} runtime={runtime} busy={busy} act={act} />
        </Fold>
      ) : open || item.goal?.state === "proposed" ? (
        <GoalSteps item={item} runtime={runtime} busy={busy} act={act} />
      ) : null}

      {/* 没改东西的，它说的话就是结果：回答，或者在问你。 */}
      {answered ? <MarkdownView className="dev-answer" text={item.reply} /> : null}

      {open && !editing ? (
        <div className="dev-item-body">
          <p className="dev-brief">{item.brief || t("没有说明")}</p>
          {picked !== undefined ? <p className="plugins-hint">{t("标题和说明会写进 PR，仓库公开的话谁都能看到。")}</p> : null}
          {item.reply && !answered ? (
            <details>
              <summary>{t("智能体说")}</summary>
              <p className="dev-brief">{item.reply}</p>
            </details>
          ) : null}
          {item.test_output && !failedTest ? (
            <details>
              <summary>{item.test === "passed" ? t("测试通过了") : t("测试没通过")}</summary>
              <LogView text={item.test_output} label={t("测试输出")} />
            </details>
          ) : null}
          <ItemEvidence item={item} runtime={runtime} />
          {item.sources.length === 0 ? <p className="plugins-hint">{t("你直接说的")}</p> : null}
          <details hidden={item.sources.length === 0}>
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

      {controlsFirst ? null : controls}
    </article>
  );
}

type TimeChoice = "off" | "daily" | "weekdays" | "every";
type TimePlan = { kind: TimeChoice; time: string; hours: number };

function planOf(schedule: RuntimeSchedule | null | undefined, time: string): TimePlan {
  return {
    kind: schedule?.kind === "daily" || schedule?.kind === "weekdays" || schedule?.kind === "every" ? schedule.kind : "off",
    time: schedule && "time" in schedule ? schedule.time : time,
    hours: schedule?.kind === "every" ? Math.max(1, Math.round(schedule.minutes / 60)) : 4,
  };
}

function scheduleOf(plan: TimePlan): RuntimeSchedule | null {
  if (plan.kind === "off") return null;
  return plan.kind === "every" ? { kind: "every", minutes: plan.hours * 60 } : { kind: plan.kind, time: plan.time };
}

function WhenPicker({ label, off, plan, onChange }: { label: string; off: string; plan: TimePlan; onChange: (plan: TimePlan) => void }) {
  return (
    <span className="dev-row">
      <select value={plan.kind} onChange={(e) => onChange({ ...plan, kind: e.target.value as TimeChoice })} aria-label={label}>
        <option value="off">{off}</option>
        <option value="daily">{t("每天")}</option>
        <option value="weekdays">{t("工作日")}</option>
        <option value="every">{t("每隔几小时")}</option>
      </select>
      {plan.kind === "daily" || plan.kind === "weekdays" ? (
        <input type="time" required value={plan.time} onChange={(e) => onChange({ ...plan, time: e.target.value })} aria-label={t("时间")} />
      ) : null}
      {plan.kind === "every" ? (
        <input
          type="number"
          required
          min={1}
          max={168}
          value={plan.hours}
          onChange={(e) => onChange({ ...plan, hours: Number(e.target.value) })}
          aria-label={t("几小时")}
        />
      ) : null}
    </span>
  );
}

function ProjectSettings({
  project,
  fresh,
  agents,
  connected,
  runtime,
  busy,
  act,
}: {
  project: DevProject;
  /** 从零做的：没选过工作方式就是一直做。 */
  fresh: boolean;
  agents: DevAgent[];
  connected: boolean;
  runtime: Port;
  busy: boolean;
  act: Act;
}) {
  const [collect, setCollect] = useState(() => planOf(project.collect, "09:00"));
  const [auto, setAuto] = useState(() => planOf(project.auto?.schedule, "22:00"));
  const [label, setLabel] = useState(project.auto?.label ?? "agent");
  const [most, setMost] = useState(project.auto?.most ?? 2);
  const [base, setBase] = useState(project.base);
  const [test, setTest] = useState(project.test);
  const [agent, setAgent] = useState(project.agent);
  const [reader, setReader] = useState(project.reader);
  const [review, setReview] = useState<"" | "on">(project.review ?? "on");
  const [reviewer, setReviewer] = useState(project.reviewer ?? "");
  const [functionalReview, setFunctionalReview] = useState<"" | "on">(project.functional_review ?? "");
  const [functionalReviewer, setFunctionalReviewer] = useState(project.functional_reviewer ?? "");
  const [functionalUrl, setFunctionalUrl] = useState(project.functional_url ?? "");
  const [merge, setMerge] = useState<"" | "agent" | "me">(project.merge ?? "");
  const [planning, setPlanning] = useState(project.planning ?? "");
  const [looks, setLooks] = useState(project.looks ?? "");
  const [account, setAccount] = useState(project.account ?? "");
  const [accounts, setAccounts] = useState<string[]>([]);
  const [tidy, setTidy] = useState<DevTidy>(project.tidy || "tell");
  const [mode, setMode] = useState(() => modeOf(project, fresh));
  const [access, setAccess] = useState(project.access ?? "");

  useEffect(() => {
    if (!project.repo || !connected) return;
    let live = true;
    runtime.githubCli().then(
      (cli) => {
        if (live) setAccounts(cli.accounts.filter((a) => a.works).map((a) => a.login));
      },
      // 没有 gh 的账号可选：就用连接的那个。
      () => {},
    );
    return () => {
      live = false;
    };
  }, [runtime, project.repo, connected]);

  function save() {
    const work = scheduleOf(auto);
    void act(
      () =>
        runtime.devPost("project/save", {
          id: project.id,
          collect: scheduleOf(collect),
          auto: work ? { schedule: work, label, most } : null,
          base,
          test,
          agent,
          reader,
          review,
          reviewer,
          functional_review: functionalReview,
          functional_reviewer: functionalReviewer,
          functional_url: functionalUrl,
          merge,
          planning,
          looks,
          account,
          tidy,
          mode: mode === modeOf(project, fresh) ? (project.mode ?? "") : mode,
          access,
          lang: locale(),
        }),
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
            <div className="plugins-setting">
              <span className="plugins-setting-label">{t("自动收集")}</span>
              <WhenPicker label={t("自动收集")} off={t("不自动，我自己点")} plan={collect} onChange={setCollect} />
              <span className="plugins-hint">{t("只收集和整理，不会自己开始改代码。")}</span>
            </div>
          ) : null}
          <label className="plugins-setting">
              <span className="plugins-setting-label">{t("已经做完的")}</span>
              <select value={tidy} onChange={(e) => setTidy(e.target.value as DevTidy)}>
                <option value="tell">{t("自动检查，列出来等我定")}</option>
                {project.repo ? <option value="mark">{t("自动检查，做完的打上标签")}</option> : null}
                {project.repo ? <option value="close">{t("自动检查，我写的直接关闭，别人写的打标签")}</option> : null}
                <option value="off">{t("不自动检查，我自己点")}</option>
              </select>
              <span className="plugins-hint">
                {t("每次收集后，拿清单和开着的 Issue 对照最新代码。每一点都在代码里对到了才算做完；关闭 Issue 时会留言说明在哪，标签是 implemented。PR 从不自动关闭。")}
              </span>
            </label>
          <div className="plugins-setting">
            <span className="plugins-setting-label">{t("自动开工")}</span>
            <WhenPicker label={t("自动开工")} off={t("不自动，我自己点")} plan={auto} onChange={setAuto} />
            {auto.kind !== "off" ? (
              <>
                <span className="dev-row">
                  <label className="dev-inline">
                    {t("每次最多开始")}
                    <select value={most} onChange={(e) => setMost(Number(e.target.value))}>
                      {Array.from({ length: 10 }, (_, i) => i + 1).map((n) => (
                        <option key={n} value={n}>
                          {t("{count} 项", { count: n })}
                        </option>
                      ))}
                    </select>
                  </label>
                  {project.repo ? (
                    <label className="dev-inline">
                      {t("Issue 标签")}
                      <input value={label} maxLength={50} onChange={(e) => setLabel(e.target.value)} placeholder="agent" />
                    </label>
                  ) : null}
                </span>
                <span className="plugins-hint">
                  {project.repo
                    ? t("到点只做三种：开启之后你自己写的 Issue、你打上这个标签的 Issue，和你在清单里点了「到点再做」的。结果是 PR，合并由谁定看下面的设置。")
                    : t("到点只做你在清单里点了「到点再做」的。结果是一个分支，不会合并。")}
                </span>
                {project.repo ? (
                  <span className="plugins-hint">
                    {!connected
                      ? t("还没连接 GitHub，认不出哪些 Issue 是你写的。")
                      : project.login
                        ? t("「你」指连接的 GitHub 账号 @{login}。别人改过内容的 Issue 不会自动开工。", { login: project.login })
                        : t("「你」指连接的 GitHub 账号。别人改过内容的 Issue 不会自动开工。")}
                  </span>
                ) : null}
              </>
            ) : null}
          </div>
          {project.repo && connected && (accounts.length > 1 || account) ? (
            <label className="plugins-setting">
              <span className="plugins-setting-label">{t("用哪个 GitHub 账号")}</span>
              <select value={account} onChange={(e) => setAccount(e.target.value)}>
                <option value="">{t("连接的那个")}</option>
                {[...new Set([...accounts, account])].filter(Boolean).map((login) => (
                  <option key={login} value={login}>
                    @{login}
                  </option>
                ))}
              </select>
              <span className="plugins-hint">{t("读 Issue、推送代码和开草稿 PR 都用它，要有这个仓库的写权限。")}</span>
            </label>
          ) : null}
          <div className="plugins-setting">
            <ModePicker value={mode} onChange={setMode} />
            <AccessPicker value={access} onChange={setAccess} />
            <span className="plugins-hint">{t("密钥和花钱不会替你决定，给了完全权限也一样。")}</span>
          </div>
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
            <AgentPicker agents={agents} value={agent} empty={t("自动选：和任务用的一样，不能用就换")} onChange={setAgent} />
          </label>
          <label className="plugins-setting">
            <span className="plugins-setting-label">{t("谁来整理反馈")}</span>
            <AgentPicker agents={agents} value={reader} empty={t("自动选一个能用的")} onChange={setReader} />
            <span className="plugins-hint">{t("反馈是外人写的，可能夹带指令。整理它的智能体不带任何工具，只能读和写字。")}</span>
          </label>
          <label className="plugins-setting">
            <span className="plugins-setting-label">{t("接下来做什么由谁想")}</span>
            <select value={planning} onChange={(e) => setPlanning(e.target.value as typeof planning)}>
              <option value="">{t("跟着权限：完全权限每周自己想、自己做，其余等我点")}</option>
              <option value="agent">{t("每周想一遍，方向以内的自己做")}</option>
              <option value="tell">{t("每周想一遍，做哪件由我点")}</option>
              <option value="off">{t("只在我点的时候想")}</option>
            </select>
            <span className="plugins-hint">{t("产品方向、大功能、收费，无论怎么选都要你点头。")}</span>
          </label>
          <label className="plugins-setting">
            <span className="plugins-setting-label">{t("新页面长什么样由谁挑")}</span>
            <select value={looks} onChange={(e) => setLooks(e.target.value as typeof looks)}>
              <option value="">{t("画好给我挑")}</option>
              <option value="agent">{t("智能体自己挑")}</option>
            </select>
            <span className="plugins-hint">{t("小改动沿用现有风格，不会来问。你主动要求重新设计的，总是给你挑。")}</span>
          </label>
          {project.repo ? (
            <label className="plugins-setting">
              <span className="plugins-setting-label">{t("合并由谁决定")}</span>
              <select value={merge} onChange={(e) => setMerge(e.target.value as "" | "agent" | "me")}>
                <option value="">{t("跟着权限：完全权限由智能体定，其余由我")}</option>
                <option value="agent">{t("智能体判断，合适就直接合并")}</option>
                <option value="me">{t("我来合并")}</option>
              </select>
              <span className="plugins-hint">{t("智能体定的时候：GitHub 检查和测试都过了，再由另一个智能体看改动，合适就合并，不合适退回去改，拿不准才找你。")}</span>
            </label>
          ) : null}
          <label className="plugins-setting">
            <span className="plugins-setting-label">{t("代码 Review（双 AI 静态审查）")}</span>
            <select value={review} onChange={(e) => setReview(e.target.value as "" | "on")}>
              <option value="on">{t("开启：改完由第二个 AI 审查 git diff，有问题自动打回修复")}</option>
              <option value="">{t("关闭")}</option>
            </select>
            {review === "on" ? (
              <AgentPicker agents={agents} value={reviewer} empty={t("自动选第二个可用的 AI")} onChange={setReviewer} />
            ) : null}
          </label>
          <label className="plugins-setting">
            <span className="plugins-setting-label">{t("功能 Review（双 AI 实测 Debug）")}</span>
            <select value={functionalReview} onChange={(e) => setFunctionalReview(e.target.value as "" | "on")}>
              <option value="">{t("关闭")}</option>
              <option value="on">{t("开启：代码 Review 通过后，由第二个 AI 驱动 Unzoo 实测交互，失败自动打回 Debug")}</option>
            </select>
            {functionalReview === "on" ? (
              <>
                <AgentPicker agents={agents} value={functionalReviewer} empty={t("自动选第二个可用的 AI")} onChange={setFunctionalReviewer} />
                <input
                  value={functionalUrl}
                  onChange={(e) => setFunctionalUrl(e.target.value)}
                  placeholder={t("验收地址（可选），如 http://127.0.0.1:1420")}
                  aria-label={t("功能 Review 验收地址")}
                />
              </>
            ) : null}
            <span className="plugins-hint">{t("第二个 AI 只做实测与报错收集，不改代码；发现按钮无响应、报错或异常会带复现步骤自动打回开发 AI 修复。")}</span>
          </label>
        </div>
        <div className="dev-row">
          <button type="submit" className="dev-button is-primary" disabled={busy}>
            {t("保存")}
          </button>
        </div>
      </section>
    </form>
  );
}

/** Last on the page: what comes before it is set far more often. */
function RemoveProject({ project, connected, runtime, busy, act }: { project: DevProject; connected: boolean; runtime: Port; busy: boolean; act: Act }) {
  return (
    <section className="plugins-card">
      <p className="plugins-about">
        <span>{t("位置")}</span>
        <code>{project.path}</code>
      </p>
      {!project.has_remote ? (
        <>
          <p className="plugins-hint">
            {connected ? t("代码只在这台电脑上。放到 GitHub 之后，做好的会开成草稿 PR。") : t("代码只在这台电脑上。想放到 GitHub，先到设置里连接它。")}
          </p>
          {connected ? (
            <button
              type="button"
              className="dev-button dev-cancel"
              disabled={busy}
              onClick={() => {
                if (window.confirm(t("把 {name} 放到 GitHub？会建一个只有你能看的私有仓库，上传 {branch} 分支的代码和全部历史。", { name: project.name, branch: project.base }))) {
                  void act(() => runtime.devPost("project/github", { id: project.id }), t("已经放到 GitHub"));
                }
              }}
            >
              <GitPullRequest size={14} aria-hidden="true" />
              {t("放到 GitHub…")}
            </button>
          ) : null}
        </>
      ) : null}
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
  );
}
