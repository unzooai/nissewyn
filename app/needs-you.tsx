"use client";

import { ExternalLink, FolderGit2, Hand, MessageSquare, SearchCheck } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { t } from "./i18n";
import { lostStepText, needsOf, type InboxItem } from "./lib/conversation";
import type { RuntimeTaskPort } from "./lib/provider";

/**
 * 待确认之外还在等你的：请你接手的事，和做到一半断了、不知道成没成的步骤。
 * 都来自运行时的收件箱（/api/inbox）；这里不另存，那边了结了就不再出现。
 */
export function useNeeds(inbox: RuntimeTaskPort["inbox"]): { needs: InboxItem[]; refresh: () => Promise<void> } {
  const [needs, setNeeds] = useState<InboxItem[]>([]);
  const refresh = useCallback(async () => {
    try {
      const next = needsOf(await inbox());
      setNeeds((now) => (JSON.stringify(now) === JSON.stringify(next) ? now : next));
    } catch {
      // 取不到就下次再试。
    }
  }, [inbox]);
  useEffect(() => {
    const first = window.setTimeout(() => void refresh(), 0);
    const timer = window.setInterval(() => void refresh(), 3000);
    return () => {
      window.clearTimeout(first);
      window.clearInterval(timer);
    };
  }, [refresh]);
  return { needs, refresh };
}

type Props = {
  needs: InboxItem[];
  runtime: Pick<RuntimeTaskPort, "answerHandover" | "settleInbox" | "activateTab">;
  onOpenTask: (taskId: string) => void;
  onOpenDev: () => void;
  onDone: () => Promise<void>;
};

export function NeedsYou({ needs, runtime, onOpenTask, onOpenDev, onDone }: Props) {
  if (!needs.length) return null;
  return (
    <div className="needs-you" aria-label={t("等你处理的")}>
      {needs.map((item) =>
        item.source.type === "dev" ? (
          <section key={item.inbox_item_id} className="conversation-handover">
            <header>
              <FolderGit2 size={16} aria-hidden="true" />
              <strong>{devNeedText(item.source.what)}</strong>
            </header>
            <p>{[item.view.project, item.view.title].filter(Boolean).join(" · ")}</p>
            {item.view.ask ? <p className="needs-you-text">{item.view.ask}</p> : null}
            <footer>
              <button type="button" className="primary" onClick={onOpenDev}>
                {t("去软件开发看")}
              </button>
            </footer>
          </section>
        ) : (
          <NeedCard key={item.inbox_item_id} item={item} runtime={runtime} onOpenTask={onOpenTask} onDone={onDone} />
        ),
      )}
    </div>
  );
}

function devNeedText(what: string | undefined): string {
  switch (what) {
    case "plan":
      return t("步骤列好了，看看要不要这样做");
    case "release_ready":
      return t("检查都过了，等你开始");
    case "release_blocked":
      return t("有必须的检查没过，先不能发");
    case "release_draft":
      return t("都齐了，等你公开");
    case "expiry":
      return t("快到期了");
    default:
      return t("改动要你看一眼");
  }
}

function NeedCard({ item, runtime, onOpenTask, onDone }: Omit<Props, "needs" | "onOpenDev"> & { item: InboxItem }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const { source, view } = item;
  const lost = item.kind === "reconcile";

  async function act(what: () => Promise<unknown>) {
    setBusy(true);
    setError(null);
    try {
      await what();
      await onDone();
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      setBusy(false);
    }
  }
  const answer = (yes: boolean) =>
    act(() =>
      lost
        ? runtime.settleInbox(source, yes)
        : runtime.answerHandover(source.session_id ?? "", source.handover_id ?? "", yes),
    );

  return (
    <section className="conversation-handover">
      <header>
        {lost ? <SearchCheck size={16} aria-hidden="true" /> : <Hand size={16} aria-hidden="true" />}
        <strong>{lost ? t("这一步做到一半断了，做成了没有？") : t("它在等你接手")}</strong>
      </header>
      <p>{lost ? lostStepText(view) : view.what}</p>
      {lost && view.commit?.text && <p className="needs-you-text">{view.commit.text}</p>}
      <small>
        {lost
          ? t("后台服务在它回音之前停了。去看一眼结果再答；你的回答会告诉智能体，免得它重做一遍。")
          : t("在浏览器或终端里亲自做完，再点“好了，继续”。密码和验证码不要发在对话里。")}
      </small>
      <footer>
        {view.tab_id && (
          <button type="button" disabled={busy} onClick={() => void act(() => runtime.activateTab(view.tab_id!))}>
            <ExternalLink size={14} aria-hidden="true" /> {t("在浏览器里打开")}
          </button>
        )}
        {source.task_id && (
          <button type="button" onClick={() => onOpenTask(source.task_id!)}>
            <MessageSquare size={14} aria-hidden="true" /> {view.title || t("打开对话")}
          </button>
        )}
        <button type="button" disabled={busy} onClick={() => void answer(false)}>
          {lost ? t("没做成") : t("做不了")}
        </button>
        <button type="button" className="primary" disabled={busy} onClick={() => void answer(true)}>
          {lost ? t("做成了") : t("好了，继续")}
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
