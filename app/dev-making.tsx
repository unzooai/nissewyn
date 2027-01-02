"use client";

import { Check, ExternalLink, FolderOpen, MessageSquare, Play, Square } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { LiveWork } from "./dev-live";
import { GoLive } from "./dev-online";
import { GoalSteps } from "./dev-platform";
import { AskLook, Looks } from "./dev-product";
import { locale, t } from "./i18n";
import { MarkdownView } from "./markdown-view";
import { inDesktopApp, openLocal, revealPath } from "./lib/core-connection";
import { onlineStage } from "./lib/dev-platform";
import { devErrorText, diaryText, itemActions, makingPart, modeOf, whatIsWrong, type DevItem, type DevProject, type MakingStage } from "./lib/dev-work";
import type { RuntimeTaskPort } from "./lib/provider";
import { AccessPicker, ModePicker } from "./work-mode";

type Port = Pick<RuntimeTaskPort, "devPost" | "terminalScreen" | "terminalInput">;

/**
 * 从零做一个软件时看到的：现在到哪了，要不要你做什么，下一步点哪里。
 * 一次只说一件事；清单、体检、发版那些在「更多工具」里。
 */
export function Making({
  project,
  item,
  stage,
  runtime,
  busy,
  act,
  onOpenTerminal,
  children,
}: {
  project: DevProject;
  item: DevItem;
  stage: MakingStage;
  runtime: Port;
  busy: boolean;
  act: (what: () => Promise<unknown>, done?: string) => Promise<boolean>;
  onOpenTerminal: (sessionId: string) => Promise<void>;
  /** 卡住时，出了什么事和能怎么办。 */
  children: ReactNode;
}) {
  const [asking, setAsking] = useState<string | null>(null);
  const goal = item.goal;
  const steps = goal?.steps ?? [];
  // 做完之后，为了给别人用而再改的那一项，算在「给别人用」里。
  const readying = project.online?.item === item.id && stage !== "taken";
  const outside = ["live", "package"].includes(onlineStage(project.online));
  const part = readying ? 4 : makingPart(stage, goal?.state === "planning") + (stage === "taken" && outside ? 1 : 0);
  const canTake = itemActions(item, !project.has_remote).includes("take");
  const send = (action: string, more: Record<string, unknown> = {}, done?: string) =>
    act(() => runtime.devPost("item", { id: item.id, action, ...more }), done);
  const [usual, words] = told(stage, project, goal?.at ?? 0, steps.length, canTake, item.not_before, oneButton(item, !project.has_remote));
  const title = readying && stage === "making" ? t("我在把它改成别人也能用的样子") : stage === "taken" && project.online?.live ? t("上线了，别人现在就能用") : usual;
  const mode = modeOf(project, true);
  const diary = (item.diary ?? []).map((did) => ({ at: did.at, text: diaryText(did) })).filter((did) => did.text);
  // 它忙着的时候，随时能插一句。
  const listening = stage === "making" || stage === "planning" || stage === "retry";
  const left = goal?.state === "done" ? (goal.left ?? []) : [];
  const yours = stage === "agree" || stage === "choose" || stage === "asks" || stage === "stuck" || stage === "look" || stage === "ready";

  return (
    <section className={`dev-making${yours ? " is-yours" : ""}`} aria-label={t("做到哪了")}>
      <ol className="dev-making-parts">
        {[t("说想法"), t("看步骤"), t("它来做"), t("打开看看"), t("给别人用"), t("听反馈")].map((name, i) => (
          <li key={i} className={i < part ? "is-done" : i === part ? "is-now" : ""} aria-current={i === part ? "step" : undefined}>
            <i aria-hidden="true">{i < part ? <Check size={12} /> : i + 1}</i>
            {name}
          </li>
        ))}
      </ol>

      <div className="dev-making-now" aria-live="polite">
        <img src="/nissewyn-mark.png" alt="" width={40} height={40} />
        <div>
          <h3>{title}</h3>
          <p>{words}</p>
        </div>
      </div>

      {stage === "choose" ? <Looks item={item} runtime={runtime} busy={busy} act={act} /> : null}
      {stage === "agree" || stage === "choose" ? <GoalSteps item={item} runtime={runtime} busy={busy} act={act} simple /> : null}
      {stage === "stuck" ? <Stuck item={item} project={project} runtime={runtime} busy={busy} send={send} onSay={() => setAsking("")} onOpenTerminal={onOpenTerminal}>{children}</Stuck> : stage === "retry" || stage === "look" || stage === "drawing" || stage === "choose" ? null : <LiveWork item={item} runtime={runtime} onOpenTerminal={onOpenTerminal} />}

      {steps.length > 0 && (stage === "making" || stage === "asks" || stage === "look" || stage === "retry") ? (
        <ol className="dev-making-steps">
          {steps.map((step, i) => (
            <li key={i} className={step.done ? "is-done" : i === goal?.at ? "is-now" : ""}>
              <i aria-hidden="true">{step.done ? <Check size={12} /> : i + 1}</i>
              {step.title}
            </li>
          ))}
        </ol>
      ) : null}

      {diary.length > 0 && stage !== "agree" && stage !== "choose" ? (
        <div className="dev-making-diary">
          <strong>{t("我自己处理的事")}</strong>
          <Diary all={diary} />
        </div>
      ) : null}

      {asking !== null || listening ? (
        <form
          className="dev-item-body"
          onSubmit={async (event) => {
            event.preventDefault();
            if (asking?.trim() && (await send("revise", { say: asking }, listening ? t("它做完手上这一轮就看") : t("交回给智能体了")))) setAsking(null);
          }}
        >
          <textarea
            autoFocus={!listening}
            rows={listening ? 1 : 3}
            value={asking ?? ""}
            onChange={(e) => setAsking(e.target.value)}
            placeholder={listening ? t("想到什么直接说，我做完手上这一轮就看") : stage === "agree" ? t("想要什么样的，直接说，它重新列一遍") : t("哪里不满意，直接说，比如：按钮大一点，加一个清空")}
            aria-label={t("想改哪里")}
          />
          <div className="dev-row">
            <button type="submit" className="dev-button is-primary" disabled={busy || !asking?.trim()}>
              {stage === "ready" ? t("让它改") : t("告诉它")}
            </button>
            {listening ? null : (
              <button type="button" className="dev-button" onClick={() => setAsking(null)}>
                {t("取消")}
              </button>
            )}
          </div>
        </form>
      ) : null}

      {(asking === null || listening) && (stage === "ready" || stage === "taken" || stage === "making" || stage === "agree" || stage === "look" || stage === "retry") ? (
        <div className="dev-row">
          {(stage !== "making" && stage !== "agree") || steps.some((step) => step.done) ? (
            <TryOut project={project} item={item} runtime={runtime} primary={stage === "ready" || stage === "look"} onOpenTerminal={onOpenTerminal} />
          ) : null}
          {stage === "look" ? (
            <button type="button" className="dev-button" disabled={busy} onClick={() => void send("next")}>
              <Check size={13} aria-hidden="true" />
              {t("可以，做下一步")}
            </button>
          ) : null}
          {stage === "retry" ? (
            <button type="button" className="dev-button" disabled={busy} onClick={() => void send("start")}>
              <Play size={13} aria-hidden="true" />
              {t("现在就试")}
            </button>
          ) : null}
          {stage === "ready" && canTake ? (
            <button type="button" className="dev-button" disabled={busy} onClick={() => void send("take", {}, t("已经放进你的文件夹"))}>
              <Check size={13} aria-hidden="true" />
              {t("满意，就要这个")}
            </button>
          ) : null}
          {stage === "ready" && item.url ? (
            <a className="dev-button" href={item.url} target="_blank" rel="noreferrer">
              <ExternalLink size={13} aria-hidden="true" />
              {t("去 GitHub 合并")}
            </a>
          ) : null}
          {stage !== "taken" && !listening ? (
            <button type="button" className="dev-button" onClick={() => setAsking("")}>
              <MessageSquare size={13} aria-hidden="true" />
              {stage === "ready" || stage === "look" ? t("想改一改…") : t("不太对，我说说…")}
            </button>
          ) : null}
          {stage === "taken" && inDesktopApp() ? (
            <button type="button" className="dev-button" onClick={() => void act(() => revealPath(project.path))}>
              <FolderOpen size={13} aria-hidden="true" />
              {t("打开文件夹")}
            </button>
          ) : null}
          {(stage === "making" || stage === "retry") && itemActions(item, !project.has_remote).includes("stop") ? (
            <button type="button" className="dev-button" disabled={busy} onClick={() => void send("stop")}>
              <Square size={12} aria-hidden="true" />
              {t("停下")}
            </button>
          ) : null}
        </div>
      ) : null}

      {stage === "taken" ? <AskLook project={project} runtime={runtime} busy={busy} act={act} /> : null}
      {stage === "taken" ? <GoLive project={project} runtime={runtime} busy={busy} act={act} /> : null}

      {left.length > 0 && stage === "ready" ? (
        <div className="dev-making-wrong">
          <strong>{t("还有 {count} 处没改好，不影响用，想改就告诉我：", { count: left.length })}</strong>
          <ul>
            {left.map((problem, i) => (
              <li key={i}>{problem.plain || problem.what}</li>
            ))}
          </ul>
        </div>
      ) : null}

      {stage !== "taken" && stage !== "ready" ? (
        <ModePicker value={mode} disabled={busy} onChange={(next) => void act(() => runtime.devPost("project/save", { id: project.id, mode: next }), t("工作方式改好了"))} />
      ) : null}
      <AccessPicker
        value={project.access ?? ""}
        disabled={busy}
        onChange={(next) => void act(() => runtime.devPost("project/save", { id: project.id, access: next }), t("权限改好了，现在就生效"))}
      />
    </section>
  );
}

/** 它自己做主的事：先看最近三件，其余点开。 */
function Diary({ all }: { all: { at: string; text: string }[] }) {
  const [open, setOpen] = useState(false);
  const shown = open ? all : all.slice(-3);
  return (
    <>
      {all.length > 3 ? (
        <button type="button" className="link-button" onClick={() => setOpen(!open)}>
          {open ? t("只看最近的") : t("前面还有 {count} 件", { count: all.length - 3 })}
        </button>
      ) : null}
      <ul>
        {shown.map((did, i) => (
          <li key={`${did.at}-${i}`}>
            <time dateTime={did.at}>{new Date(did.at).toLocaleTimeString(locale(), { hour: "2-digit", minute: "2-digit" })}</time>
            <span>{did.text}</span>
          </li>
        ))}
      </ul>
    </>
  );
}

/** 有没有一个点了就能往下走的按钮；密钥、发布文件这类没有。 */
function oneButton(item: DevItem, onlyHere: boolean): boolean {
  const actions = itemActions(item, onlyHere);
  return actions.includes("mend") || actions.includes("start");
}

/** 停下来了：哪里不对，一个最该点的按钮，其余收着。 */
function Stuck({
  item,
  project,
  runtime,
  busy,
  send,
  onSay,
  onOpenTerminal,
  children,
}: {
  item: DevItem;
  project: DevProject;
  runtime: Port;
  busy: boolean;
  send: (action: string, more?: Record<string, unknown>, done?: string) => Promise<boolean>;
  onSay: () => void;
  onOpenTerminal: (sessionId: string) => Promise<void>;
  children: ReactNode;
}) {
  const wrong = whatIsWrong(item);
  const actions = itemActions(item, !project.has_remote);
  // 密钥、发布文件这类要细看的，直接看全部。
  if (!wrong || !oneButton(item, !project.has_remote)) return <>{children}</>;
  const asks = item.holds.some((hold) => hold.code === "no_change" || hold.code === "nothing_new");
  const question = asks ? item.stuck?.decide || item.reply : "";
  return (
    <>
      <div className="dev-making-wrong">
        <strong>{wrong.title}</strong>
        {wrong.points.length > 0 ? (
          <ul>
            {wrong.points.map((point, i) => (
              <li key={i}>{point}</li>
            ))}
            {wrong.more > 0 ? <li>{t("还有 {count} 处", { count: wrong.more })}</li> : null}
          </ul>
        ) : null}
        {question ? <MarkdownView className="dev-answer" text={question} /> : null}
      </div>
      <div className="dev-row">
        {actions.includes("mend") ? (
          <button type="button" className="dev-button is-primary" disabled={busy} onClick={() => void send("mend", {}, asks ? t("让它自己定了") : t("它带着这些问题接着改了"))}>
            <Play size={13} aria-hidden="true" />
            {asks ? t("你看着办，接着做") : t("让它接着改")}
          </button>
        ) : (
          <button type="button" className="dev-button is-primary" disabled={busy} onClick={() => void send("start")}>
            <Play size={13} aria-hidden="true" />
            {item.status === "failed" ? t("再试一次") : t("接着做")}
          </button>
        )}
        {item.goal?.state === "going" ? <TryOut project={project} item={item} runtime={runtime} primary={false} onOpenTerminal={onOpenTerminal} /> : null}
        {actions.includes("revise") ? (
          <button type="button" className="dev-button" onClick={onSay}>
            <MessageSquare size={13} aria-hidden="true" />
            {asks ? t("我来回答…") : t("我说说…")}
          </button>
        ) : null}
        {actions.includes("pass") ? (
          <button type="button" className="dev-button" disabled={busy} onClick={() => void send("pass", {}, t("记下了，最后一起改"))}>
            {item.goal?.sweeping ? t("先这样，算做完") : t("先这样，做下一步")}
          </button>
        ) : null}
      </div>
      <details>
        <summary>{t("看详细经过")}</summary>
        {children}
      </details>
    </>
  );
}

/** 一句标题，一句现在要不要你做什么。 */
function told(stage: MakingStage, project: DevProject, at: number, all: number, canTake: boolean, again = "", easy = true): [string, string] {
  const alone = modeOf(project, true) === "go";
  switch (stage) {
    case "planning":
      return [
        t("我在想怎么做"),
        alone ? t("过几分钟列好步骤，我就直接开工，做好了叫你。你去忙别的就行。") : t("过几分钟给你看分几步做，你点头我才动手。好了会提醒你。"),
      ];
    case "drawing":
      return [t("步骤想好了，正在画它长什么样"), t("要几分钟，画两三张给你挑。好了会提醒你。")];
    case "choose":
      return [t("轮到你了：挑一个喜欢的样子"), t("挑中了我就照它做。都不喜欢就说说想要什么感觉，我重画。")];
    case "agree":
      return [t("轮到你了：这样做行吗？"), alone ? t("本来会直接开工，但这里面有要你先点头的命令。看一眼，行就点「同意，开始做」。") : t("看一眼下面的步骤。行就点「同意，开始做」，不合适的可以改。")];
    case "making":
      return [t("我在做第 {step} 步，共 {steps} 步", { step: Math.min(at + 1, all), steps: all }), alone ? t("出了问题我自己想办法，做好了叫你。你去忙别的就行。") : t("你去忙别的就行，要你拿主意的时候我会提醒你。")];
    case "asks":
      return [t("我想问你一件事"), alone ? t("在的话答一下。10 分钟没人答，我就当你不同意，绕开它接着做。") : t("答完我就接着做。拿不准就点「拒绝」，我会换个办法，或者告诉你为什么需要。")];
    case "stuck":
      return [t("我自己过不去了，要你帮一下"), easy ? t("不知道怎么选，就点蓝色的按钮。") : t("下面写着为什么停，这个要你看过再定。")];
    case "look":
      return [t("第 {step} 步做好了，打开看看", { step: at }), t("可以就让我做下一步，想改就直接说。")];
    case "retry":
      return [t("断了一下，我会自己再试"), t("{time} 左右再试，你不用管。", { time: new Date(again).toLocaleTimeString(locale(), { hour: "2-digit", minute: "2-digit" }) })];
    case "ready":
      return [
        t("做好了，打开看看"),
        canTake
          ? t("满意就点「满意，就要这个」，会放进你的文件夹：{path}", { path: project.path })
          : t("满意就去 GitHub 合并，想改就告诉我。"),
      ];
    case "taken":
      return [t("做完了，已经是你的了"), t("在这个文件夹里：{path}。想加功能或者改哪里，在下面直接说。", { path: project.path })];
  }
}

/** 打开看看：网页直接打开；要启动的先启动，等它报出网址再打开。 */
function TryOut({
  project,
  item,
  runtime,
  primary,
  onOpenTerminal,
}: {
  project: DevProject;
  item: DevItem;
  runtime: Port;
  primary: boolean;
  onOpenTerminal: (sessionId: string) => Promise<void>;
}) {
  const [state, setState] = useState<{ what: "idle" | "starting" | "open" | "silent" | "failed"; url?: string; session?: string; why?: string }>({ what: "idle" });
  const here = useRef(true);
  useEffect(() => {
    here.current = true;
    return () => {
      here.current = false;
    };
  }, []);

  async function open() {
    setState({ what: "starting" });
    try {
      let got = (await runtime.devPost("try", { id: project.id, item: item.id })) as { url?: string | null; session?: string };
      const session = got.session;
      const until = Date.now() + 180_000;
      while (!got.url && session && here.current && Date.now() < until) {
        await new Promise((next) => window.setTimeout(next, 1500));
        got = (await runtime.devPost("try", { session })) as typeof got;
      }
      if (!here.current) return;
      if (!got.url) {
        setState({ what: "silent", session });
        return;
      }
      await openLocal(got.url);
      setState({ what: "open", url: got.url, session });
    } catch (failure) {
      if (here.current) setState({ what: "failed", why: devErrorText(failure) });
    }
  }

  return (
    <>
      <button type="button" className={`dev-button${primary ? " is-primary" : ""}`} disabled={state.what === "starting"} onClick={() => void open()}>
        <Play size={13} aria-hidden="true" />
        {state.what === "starting" ? t("正在打开…") : primary ? t("打开看看") : t("看看现在的样子")}
      </button>
      {state.what !== "idle" ? (
        <span className="dev-making-try" role="status">
          {state.what === "starting" ? t("第一次打开可能要准备一两分钟") : null}
          {state.what === "open" ? (
            <>
              {t("在浏览器里打开了：")}
              <a href={state.url} target="_blank" rel="noreferrer">
                {state.url}
              </a>
            </>
          ) : null}
          {state.what === "silent" ? t("它启动了，但没有给出网址，可能不是网页。") : null}
          {state.what === "failed" ? state.why : null}
          {state.what === "silent" && state.session ? (
            <button type="button" className="link-button" onClick={() => void onOpenTerminal(state.session ?? "")}>
              {t("看它的窗口")}
            </button>
          ) : null}
        </span>
      ) : null}
    </>
  );
}
