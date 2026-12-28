"use client";

import {
  AlertTriangle,
  ArrowLeft,
  ArrowUp,
  BookOpen,
  Bot,
  Check,
  ChevronDown,
  ChevronRight,
  Clock3,
  Code2,
  FileText,
  FolderOpen,
  LoaderCircle,
  MessageSquarePlus,
  Monitor,
  MoreHorizontal,
  Repeat,
  ShieldAlert,
  Square,
  Trash2,
  ExternalLink,
  Hand,
  X,
  GitBranch,
  Quote,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { TaskItem, TaskSchedule, TaskWatch, Weekday } from "./types";
import { dateLocale, t } from "./i18n";
import type { ApprovalDecision, TabView, TerminalScreen } from "./lib/provider";
import { ComputerPanel } from "./computer-panel";
import { AttachedChips, OwnCopyBar, ProposedMemories, QueuedMessages, SkippedChanges, StopEverything } from "./conversation-more";
import type { Attached, RuntimeMore, Space } from "./lib/runtime-more";
import { devErrorText } from "./lib/dev-work";
import { NewProjectFields, plainNewProject, startNewProject, useDevBoard, type DevPort } from "./new-project";
import { MarkdownView } from "./markdown-view";
import { dollars, guessMailHost, runFacts, type RuntimeActivity, type RuntimeHandover, type RuntimeHelper, type RuntimeThread, type RuntimeTurn } from "./lib/runtime-tasks";
import {
  activityLine,
  activitySummary,
  commitIntent,
  commitLine,
  computerOf,
  conversationExamples,
  softwareExamples,
  conversationStatus,
  conversationStatusLabel,
  decisionLabel,
  helperName,
  helperQuestions,
  helperStateLabel,
  intentLine,
  pendingQuestions,
  riskLabel,
  riskTone,
  sortConversations,
  turnLive,
  reachText,
} from "./lib/conversation";

const weekdays: Weekday[] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
const maxRequest = 8000;
const repeatOptions: TaskSchedule[] = ["仅运行一次", "每天", "工作日", "每周", "每隔", "定时一次"];
const everyOptions = [5, 15, 30, 60, 120, 240, 720, 1440];
const watchEveryOptions = [5, 15, 30, 60, 240, 1440];

/** 一个任务什么时候自己运行、交给谁。 */
export type ConversationPlan = {
  schedule: TaskSchedule;
  time: string;
  day: Weekday;
  every: number;
  at: string;
  watch: TaskWatch | null;
  triage: boolean;
  helperAgent: string;
  keepConversation: boolean;
  /** 邮件密码或日历地址，只在这次保存时交给系统凭据库。 */
  secret?: string;
};

/** 默认的“定时一次”：一小时后的整点，本地时间。 */
function nextHour(): string {
  const date = new Date(Date.now() + 60 * 60 * 1000);
  date.setMinutes(0, 0, 0);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:00`;
}

function everyLabel(minutes: number): string {
  if (minutes < 60) return t("每 {count} 分钟", { count: minutes });
  if (minutes === 60) return t("每小时");
  if (minutes % 1440 === 0) return t("每 {count} 天", { count: minutes / 1440 });
  return t("每 {count} 小时", { count: minutes / 60 });
}

function lookEveryLabel(minutes: number): string {
  if (minutes < 60) return t("每 {count} 分钟看一次", { count: minutes });
  if (minutes === 60) return t("每小时看一次");
  if (minutes === 1440) return t("每天看一次");
  return t("每 {count} 小时看一次", { count: minutes / 60 });
}

export type ConversationsProps = {
  tasks: TaskItem[];
  selectedId: string | null;
  onSelect: (taskId: string | null) => void;
  /** 每变一次就开一段新对话（顶栏的“新建”）。 */
  newNonce: number;
  /** Filled into the new conversation's box when `newNonce` changes; the person still sends it. */
  newText?: string;
  onStart: (request: string, space?: string) => Promise<string | null>;
  onFollowUp: (taskId: string, text: string, attached?: Attached[]) => Promise<void>;
  /** “软件开发”这种任务：交给它的项目，去那一页接着看。 */
  dev?: DevPort;
  notify?: (message: string) => void;
  onOpenProject?: (id: string) => void;
  /** 排队、记忆、选取网页元素这些。没有本机运行时就没有。 */
  more: RuntimeMore;
  spaces?: Space[];
  /** 改任务的几个选项：放在哪个工作区、要不要用自己的副本。 */
  onOptions: (taskId: string, options: Pick<TaskItem, "space" | "isolate">) => void;
  onStop: (taskId: string) => Promise<void>;
  onRename: (taskId: string, title: string) => void;
  onDelete: (taskId: string) => void;
  onSchedule: (taskId: string, plan: ConversationPlan) => void;
  /** 能长期负责一个任务的智能体（装好了、能托管的）。 */
  helperAgents?: { id: string; name: string; needsConsent?: boolean }[];
  onOpenOutput: (taskId: string, path: string) => void;
  onRevealFolder?: (path: string) => void;
  onDecide: (sessionId: string, requestId: string, decision: ApprovalDecision) => Promise<void>;
  loadThread: (taskId: string) => Promise<RuntimeThread>;
  scheduleLabel: (task: TaskItem) => string;
  /** 智能体的电脑：它用过的终端画面、网页截图，以及去真正的窗口里接手。 */
  loadScreen: (sessionId: string, fromLine?: number) => Promise<TerminalScreen>;
  sendKeys: (sessionId: string, input: string) => Promise<void>;
  loadTab: (tabId: string) => Promise<TabView>;
  onOpenTerminal: (sessionId: string) => Promise<void>;
  onShowTab: (tabId: string) => Promise<void>;
  /** 人做完了智能体请他接手的事（或者做不了）。 */
  onHandover: (sessionId: string, handoverId: string, done: boolean, note?: string) => Promise<void>;
  /** 让智能体把这段对话做过的事写成技能。 */
  onSaveSkill: (taskId: string) => Promise<void>;
  /** 打开设置里的技能。 */
  onOpenSkills: () => void;
  /** 智能体还没准备好时的提示（没装、没登录）。 */
  notice?: ReactNode;
  agentName?: string;
};

export function Conversations(props: ConversationsProps) {
  const { tasks, selectedId, onSelect } = props;
  const sorted = useMemo(() => sortConversations(tasks), [tasks]);
  const selected = tasks.find((task) => task.id === selectedId) ?? null;

  return (
    <section className={`conversations${selected ? " has-selection" : ""}`} aria-label={t("任务")}>
      <aside className="conversation-list" aria-label={t("任务列表")}>
        <button className="conversation-new" type="button" onClick={() => onSelect(null)}>
          <MessageSquarePlus size={16} aria-hidden="true" />
          {t("新任务")}
        </button>
        {sorted.length === 0 ? (
          <p className="conversation-list-empty">{t("还没有任务。")}</p>
        ) : (
          <ul>
            {sorted.map((task) => {
              const status = conversationStatus(task);
              const latest = task.runs?.[0];
              return (
                <li key={task.id}>
                  <button
                    type="button"
                    className={task.id === selectedId ? "active" : ""}
                    aria-current={task.id === selectedId ? "true" : undefined}
                    onClick={() => onSelect(task.id)}
                  >
                    <span className={`conversation-dot is-${status}`} aria-hidden="true" />
                    <span className="conversation-list-copy">
                      <strong>{task.title}</strong>
                      <small>
                        {/* 软件开发的一轮做完了，不等于软件做好了。 */}
                        {status === "done" && task.id.startsWith("dev-item-") ? t("软件开发") : conversationStatusLabel(status)}
                        {latest?.startedAt ? ` · ${shortTime(latest.startedAt)}` : ""}
                      </small>
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        )}
        <StopEverything
          more={props.more}
          busy={tasks.some((task) => task.status === "运行中" || Boolean(task.watch) || (task.schedule ?? "仅运行一次") !== "仅运行一次")}
        />
      </aside>

      <div className="conversation-main">
        {selected ? (
          <ConversationThread key={selected.id} {...props} task={selected} />
        ) : (
          <NewConversation {...props} />
        )}
      </div>
    </section>
  );
}

function shortTime(iso: string): string {
  const at = new Date(iso);
  if (Number.isNaN(at.getTime())) return "";
  const today = new Date();
  const sameDay = at.toDateString() === today.toDateString();
  return sameDay
    ? at.toLocaleTimeString(dateLocale(), { hour: "2-digit", minute: "2-digit", hour12: false })
    : at.toLocaleDateString(dateLocale(), { month: "short", day: "numeric" });
}

// ---- a new conversation -------------------------------------------------

let seededNonce = -1;

function NewConversation({ onStart, onSelect, newNonce, newText, notice, agentName, spaces = [], dev, notify, onOpenProject }: ConversationsProps) {
  const [text, setText] = useState("");
  const [kind, setKind] = useState<"task" | "software">("task");
  /** 软件开发：空的是新项目，不然是接着做的那个。 */
  const [project, setProject] = useState("");
  const [options, setOptions] = useState(plainNewProject);
  const software = kind === "software" && dev !== undefined;
  const board = useDevBoard(dev, software);
  const [space, setSpace] = useState("");
  const usable = spaces.filter((item) => !item.archived);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const input = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    // Once per request: coming back to an empty new conversation later starts empty.
    if (newText && seededNonce !== newNonce) {
      seededNonce = newNonce;
      // A request handed over from elsewhere, filled in once per new conversation.
      // eslint-disable-next-line react-hooks/set-state-in-effect
      setText(newText);
      setKind("task");
    }
    input.current?.focus();
    // Only a new conversation takes the text, not a later change of it.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [newNonce]);

  async function send() {
    const request = text.trim();
    if (!request || busy) {
      if (!request) setError(software ? t("写下你想做什么软件") : t("写下你想让智能体做什么"));
      input.current?.focus();
      return;
    }
    setBusy(true);
    setError(null);
    try {
      if (software && dev) {
        let opened = project;
        if (project) {
          await dev.devPost("goal", { project, text: request });
        } else {
          const made = await startNewProject(dev, request, options);
          if (made.warning) notify?.(made.warning);
          opened = made.id;
        }
        setText("");
        onOpenProject?.(opened);
        return;
      }
      const id = await onStart(request, space || undefined);
      if (id) {
        setText("");
        onSelect(id);
      }
    } catch (failure) {
      setError(software ? devErrorText(failure) : failure instanceof Error ? failure.message : String(failure));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="conversation-start">
      <h2>{software ? t("想做什么软件？") : t("想让智能体做什么？")}</h2>
      {dev ? (
        <div className="conversation-kinds" role="radiogroup" aria-label={t("任务类型")}>
          {(["task", "software"] as const).map((one) => (
            <button
              key={one}
              type="button"
              role="radio"
              aria-checked={kind === one}
              className={kind === one ? "is-active" : ""}
              onClick={() => {
                setKind(one);
                setError(null);
                input.current?.focus();
              }}
            >
              {one === "task" ? <MessageSquarePlus size={14} aria-hidden="true" /> : <Code2 size={14} aria-hidden="true" />}
              {one === "task" ? t("日常任务") : t("软件开发")}
            </button>
          ))}
        </div>
      ) : null}
      <p>
        {software
          ? t("说清楚做什么、给谁用。它先列出步骤，你同意了再一步步写，每一步都要检查通过。")
          : agentName
          ? t("{agent} 会用这台电脑上的终端和浏览器去做，有风险的操作会先问你。", { agent: agentName })
          : t("智能体会用这台电脑上的终端和浏览器去做，有风险的操作会先问你。")}
      </p>
      {notice}
      <Composer
        value={text}
        onChange={(value) => {
          setText(value);
          if (error) setError(null);
        }}
        onSend={send}
        busy={busy}
        inputRef={input}
        placeholder={
          software
            ? project
              ? t("比如：支持深色模式，所有页面都要能看清")
              : t("想做什么、给谁用，比如：做一个记账网页，能记收支、按月看统计")
            : t("比如：打开我们官网，检查每个页面有没有失效的链接，整理成一张表")
        }
        large
      />
      {software && (board?.projects.length ?? 0) > 0 ? (
        <label className="conversation-space">
          {t("哪个项目")}
          <select value={project} onChange={(event) => setProject(event.target.value)}>
            <option value="">{t("新建一个")}</option>
            {board?.projects.map((item) => (
              <option key={item.id} value={item.id}>
                {item.name}
              </option>
            ))}
          </select>
        </label>
      ) : null}
      {software && !project ? (
        <NewProjectFields board={board} value={options} onChange={setOptions} notify={(message) => notify?.(message)} />
      ) : null}
      {!software && usable.length > 0 && (
        <label className="conversation-space">
          {t("放在")}
          <select value={space} onChange={(event) => setSpace(event.target.value)}>
            <option value="">{t("不分工作区")}</option>
            {usable.map((item) => (
              <option key={item.id} value={item.id}>
                {item.name}
              </option>
            ))}
          </select>
        </label>
      )}
      {error && (
        <p className="conversation-error" role="alert">
          {error}
        </p>
      )}
      <div className="conversation-examples" aria-label={t("示例")}>
        {(software ? (project ? [] : softwareExamples()) : conversationExamples()).map((example) => (
          <button
            key={example}
            type="button"
            onClick={() => {
              setText(example);
              input.current?.focus();
            }}
          >
            {example}
          </button>
        ))}
      </div>
    </div>
  );
}

function Composer({
  value,
  onChange,
  onSend,
  onStop,
  busy,
  running,
  inputRef,
  placeholder,
  large,
}: {
  value: string;
  onChange: (value: string) => void;
  onSend: () => void;
  onStop?: () => void;
  busy?: boolean;
  running?: boolean;
  inputRef?: React.RefObject<HTMLTextAreaElement | null>;
  placeholder: string;
  large?: boolean;
}) {
  return (
    <div className={`conversation-composer${large ? " is-large" : ""}`}>
      <textarea
        ref={inputRef}
        value={value}
        maxLength={maxRequest}
        rows={large ? 4 : 2}
        aria-label={placeholder}
        placeholder={placeholder}
        onChange={(event) => onChange(event.target.value)}
        onKeyDown={(event) => {
          // 回车发送，Shift + 回车换行；输入法正在选字时的回车不算。
          if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
            event.preventDefault();
            onSend();
          }
        }}
      />
      <div className="conversation-composer-actions">
        <small>{t("回车发送，Shift + 回车换行")}</small>
        {running && onStop ? (
          <button className="conversation-stop" type="button" onClick={onStop} aria-label={t("停下")} title={t("停下")}>
            <Square size={14} aria-hidden="true" />
            {t("停下")}
          </button>
        ) : (
          <button
            className="conversation-send"
            type="button"
            onClick={onSend}
            disabled={busy}
            aria-label={t("发送")}
            title={t("发送")}
          >
            {busy ? <LoaderCircle size={16} className="spin" aria-hidden="true" /> : <ArrowUp size={16} aria-hidden="true" />}
          </button>
        )}
      </div>
    </div>
  );
}

// ---- one conversation ---------------------------------------------------

function ConversationThread(props: ConversationsProps & { task: TaskItem }) {
  const { task, loadThread, onFollowUp, onStop, onSelect } = props;
  const [thread, setThread] = useState<RuntimeThread | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [text, setText] = useState("");
  const [sending, setSending] = useState<string | null>(null);
  const [sendError, setSendError] = useState<string | null>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const stick = useRef(true);
  const input = useRef<HTMLTextAreaElement>(null);
  /** 人开关过“电脑”面板就照人的来；null 是还没动过。 */
  const [computerOpen, setComputerOpen] = useState<boolean | null>(null);
  const [attached, setAttached] = useState<Attached[]>([]);
  const [watchSeed, setWatchSeed] = useState<WatchSeed | null>(null);
  /** 排队的话变了，重新读一次。 */
  const [changed, setChanged] = useState(0);
  const attach = (item: Attached) => {
    setAttached((now) => [...now, item].slice(-10));
    input.current?.focus();
  };

  const live = thread?.turns.some(turnLive) ?? false;
  const running = live || task.status === "运行中";
  // 列表那边看到的变化（新的一轮、状态变了）也要重新读一次。
  const signature = `${task.runs?.length ?? 0}:${task.runs?.[0]?.id ?? ""}:${task.runs?.[0]?.status ?? ""}:${task.status}`;

  useEffect(() => {
    let alive = true;
    const load = () =>
      loadThread(task.id).then(
        (value) => {
          if (!alive) return;
          setThread(value);
          setLoadError(null);
        },
        (error: unknown) => {
          if (alive) setLoadError(error instanceof Error ? error.message : String(error));
        },
      );
    void load();
    const timer = running ? window.setInterval(() => void load(), 1000) : undefined;
    return () => {
      alive = false;
      if (timer) window.clearInterval(timer);
    };
  }, [task.id, loadThread, running, signature, changed]);

  // 发出去的话出现在对话里了，就不再单独显示。
  useEffect(() => {
    if (sending && thread?.turns.some((turn) => turn.prompt === sending)) setSending(null);
  }, [thread, sending]);

  // 新内容来了就跟到底，除非人往上翻了。
  useEffect(() => {
    const box = scroller.current;
    if (box && stick.current) box.scrollTop = box.scrollHeight;
  }, [thread, sending]);

  async function send() {
    const message = text.trim();
    if (!message) {
      input.current?.focus();
      return;
    }
    if (running) {
      try {
        await props.more.queue(task.id, message, attached);
        setSendError(null);
        setText("");
        setAttached([]);
        setChanged((n) => n + 1);
      } catch (error) {
        setSendError(t("没发出去：{message}", { message: error instanceof Error ? error.message : String(error) }));
      }
      return;
    }
    setSendError(null);
    const along = attached;
    setAttached([]);
    setSending(message);
    setText("");
    stick.current = true;
    try {
      await onFollowUp(task.id, message, along);
    } catch (error) {
      setSending(null);
      setAttached(along);
      setText(message);
      setSendError(t("没发出去：{message}", { message: error instanceof Error ? error.message : String(error) }));
    }
  }

  const turns = thread?.turns ?? [];
  const computer = computerOf(turns);
  const hasComputer = computer.terminals.length + computer.tabs.length > 0;
  // 没人动过开关时：智能体一用终端或浏览器就打开，让人看得见它在做什么；
  // 打开了就留着，不在这一轮结束时突然收起。
  const autoOpen = computerOpen === null && hasComputer && live;
  useEffect(() => {
    if (autoOpen) setComputerOpen(true);
  }, [autoOpen]);
  const showComputer = computerOpen ?? autoOpen;
  return (
    <div className="conversation-thread">
      <ThreadHeader
        {...props}
        thread={thread}
        onBack={() => onSelect(null)}
        computerOpen={showComputer}
        computerCount={computer.terminals.length + computer.tabs.length}
        onToggleComputer={() => setComputerOpen(!showComputer)}
        watchSeed={watchSeed}
        canSaveSkill={!running && turns.some((turn) => turn.state === "succeeded")}
      />
      <div className={`conversation-columns${showComputer ? " with-computer" : ""}`}>
      <div className="conversation-column">
      <div
        className="conversation-scroll"
        ref={scroller}
        onScroll={(event) => {
          const box = event.currentTarget;
          stick.current = box.scrollHeight - box.scrollTop - box.clientHeight < 48;
        }}
      >
        {loadError && !thread && (
          <p className="conversation-error" role="alert">
            {t("读不到这个任务：{message}", { message: loadError })}
          </p>
        )}
        {!thread && !loadError && (
          <p className="conversation-loading">
            <LoaderCircle size={16} className="spin" aria-hidden="true" /> {t("正在读取任务")}
          </p>
        )}
        {thread && turns.length === 0 && !sending && (
          <div className="conversation-turn">
            <UserMessage text={task.description || task.title} note={props.scheduleLabel(task)} />
            <p className="conversation-quiet">{t("还没有运行过。")}</p>
          </div>
        )}
        {turns.map((turn, index) => (
          <Turn key={turn.id} {...props} turn={turn} first={index === 0} onQuote={(text) => attach({ kind: "quote", text })} />
        ))}
        <QueuedMessages items={thread?.queued ?? []} taskId={task.id} more={props.more} onChanged={() => setChanged((n) => n + 1)} />
        {sending && (
          <div className="conversation-turn">
            <UserMessage text={sending} />
            <p className="conversation-working">
              <LoaderCircle size={15} className="spin" aria-hidden="true" /> {t("正在交给智能体")}
            </p>
          </div>
        )}
      </div>
      <div className="conversation-footer">
        <SkippedChanges items={thread?.watch_status?.skipped ?? []} taskId={task.id} more={props.more} />
        {thread?.copy && <OwnCopyBar taskId={task.id} running={running} more={props.more} version={signature} />}
        <AttachedChips items={attached} onRemove={(index) => setAttached((now) => now.filter((_, i) => i !== index))} />
        {sendError && (
          <p className="conversation-error" role="alert">
            {sendError}
          </p>
        )}
        <Composer
          value={text}
          onChange={setText}
          onSend={send}
          onStop={() => void onStop(task.id)}
          running={running && !sending}
          busy={Boolean(sending)}
          inputRef={input}
          placeholder={running ? t("它在做的时候也可以说：排队等着，这一轮做完就发") : t("接着说：追问、纠正，或者让它继续")}
        />
      </div>
      </div>
      {showComputer && (
        <ComputerPanel
          terminals={computer.terminals}
          tabs={computer.tabs}
          live={live}
          loadScreen={props.loadScreen}
          sendKeys={props.sendKeys}
          loadTab={props.loadTab}
          onOpenTerminal={props.onOpenTerminal}
          onShowTab={props.onShowTab}
          onClose={() => setComputerOpen(false)}
          taskId={task.id}
          more={props.more}
          onAttach={attach}
          onWatchPart={setWatchSeed}
        />
      )}
      </div>
    </div>
  );
}

type WatchSeed = { url: string; selector: string; part: string };

function ThreadHeader({
  task,
  watchSeed,
  more,
  spaces = [],
  onOptions,
  thread,
  onBack,
  onRename,
  onDelete,
  onSchedule,
  onRevealFolder,
  scheduleLabel,
  computerOpen,
  computerCount,
  onToggleComputer,
  canSaveSkill,
  onSaveSkill,
  helperAgents = [],
}: ConversationsProps & {
  task: TaskItem;
  thread: RuntimeThread | null;
  onBack: () => void;
  computerOpen: boolean;
  computerCount: number;
  onToggleComputer: () => void;
  canSaveSkill: boolean;
  /** 在智能体的网页上选了一块要盯着的：打开“重复”并填好。 */
  watchSeed: WatchSeed | null;
}) {
  const [renaming, setRenaming] = useState(false);
  const [title, setTitle] = useState(task.title);
  const [menu, setMenu] = useState<null | "repeat" | "more">(null);
  const [schedule, setSchedule] = useState<TaskSchedule>(task.schedule ?? "仅运行一次");
  const [time, setTime] = useState(task.scheduleTime ?? "09:00");
  const [day, setDay] = useState<Weekday>(task.scheduleDay ?? "周一");
  const [every, setEvery] = useState(task.scheduleEvery ?? 60);
  const [at, setAt] = useState(task.scheduleAt ?? nextHour());
  const [watchKind, setWatchKind] = useState<"" | TaskWatch["kind"]>(task.watch?.kind ?? "");
  const [watchUrl, setWatchUrl] = useState(task.watch?.kind === "web" ? task.watch.url : "");
  const [watchEvery, setWatchEvery] = useState(task.watch?.kind === "web" ? task.watch.everyMinutes : 30);
  const [watchPart, setWatchPart] = useState<{ selector: string; part: string } | null>(
    task.watch?.kind === "web" && task.watch.selector ? { selector: task.watch.selector, part: task.watch.part ?? "" } : null,
  );
  const [triage, setTriage] = useState(task.watch ? task.triage === true : true);
  useEffect(() => {
    if (!watchSeed) return;
    // Handed over from the computer panel, once per pick.
    /* eslint-disable react-hooks/set-state-in-effect */
    setWatchKind("web");
    setWatchUrl(watchSeed.url);
    setWatchPart({ selector: watchSeed.selector, part: watchSeed.part });
    setMenu("repeat");
    /* eslint-enable react-hooks/set-state-in-effect */
  }, [watchSeed]);
  const [watchPath, setWatchPath] = useState(task.watch?.kind === "folder" ? task.watch.path : "");
  const [mailAddress, setMailAddress] = useState(task.watch?.kind === "mail" ? task.watch.address : "");
  const [mailHost, setMailHost] = useState(task.watch?.kind === "mail" ? task.watch.host : "");
  const [mailFilter, setMailFilter] = useState(task.watch?.kind === "mail" ? task.watch.filter : "");
  const [calendarBefore, setCalendarBefore] = useState(task.watch?.kind === "calendar" ? task.watch.minutesBefore : 15);
  const [hookHash, setHookHash] = useState(task.watch?.kind === "hook" ? task.watch.keyHash : "");
  /** 刚做好的地址：只显示这一次。 */
  const [hookAddresses, setHookAddresses] = useState<string[]>([]);
  const [hookError, setHookError] = useState<string | null>(null);
  async function newHook() {
    try {
      const made = await more.hookKey();
      setHookHash(made.key_hash);
      setHookAddresses(made.addresses);
      setHookError(null);
    } catch (failure) {
      setHookError(failure instanceof Error ? failure.message : String(failure));
    }
  }
  const [secret, setSecret] = useState("");
  const [helperAgent, setHelperAgent] = useState(task.helperAgent ?? "");
  const [keepConversation, setKeepConversation] = useState(task.keepConversation === true);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const folder = thread?.workdir ?? thread?.turns.at(-1)?.workdir ?? null;
  const repeating = (task.schedule && task.schedule !== "仅运行一次") || Boolean(task.watch);
  const watch: TaskWatch | null =
    watchKind === "web"
      ? { kind: "web", url: watchUrl.trim(), everyMinutes: watchEvery, ...(watchPart ?? {}) }
      : watchKind === "folder"
        ? { kind: "folder", path: watchPath.trim() }
        : watchKind === "mail"
          ? { kind: "mail", address: mailAddress.trim(), host: mailHost.trim(), filter: mailFilter.trim() }
          : watchKind === "calendar"
            ? { kind: "calendar", minutesBefore: calendarBefore }
            : watchKind === "hook"
              ? { kind: "hook", keyHash: hookHash }
              : null;
  // 换了监视的种类，之前存的密码或地址就不算数了。
  const secretKept = task.watchHasSecret === true && task.watch?.kind === watchKind;
  const needsSecret = (watchKind === "mail" || watchKind === "calendar") && !secretKept && !secret.trim();
  const guessedHost = guessMailHost(mailAddress);
  const watchInvalid =
    (watch?.kind === "web" && !/^https?:\/\/\S+$/i.test(watch.url)) ||
    (watch?.kind === "folder" && !watch.path) ||
    (watch?.kind === "mail" && (!/^[^@\s]+@[^@\s]+$/.test(watch.address) || (!watch.host && !guessedHost))) ||
    (watch?.kind === "calendar" && secret.trim() !== "" && !/^(https?|webcal):\/\//i.test(secret.trim())) ||
    (watch?.kind === "hook" && !watch.keyHash) ||
    needsSecret;
  const atInvalid = schedule === "定时一次" && !/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}$/.test(at);

  useEffect(() => setTitle(task.title), [task.title]);

  function saveTitle() {
    const next = title.trim();
    setRenaming(false);
    if (next && next !== task.title) onRename(task.id, next);
    else setTitle(task.title);
  }

  return (
    <header className="conversation-header">
      <button className="conversation-back" type="button" onClick={onBack} aria-label={t("返回任务列表")}>
        <ArrowLeft size={16} aria-hidden="true" />
      </button>
      {renaming ? (
        <input
          className="conversation-title-input"
          value={title}
          autoFocus
          maxLength={120}
          aria-label={t("任务名称")}
          onChange={(event) => setTitle(event.target.value)}
          onBlur={saveTitle}
          onKeyDown={(event) => {
            if (event.key === "Enter") saveTitle();
            if (event.key === "Escape") {
              setTitle(task.title);
              setRenaming(false);
            }
          }}
        />
      ) : (
        <button className="conversation-title" type="button" onClick={() => setRenaming(true)} title={t("点击改名")}>
          {task.title}
        </button>
      )}
      <div className="conversation-header-actions">
        {folder && onRevealFolder && (
          <button type="button" onClick={() => onRevealFolder(folder)} title={folder}>
            <FolderOpen size={15} aria-hidden="true" />
            <span>{t("文件夹")}</span>
          </button>
        )}
        <button
          type="button"
          className={computerOpen ? "is-on" : ""}
          aria-pressed={computerOpen}
          onClick={onToggleComputer}
          title={t("智能体的电脑")}
        >
          <Monitor size={15} aria-hidden="true" />
          <span>{computerCount ? t("电脑 · {count}", { count: computerCount }) : t("电脑")}</span>
        </button>
        <button
          type="button"
          className={repeating ? "is-on" : ""}
          aria-expanded={menu === "repeat"}
          onClick={() => setMenu(menu === "repeat" ? null : "repeat")}
        >
          <Repeat size={15} aria-hidden="true" />
          <span>{repeating ? scheduleLabel(task) : t("重复")}</span>
        </button>
        <button
          type="button"
          aria-label={t("更多")}
          aria-expanded={menu === "more"}
          onClick={() => setMenu(menu === "more" ? null : "more")}
        >
          <MoreHorizontal size={16} aria-hidden="true" />
        </button>
      </div>

      {menu === "repeat" && (
        <div className="conversation-popover is-plan" role="dialog" aria-label={t("重复运行")}>
          <p>{t("按时、或者有变化时，把第一句需求再交给智能体做一次，结果接在这个任务后面。")}</p>
          <div className="conversation-segmented" role="radiogroup" aria-label={t("运行频率")}>
            {repeatOptions.map((option) => (
              <button
                key={option}
                type="button"
                role="radio"
                aria-checked={schedule === option}
                className={schedule === option ? "active" : ""}
                onClick={() => setSchedule(option)}
              >
                {option === "仅运行一次" ? t("不重复") : t(option)}
              </button>
            ))}
          </div>
          {(schedule === "每天" || schedule === "工作日" || schedule === "每周") && (
            <div className="conversation-popover-row">
              {schedule === "每周" && (
                <select value={day} aria-label={t("星期")} onChange={(event) => setDay(event.target.value as Weekday)}>
                  {weekdays.map((weekday) => (
                    <option key={weekday} value={weekday}>
                      {t(weekday)}
                    </option>
                  ))}
                </select>
              )}
              <input type="time" value={time} aria-label={t("时间")} onChange={(event) => setTime(event.target.value || "09:00")} />
            </div>
          )}
          {schedule === "每隔" && (
            <div className="conversation-popover-row">
              <select value={every} aria-label={t("间隔")} onChange={(event) => setEvery(Number(event.target.value))}>
                {(everyOptions.includes(every) ? everyOptions : [...everyOptions, every].sort((a, b) => a - b)).map((minutes) => (
                  <option key={minutes} value={minutes}>
                    {everyLabel(minutes)}
                  </option>
                ))}
              </select>
            </div>
          )}
          {schedule === "定时一次" && (
            <div className="conversation-popover-row">
              <input type="datetime-local" value={at} aria-label={t("运行时间")} onChange={(event) => setAt(event.target.value)} />
            </div>
          )}

          <label className="conversation-popover-label" htmlFor={`watch-${task.id}`}>
            {t("有变化时也运行")}
          </label>
          <div className="conversation-popover-row">
            <select
              id={`watch-${task.id}`}
              value={watchKind}
              onChange={(event) => setWatchKind(event.target.value as "" | TaskWatch["kind"])}
            >
              <option value="">{t("不监视")}</option>
              <option value="web">{t("网页内容变了")}</option>
              <option value="folder">{t("文件夹里有新文件")}</option>
              <option value="mail">{t("收到新邮件")}</option>
              <option value="calendar">{t("日历里的日程快开始了")}</option>
              <option value="hook">{t("别的程序发来通知（Webhook）")}</option>
            </select>
            {watchKind === "calendar" && (
              <select value={calendarBefore} aria-label={t("提前多久")} onChange={(event) => setCalendarBefore(Number(event.target.value))}>
                {[0, 5, 10, 15, 30, 60, 120].map((minutes) => (
                  <option key={minutes} value={minutes}>
                    {minutes === 0 ? t("开始时") : t("提前 {count} 分钟", { count: minutes })}
                  </option>
                ))}
              </select>
            )}
            {watchKind === "web" && (
              <select value={watchEvery} aria-label={t("多久看一次")} onChange={(event) => setWatchEvery(Number(event.target.value))}>
                {(watchEveryOptions.includes(watchEvery) ? watchEveryOptions : [...watchEveryOptions, watchEvery].sort((a, b) => a - b)).map(
                  (minutes) => (
                    <option key={minutes} value={minutes}>
                      {lookEveryLabel(minutes)}
                    </option>
                  ),
                )}
              </select>
            )}
          </div>
          {watchKind === "web" && (
            <div className="conversation-popover-row">
              <input
                type="url"
                value={watchUrl}
                placeholder="https://"
                aria-label={t("要看的网页")}
                onChange={(event) => setWatchUrl(event.target.value)}
              />
            </div>
          )}
          {watchKind === "web" && watchPart && (
            <p className="conversation-popover-note">
              {t("只看这一块：{part}", { part: watchPart.part || watchPart.selector })}{" "}
              <button type="button" className="link-button" onClick={() => setWatchPart(null)}>
                {t("改看整页")}
              </button>
            </p>
          )}
          {watchKind === "folder" && (
            <div className="conversation-popover-row">
              <input
                value={watchPath}
                placeholder={t("文件夹路径")}
                aria-label={t("要看的文件夹")}
                onChange={(event) => setWatchPath(event.target.value)}
              />
            </div>
          )}
          {watchKind === "mail" && (
            <>
              <div className="conversation-popover-row">
                <input
                  type="email"
                  value={mailAddress}
                  placeholder={t("邮箱地址")}
                  aria-label={t("邮箱地址")}
                  onChange={(event) => setMailAddress(event.target.value)}
                />
              </div>
              <div className="conversation-popover-row">
                <input
                  type="password"
                  value={secret}
                  autoComplete="new-password"
                  placeholder={secretKept ? t("已保存，不改就留空") : t("应用专用密码或授权码")}
                  aria-label={t("应用专用密码或授权码")}
                  onChange={(event) => setSecret(event.target.value)}
                />
              </div>
              <div className="conversation-popover-row">
                <input
                  value={mailHost}
                  placeholder={guessedHost ?? t("收信服务器（IMAP），例如 imap.example.com")}
                  aria-label={t("收信服务器")}
                  onChange={(event) => setMailHost(event.target.value)}
                />
              </div>
              <div className="conversation-popover-row">
                <input
                  value={mailFilter}
                  placeholder={t("只看发件人或标题含这些词的（逗号分隔，可不填）")}
                  aria-label={t("筛选")}
                  onChange={(event) => setMailFilter(event.target.value)}
                />
              </div>
              <p className="conversation-popover-note">
                {t("只读收件箱，不会把邮件标成已读。用邮箱的应用专用密码或授权码，不是登录密码；它只存在这台电脑的凭据库里，智能体拿不到。")}
              </p>
            </>
          )}
          {watchKind === "calendar" && (
            <>
              <div className="conversation-popover-row">
                <input
                  type="password"
                  value={secret}
                  autoComplete="off"
                  placeholder={secretKept ? t("已保存，不改就留空") : t("日历的 iCal 私密地址（https:// 或 webcal://）")}
                  aria-label={t("日历的 iCal 私密地址")}
                  onChange={(event) => setSecret(event.target.value)}
                />
              </div>
              <p className="conversation-popover-note">
                {t("在 Google 日历的“设置和共享”里复制“iCal 格式的私密地址”，Outlook 和 iCloud 用发布或共享出来的日历链接。地址只存在这台电脑的凭据库里。")}
              </p>
            </>
          )}
          {watchKind === "hook" && (
            <>
              {hookAddresses.map((address) => (
                <div className="conversation-popover-row" key={address}>
                  <input readOnly value={address} aria-label={t("通知地址")} onFocus={(event) => event.target.select()} />
                  <button type="button" className="link-button" onClick={() => void navigator.clipboard?.writeText(address)}>
                    {t("复制")}
                  </button>
                </div>
              ))}
              <p className="conversation-popover-note">
                {hookAddresses.length
                  ? t("现在就复制好：地址只显示这一次，保存后才生效。知道地址的人就能让这个任务运行，别贴到公开的地方。")
                  : hookHash
                    ? t("地址已经做好，不会再显示。忘了就换一个，旧的随即作废。")
                    : t("做一个只属于这个任务的地址，让别的程序（构建工具、脚本、家里的设备）用 POST 发消息过来就运行。")}{" "}
                <button type="button" className="link-button" onClick={() => void newHook()}>
                  {hookHash ? t("换一个地址") : t("生成地址")}
                </button>
              </p>
              <p className="conversation-popover-note">
                {t("只有这台电脑能用 127.0.0.1 的地址；打开“手机访问”后，同一局域网和 Tailscale 里的设备也能发，不经过我们的服务器。")}
              </p>
              {hookError && <p className="conversation-popover-error">{t("没能做成：{error}", { error: hookError })}</p>}
            </>
          )}
          {watchKind && (
            <label className="conversation-popover-check">
              <input type="checkbox" checked={triage} onChange={(event) => setTriage(event.target.checked)} />
              <span>{t("先看一眼：明显无关的变化不运行，省用量。拿不准的照常运行，跳过的会列出来（Claude Code 和 Codex 支持）")}</span>
            </label>
          )}
          {watchKind === "web" && <p className="conversation-popover-note">{t("用智能体的浏览器身份打开，要登录才能看的页面也行。")}</p>}
          {task.watchError && watchKind && (
            <p className="conversation-popover-error">{t("上次查看出错：{error}", { error: task.watchError })}</p>
          )}

          <label className="conversation-popover-label" htmlFor={`helper-${task.id}`}>
            {t("交给")}
          </label>
          <div className="conversation-popover-row">
            <select id={`helper-${task.id}`} value={helperAgent} onChange={(event) => setHelperAgent(event.target.value)}>
              <option value="">{t("默认智能体")}</option>
              {helperAgents.map((agent) => (
                <option key={agent.id} value={agent.id} disabled={agent.needsConsent && agent.id !== helperAgent}>
                  {agent.needsConsent ? t("{name}（先在设置里确认）", { name: agent.name }) : agent.name}
                </option>
              ))}
            </select>
          </div>
          <label className="conversation-popover-check">
            <input type="checkbox" checked={keepConversation} onChange={(event) => setKeepConversation(event.target.checked)} />
            <span>{t("长期负责：每次接着上一次的对话，记得之前做过什么")}</span>
          </label>

          <footer>
            <button type="button" onClick={() => setMenu(null)}>
              {t("取消")}
            </button>
            <button
              className="primary"
              type="button"
              disabled={Boolean(watchInvalid) || atInvalid}
              onClick={() => {
                onSchedule(task.id, {
                  schedule,
                  time,
                  day,
                  every,
                  at,
                  watch,
                  triage: triage && watch !== null,
                  helperAgent,
                  keepConversation,
                  secret: watchKind === "mail" || watchKind === "calendar" ? secret.trim() || undefined : undefined,
                });
                setSecret("");
                setMenu(null);
              }}
            >
              {t("保存")}
            </button>
          </footer>
        </div>
      )}

      {menu === "more" && (
        <div className="conversation-popover is-menu" role="menu">
          <button type="button" role="menuitem" onClick={() => { setRenaming(true); setMenu(null); }}>
            {t("改名")}
          </button>
          <button
            type="button"
            role="menuitem"
            disabled={!canSaveSkill}
            title={canSaveSkill ? undefined : t("等这个任务做成一次、而且没有在做的时候才能存")}
            onClick={() => {
              setMenu(null);
              void onSaveSkill(task.id);
            }}
          >
            <BookOpen size={14} aria-hidden="true" />
            {t("存为技能")}
          </button>
          <button
            type="button"
            role="menuitemcheckbox"
            aria-checked={task.isolate === true}
            title={t("工作文件夹是 git 项目时，它在自己的副本和分支里改，满意了再合进你的文件夹。几个任务可以同时改一个项目。")}
            onClick={() => onOptions(task.id, { space: task.space, isolate: !task.isolate || undefined })}
          >
            {task.isolate ? <Check size={14} aria-hidden="true" /> : <GitBranch size={14} aria-hidden="true" />}
            {t("在自己的副本里改代码")}
          </button>
          {spaces.length > 0 && (
            <label className="conversation-space">
              {t("工作区")}
              <select
                value={task.space ?? ""}
                onChange={(event) => onOptions(task.id, { space: event.target.value || undefined, isolate: task.isolate })}
              >
                <option value="">{t("不分工作区")}</option>
                {spaces
                  .filter((item) => !item.archived || item.id === task.space)
                  .map((item) => (
                    <option key={item.id} value={item.id}>
                      {item.name}
                    </option>
                  ))}
              </select>
            </label>
          )}
          {confirmDelete ? (
            <button
              type="button"
              role="menuitem"
              className="danger"
              onClick={() => {
                setMenu(null);
                onDelete(task.id);
              }}
            >
              <Trash2 size={14} aria-hidden="true" />
              {t("确定删除这个任务")}
            </button>
          ) : (
            <button type="button" role="menuitem" className="danger" onClick={() => setConfirmDelete(true)}>
              <Trash2 size={14} aria-hidden="true" />
              {t("删除")}
            </button>
          )}
        </div>
      )}
    </header>
  );
}

function UserMessage({ text, note }: { text: string; note?: string }) {
  return (
    <div className="conversation-user">
      {note && (
        <small>
          <Clock3 size={12} aria-hidden="true" /> {note}
        </small>
      )}
      <p>{text}</p>
    </div>
  );
}

function Turn({
  task,
  turn,
  first,
  onDecide,
  onOpenOutput,
  onFollowUp,
  onOpenSkills,
  onHandover,
  onShowTab,
  onQuote,
  more,
}: ConversationsProps & { task: TaskItem; turn: RuntimeTurn; first: boolean; onQuote: (text: string) => void }) {
  const live = turnLive(turn);
  const questions = pendingQuestions(turn);
  const handovers = turn.handovers ?? [];
  const handingOver = live && handovers.some((handover) => handover.state === "waiting");
  const [open, setOpen] = useState<boolean | null>(null);
  const expanded = open ?? (live || questions.length > 0);
  const scheduled = turn.trigger === "schedule";
  const watched = turn.trigger === "watch";
  const delegated = turn.trigger === "delegate";
  const maintaining = turn.trigger === "dev";
  const savingSkill = turn.purpose === "save_skill";
  const askingAgain = turn.purpose === "ask_again";
  const askedAgain = turn.error_code === "asked_again";
  // 存为技能那一轮，交给智能体的是一大段说明；对话里只说做了什么。
  // 有变化时那一轮，交给智能体的是需求加上变了什么（写给智能体的）；对话里只显示需求。
  const prompt = savingSkill
    ? t("把这个任务存为技能")
    : askingAgain || turn.purpose === "browser_back"
      ? ""
      : watched
      ? task.description || task.title
      : delegated
        ? (turn.prompt ?? "").split("\n\n").slice(1).join("\n\n") || turn.prompt || ""
        : maintaining && turn.continued == null
          ? // 开发维护第一次交给智能体的是一大段做法说明，对话里只显示要做的事。
            task.title
          : (turn.prompt ?? (first ? task.description : ""));
  const reply = turn.reply?.trim() || (turn.state === "succeeded" ? turn.summary?.trim() : "") || "";
  // 自己运行的那一轮觉得不用打扰你：先收起来，点开再看。
  const [showFolded, setShowFolded] = useState(false);
  const folded = (turn.fold === "quiet" || turn.fold === "later") && !showFolded;

  return (
    <div className="conversation-turn">
      {prompt && <UserMessage text={prompt} note={scheduled ? t("定时运行") : watched ? t("有变化时运行") : delegated ? t("另一个智能体交来的") : maintaining ? t("软件开发交来的") : undefined} />}
      {askingAgain && <p className="conversation-quiet">{t("后台服务重启过，刚才的问题没等到你回答，它接着问。")}</p>}
      <AttachedChips items={turn.attached ?? []} />
      {turn.taken_over && (
        <p className="conversation-quiet">
          {t("{from} {why}，换 {to} 接着做。它看不到前面的对话，只拿到了摘要。", {
            from: helperName(turn.taken_over.from),
            why: whyTakenOver(turn.taken_over.why),
            to: helperName(turn.agent ?? ""),
          })}
          {turn.taken_over.spent?.cost_micros
            ? ` ${t("换之前花了约 {cost}。", { cost: dollars(turn.taken_over.spent.cost_micros / 1e6) })}`
            : ""}
        </p>
      )}
      {turn.purpose === "browser_back" && <p className="conversation-quiet">{t("Unzoo 浏览器打开了，接着做刚才停下的事。")}</p>}
      {turn.continued === false && !turn.taken_over && (
        <p className="conversation-quiet">{t("上一段对话接不上了，这一句开始了新的对话。")}</p>
      )}

      {turn.activity.length > 0 && (
        <div className={`conversation-activity${expanded ? " is-open" : ""}`}>
          <button type="button" className="conversation-activity-toggle" aria-expanded={expanded} onClick={() => setOpen(!expanded)}>
            {expanded ? <ChevronDown size={14} aria-hidden="true" /> : <ChevronRight size={14} aria-hidden="true" />}
            {activitySummary(turn.activity)}
          </button>
          {expanded && (
            <ol>
              {turn.activity.map((item, index) => (
                <ActivityRow key={`${item.call_id ?? item.request_id ?? ""}-${index}`} item={item} live={live} />
              ))}
            </ol>
          )}
        </div>
      )}

      {questions.map((item) => (
        <Question
          key={item.request_id}
          item={item}
          onDecide={(decision) =>
            turn.session_id ? onDecide(turn.session_id, item.request_id!, decision) : Promise.resolve()
          }
        />
      ))}

      {handovers.map((handover) => (
        <HandoverCard
          key={handover.id}
          handover={handover}
          live={live}
          onShowTab={onShowTab}
          onAnswer={(done, note) =>
            turn.session_id ? onHandover(turn.session_id, handover.id, done, note) : Promise.resolve()
          }
        />
      ))}

      {(turn.helpers ?? []).map((helper) => (
        <HelperCard key={helper.session_id} turn={turn} helper={helper} onDecide={onDecide} />
      ))}

      {reply && folded ? (
        <button type="button" className="conversation-folded" onClick={() => setShowFolded(true)}>
          {turn.fold === "quiet" ? t("这次没有要告诉你的，点开看它记了什么") : t("不急的消息，没有打扰你，点开看")}
        </button>
      ) : (
        reply && <Reply text={reply} onQuote={onQuote} />
      )}
      {(turn.proposed?.length ?? 0) > 0 && <ProposedMemories items={turn.proposed!} taskId={task.id} more={more} />}
      {(turn.memories?.length ?? 0) > 0 && (
        <p className="conversation-quiet conversation-memories">{t("用到了 {count} 条记忆", { count: turn.memories!.length })}</p>
      )}

      {savingSkill && (turn.saved_skills?.length ?? 0) > 0 && (
        <div className="conversation-skill-saved" role="status">
          <BookOpen size={15} aria-hidden="true" />
          <span>{t("已存为技能：{names}。以后一句话就能让智能体照着做。", { names: turn.saved_skills!.join(", ") })}</span>
          <button type="button" onClick={onOpenSkills}>
            {t("查看技能")}
          </button>
        </div>
      )}
      {savingSkill && turn.skill_error && (
        <div className="conversation-failed" role="status">
          <AlertTriangle size={15} aria-hidden="true" />
          <span>{t("没能存成技能：{message}", { message: turn.skill_error })}</span>
        </div>
      )}

      {!live && turn.waiting_for === "browser" && (
        <p className="conversation-quiet" role="status">
          {t("Unzoo 浏览器没有打开，这件事先停在这里。打开它，任务会自己接着做。")}
        </p>
      )}
      {!live && runFacts(turn) && <p className="conversation-facts">{runFacts(turn)}</p>}

      {live && !reply && questions.length === 0 && !handingOver && (
        <p className="conversation-working">
          <LoaderCircle size={15} className="spin" aria-hidden="true" />
          {turn.activity.length ? t("正在做") : t("正在思考")}
        </p>
      )}

      {(turn.outputs?.length ?? 0) > 0 && (
        <div className="conversation-files" aria-label={t("产出的文件")}>
          {turn.outputs!.slice(0, 8).map((output) => (
            <button key={output.path} type="button" onClick={() => onOpenOutput(task.id, output.path)} title={output.path}>
              <FileText size={15} aria-hidden="true" />
              <span>{output.path}</span>
              <small>{formatSize(output.size)}</small>
            </button>
          ))}
          {turn.outputs!.length > 8 && (
            <small>{t("还有 {count} 个文件", { count: turn.outputs!.length - 8 })}</small>
          )}
        </div>
      )}

      {(turn.state === "failed" || turn.state === "interrupted") && !askedAgain && (
        <div className="conversation-failed" role="status">
          <AlertTriangle size={15} aria-hidden="true" />
          <span>{turnError(turn)}</span>
          {prompt && (
            <button type="button" onClick={() => void onFollowUp(task.id, prompt)}>
              {t("重试")}
            </button>
          )}
        </div>
      )}
      {turn.state === "cancelled" && <p className="conversation-quiet">{t("已停下。")}</p>}
    </div>
  );
}

/** 智能体交出去的一段活：谁在做、做到哪、要你确认什么、它怎么回的。 */
function HelperCard({
  turn,
  helper,
  onDecide,
}: {
  turn: RuntimeTurn;
  helper: RuntimeHelper;
  onDecide: ConversationsProps["onDecide"];
}) {
  const questions = helperQuestions(turn, helper);
  const [open, setOpen] = useState(false);
  const busy = helper.state === "working" || helper.state === "waiting";
  const name = helperName(helper.agent);
  const task = helper.prompt.length > 240 ? `${helper.prompt.slice(0, 240)}…` : helper.prompt;
  const reply = helper.reply?.trim() ?? "";
  const activity = helper.activity ?? [];
  const hasMore = activity.length > 0 || reply.length > 0;

  return (
    <section className={`conversation-helper is-${helper.state}`} aria-label={t("帮手 {name}", { name })}>
      <header>
        <Bot size={15} aria-hidden="true" />
        <strong>{name}</strong>
        <span className="conversation-helper-state">
          {busy && <LoaderCircle size={12} className="spin" aria-hidden="true" />}
          {helperStateLabel(helper.state)}
        </span>
      </header>
      <p className="conversation-helper-task">{task}</p>
      {hasMore && (
        <div className={`conversation-activity${open ? " is-open" : ""}`}>
          <button type="button" className="conversation-activity-toggle" aria-expanded={open} onClick={() => setOpen(!open)}>
            {open ? <ChevronDown size={14} aria-hidden="true" /> : <ChevronRight size={14} aria-hidden="true" />}
            {activity.length > 0 ? activitySummary(activity) : t("它的回复")}
          </button>
          {open && activity.length > 0 && (
            <ol>
              {activity.map((item, index) => (
                <ActivityRow key={`${item.call_id ?? item.request_id ?? ""}-${index}`} item={item} />
              ))}
            </ol>
          )}
        </div>
      )}
      {open && reply && <Reply text={reply} />}
      {questions.map((item) => (
        <Question
          key={item.request_id}
          item={item}
          onDecide={(decision) => onDecide(helper.session_id, item.request_id!, decision)}
        />
      ))}
      {helper.state === "failed" && helper.error && <p className="conversation-helper-error">{helper.error}</p>}
    </section>
  );
}

/**
 * 智能体请你亲自做的事：登录、验证码、手机上确认。它在等；你在真的浏览器或
 * 终端里做完，点“好了，继续”。密码和验证码不经过对话。
 */
function HandoverCard({
  handover,
  live,
  onShowTab,
  onAnswer,
}: {
  handover: RuntimeHandover;
  live: boolean;
  onShowTab: ConversationsProps["onShowTab"];
  onAnswer: (done: boolean, note?: string) => Promise<void>;
}) {
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const waiting = handover.state === "waiting" && live;

  async function run(action: () => Promise<void>) {
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      setBusy(false);
    }
  }

  if (!waiting) {
    const label =
      handover.state === "done"
        ? t("你接手做完了：{what}", { what: handover.what })
        : handover.state === "cannot"
          ? t("你说做不了：{what}", { what: handover.what })
          : t("它请你接手过：{what}", { what: handover.what });
    return (
      <p className="conversation-quiet conversation-handover-done">
        <Hand size={14} aria-hidden="true" /> {label}
        {handover.note ? ` (${handover.note})` : ""}
      </p>
    );
  }

  return (
    <section className="conversation-handover" role="group" aria-label={t("它在等你接手")}>
      <header>
        <Hand size={16} aria-hidden="true" />
        <strong>{t("它在等你接手")}</strong>
      </header>
      <p>{handover.what}</p>
      <small>{t("在浏览器或终端里亲自做完，再点“好了，继续”。密码和验证码不要发在对话里。")}</small>
      <input
        type="text"
        value={note}
        maxLength={500}
        placeholder={t("想告诉它什么（可不填）")}
        onChange={(event) => setNote(event.target.value)}
        disabled={busy}
      />
      <footer>
        {handover.tab_id && (
          <button type="button" disabled={busy} onClick={() => void run(() => onShowTab(handover.tab_id!))}>
            <ExternalLink size={14} aria-hidden="true" />
            {t("在浏览器里打开")}
          </button>
        )}
        <button className="primary" type="button" disabled={busy} onClick={() => void run(() => onAnswer(true, note))}>
          <Check size={14} aria-hidden="true" />
          {t("好了，继续")}
        </button>
        <button type="button" disabled={busy} onClick={() => void run(() => onAnswer(false, note))}>
          <X size={14} aria-hidden="true" />
          {t("做不了")}
        </button>
      </footer>
      {error && (
        <p className="conversation-error" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}

function whyTakenOver(why: string): string {
  if (why === "signed_out") return t("没有登录");
  if (why === "used_up") return t("额度用完了");
  if (why === "not_installed") return t("没有安装");
  return t("服务暂时用不了");
}

function turnError(turn: RuntimeTurn): string {
  switch (turn.error_code) {
    case "idle_timeout":
      return t("十分钟没有任何进展，已经停下。");
    case "session_lost":
      return t("智能体的进程不见了。");
    case "agent_exited":
      return t("智能体的程序意外退出了，这一轮没做完。");
    case "service_restarted":
      return t("后台服务重启过，这一轮没做完。");
    case "start_failed":
      return t("智能体没能启动：{message}", { message: turn.error ?? "" });
    default:
      return turn.error ? t("出错了：{message}", { message: turn.error }) : t("这一轮没有做完。");
  }
}

function ActivityRow({ item, live = true }: { item: RuntimeActivity; live?: boolean }) {
  const label = decisionLabel(item, live);
  const tone = riskTone(item.risk);
  return (
    <li className={`is-${tone}${item.decision === "deny" ? " is-denied" : ""}${item.ok === false ? " is-failed" : ""}`}>
      <span className="conversation-activity-line">{activityLine(item)}</span>
      {label && <em className={item.decision === "deny" ? "is-denied" : item.decided_by === "autonomy" ? "is-auto" : ""}>{label}</em>}
    </li>
  );
}

/** 智能体停下来问的一件事，和几个回答。 */
export function Question({ item, onDecide }: { item: RuntimeActivity; onDecide: (decision: ApprovalDecision) => Promise<void> }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const tone = riskTone(item.risk);
  const canRemember = item.verb === "run";

  async function answer(decision: ApprovalDecision) {
    setBusy(true);
    setError(null);
    try {
      await onDecide(decision);
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
      setBusy(false);
    }
  }

  return (
    <div className={`conversation-question is-${tone}`} role="group" aria-label={t("等你确认")}>
      <header>
        <ShieldAlert size={16} aria-hidden="true" />
        <strong>{item.commit ? commitIntent(item.commit) : intentLine(item)}</strong>
        <em>{riskLabel(item.risk)}</em>
      </header>
      {item.commit ? <p className="conversation-commit">{commitLine(item.commit)}</p> : item.target && item.target !== "." && <code>{item.target}</code>}
      {item.repeat && <p className="conversation-review is-warn">{t("同样的提交这次已经做过一次，可能已经发出去了。")}</p>}
      {item.reaches_out && <p className="conversation-review is-warn">{reachText(item.reaches_out)}</p>}
      {item.review?.state === "running" && <p className="conversation-review">{t("审核员正在核对这是不是你要它做的……")}</p>}
      {item.review?.state === "ask" && item.review.reason && (
        <p className="conversation-review">{t("审核员：{reason}", { reason: item.review.reason })}</p>
      )}
      <footer>
        <button className="primary" type="button" disabled={busy} onClick={() => void answer({ kind: "approve" })}>
          <Check size={14} aria-hidden="true" />
          {t("允许")}
        </button>
        {canRemember && (
          <button type="button" disabled={busy} onClick={() => void answer({ kind: "approve", remember: true })}>
            {t("总是允许这条命令")}
          </button>
        )}
        <button type="button" disabled={busy} onClick={() => void answer({ kind: "reject", reason: t("在任务里拒绝") })}>
          <X size={14} aria-hidden="true" />
          {t("拒绝")}
        </button>
      </footer>
      {error && (
        <p className="conversation-error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}

/** 智能体的回复：Markdown 排好版（链接、表格、代码）。 */
function Reply({ text, onQuote }: { text: string; onQuote?: (text: string) => void }) {
  const box = useRef<HTMLDivElement>(null);
  const [selected, setSelected] = useState("");
  // 选中回复里的一段，就能就着这段说。
  function look() {
    const selection = window.getSelection();
    const inside = selection && !selection.isCollapsed && box.current?.contains(selection.anchorNode) && box.current.contains(selection.focusNode);
    setSelected(inside ? selection.toString().trim().slice(0, 3000) : "");
  }
  return (
    <div ref={box} onMouseUp={onQuote && look} onKeyUp={onQuote && look}>
      <MarkdownView className="conversation-reply" text={text} />
      {onQuote && selected && (
        <button
          type="button"
          className="conversation-quote"
          onClick={() => {
            onQuote(selected);
            setSelected("");
            window.getSelection()?.removeAllRanges();
          }}
        >
          <Quote size={13} aria-hidden="true" />
          {t("就这段说")}
        </button>
      )}
    </div>
  );
}

function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}
