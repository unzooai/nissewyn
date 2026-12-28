"use client";

import { Check, ExternalLink, FolderOpen, MessageSquare, Play, Square } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { LiveWork } from "./dev-live";
import { GoalSteps } from "./dev-platform";
import { t } from "./i18n";
import { inDesktopApp, openLocal, revealPath } from "./lib/core-connection";
import { devErrorText, itemActions, makingPart, type DevItem, type DevProject, type MakingStage } from "./lib/dev-work";
import type { RuntimeTaskPort } from "./lib/provider";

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
  const part = makingPart(stage, goal?.state === "planning");
  const canTake = itemActions(item, !project.has_remote).includes("take");
  const send = (action: string, more: Record<string, unknown> = {}, done?: string) =>
    act(() => runtime.devPost("item", { id: item.id, action, ...more }), done);
  const [title, words] = told(stage, project, goal?.at ?? 0, steps.length, canTake);
  const yours = stage === "agree" || stage === "asks" || stage === "stuck" || stage === "ready";

  return (
    <section className={`dev-making${yours ? " is-yours" : ""}`} aria-label={t("做到哪了")}>
      <ol className="dev-making-parts">
        {[t("说想法"), t("看步骤"), t("它来做"), t("打开看看")].map((name, i) => (
          <li key={i} className={i < part ? "is-done" : i === part ? "is-now" : ""} aria-current={i === part ? "step" : undefined}>
            <i aria-hidden="true">{i < part ? <Check size={12} /> : i + 1}</i>
            {name}
          </li>
        ))}
      </ol>

      <div className="dev-making-now" aria-live="polite">
        <h3>{title}</h3>
        <p>{words}</p>
      </div>

      {stage === "agree" ? <GoalSteps item={item} runtime={runtime} busy={busy} act={act} simple /> : null}
      {stage === "stuck" ? children : <LiveWork item={item} runtime={runtime} onOpenTerminal={onOpenTerminal} />}

      {steps.length > 0 && (stage === "making" || stage === "asks") ? (
        <ol className="dev-making-steps">
          {steps.map((step, i) => (
            <li key={i} className={step.done ? "is-done" : i === goal?.at ? "is-now" : ""}>
              <i aria-hidden="true">{step.done ? <Check size={12} /> : i + 1}</i>
              {step.title}
            </li>
          ))}
        </ol>
      ) : null}

      {asking !== null ? (
        <form
          className="dev-item-body"
          onSubmit={async (event) => {
            event.preventDefault();
            if (await send("revise", { say: asking }, stage === "making" ? t("它做完手上这一轮就看") : t("交回给智能体了"))) setAsking(null);
          }}
        >
          <textarea
            autoFocus
            rows={3}
            value={asking}
            onChange={(e) => setAsking(e.target.value)}
            placeholder={stage === "agree" ? t("想要什么样的，直接说，它重新列一遍") : t("哪里不满意，直接说，比如：按钮大一点，加一个清空")}
            aria-label={t("想改哪里")}
          />
          <div className="dev-row">
            <button type="submit" className="dev-button is-primary" disabled={busy || !asking.trim()}>
              {stage === "ready" ? t("让它改") : t("告诉它")}
            </button>
            <button type="button" className="dev-button" onClick={() => setAsking(null)}>
              {t("取消")}
            </button>
          </div>
        </form>
      ) : null}

      {asking === null && (stage === "ready" || stage === "taken" || stage === "making" || stage === "agree") ? (
        <div className="dev-row">
          {(stage !== "making" && stage !== "agree") || steps.some((step) => step.done) ? (
            <TryOut project={project} item={item} runtime={runtime} primary={stage === "ready" || stage === "taken"} onOpenTerminal={onOpenTerminal} />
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
          {stage !== "taken" ? (
            <button type="button" className="dev-button" onClick={() => setAsking("")}>
              <MessageSquare size={13} aria-hidden="true" />
              {stage === "ready" ? t("想改一改…") : stage === "agree" ? t("不太对，我说说…") : t("插一句…")}
            </button>
          ) : null}
          {stage === "taken" && inDesktopApp() ? (
            <button type="button" className="dev-button" onClick={() => void act(() => revealPath(project.path))}>
              <FolderOpen size={13} aria-hidden="true" />
              {t("打开文件夹")}
            </button>
          ) : null}
          {stage === "making" && itemActions(item, !project.has_remote).includes("stop") ? (
            <button type="button" className="dev-button" disabled={busy} onClick={() => void send("stop")}>
              <Square size={12} aria-hidden="true" />
              {t("停下")}
            </button>
          ) : null}
        </div>
      ) : null}
    </section>
  );
}

/** 一句标题，一句现在要不要你做什么。 */
function told(stage: MakingStage, project: DevProject, at: number, all: number, canTake: boolean): [string, string] {
  switch (stage) {
    case "planning":
      return [t("它在想怎么做"), t("过几分钟给你看分几步做，你点头它才动手。现在不用管它，好了会提醒你。")];
    case "agree":
      return [t("轮到你了：这样做行吗？"), t("看一眼下面的步骤。行就点「同意，开始做」，不合适的可以改。")];
    case "making":
      return [t("正在做第 {step} 步，共 {steps} 步", { step: Math.min(at + 1, all), steps: all }), t("不用守着，可以去忙别的。要你拿主意的时候会提醒你。")];
    case "asks":
      return [t("它停下来问你一件事"), t("答完它就接着做。拿不准就点「拒绝」，它会换个办法，或者告诉你为什么需要。")];
    case "stuck":
      return [t("它停在这里了，要你帮一下"), t("下面写着为什么停。可以让它接着做，也可以告诉它该怎么办。")];
    case "ready":
      return [
        t("做好了，打开看看"),
        canTake
          ? t("满意就点「满意，就要这个」，会放进你的文件夹：{path}", { path: project.path })
          : t("满意就去 GitHub 合并，想改就告诉它。"),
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
