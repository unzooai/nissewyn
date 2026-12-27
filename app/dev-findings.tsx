"use client";

import { ExternalLink, SearchCheck } from "lucide-react";
import { useState } from "react";
import { t } from "./i18n";
import { findingText, groupFindings, type DevFinding, type DevProject } from "./lib/dev-work";
import type { RuntimeTaskPort } from "./lib/provider";

type Act = (what: () => Promise<unknown>, done?: string) => Promise<boolean>;
type Props = { project: DevProject; findings: DevFinding[]; runtime: Pick<RuntimeTaskPort, "devPost">; busy: boolean; act: Act };

/**
 * 可以收尾的：代码里已经做完的 Issue 和清单里的事、不用再留的 PR。
 *
 * 每一个都列出对照到了哪一行；关闭 Issue 之前先看到要留的话，能改。
 */
export function DevFindings({ project, findings, runtime, busy, act }: Props) {
  const [showRest, setShowRest] = useState(false);
  const groups = groupFindings(findings);
  const looking = project.tidying || groups.looking.length > 0;
  const card = (finding: DevFinding) => (
    <FindingCard key={finding.id} project={project} finding={finding} runtime={runtime} busy={busy} act={act} />
  );

  return (
    <div className="dev-list">
      <section>
        <h3>
          {t("可以收尾的")}
          <button
            type="button"
            className="dev-button"
            disabled={busy || looking || project.preparing}
            onClick={() => void act(() => runtime.devPost("tidy", { id: project.id }), t("开始检查了，有结果会列在这里"))}
          >
            <SearchCheck size={14} aria-hidden="true" />
            {t("对照代码检查")}
          </button>
        </h3>
        {looking ? (
          <p className="dev-notice" aria-live="polite">
            {groups.looking.length > 0 ? t("正在对照代码，还有 {count} 个", { count: groups.looking.length }) : t("正在取最新的代码…")}
          </p>
        ) : null}
        {groups.ready.map(card)}
        {groups.ready.length === 0 && !looking ? (
          <p className="plugins-empty">
            {project.tidied_at
              ? t("没有可以收尾的。")
              : t("每次收集后，会拿清单和开着的 Issue 对照最新代码，已经做完的列在这里，由你定。")}
          </p>
        ) : null}
        {groups.rest.length > 0 ? (
          <button type="button" className="link-button dev-cancel" onClick={() => setShowRest(!showRest)}>
            {showRest ? t("收起") : t("还没做完、说不准和处理过的 {count} 个", { count: groups.rest.length })}
          </button>
        ) : null}
        {showRest ? groups.rest.map(card) : null}
      </section>
    </div>
  );
}

function FindingCard({ project, finding, runtime, busy, act }: Omit<Props, "findings"> & { finding: DevFinding }) {
  const [open, setOpen] = useState(false);
  const [comment, setComment] = useState<string | null>(null);
  const issue = finding.kind === "issue";
  const item = finding.kind === "item";
  const settled = finding.decided === "closed" || finding.decided === "keep";
  const send = (action: "close" | "mark" | "keep", done: string, more: Record<string, unknown> = {}) =>
    act(() => runtime.devPost("finding", { id: finding.id, action, ...more }), done);
  const code = project.repo ? `https://github.com/${project.repo}/blob/${finding.commit}/` : null;

  return (
    <article className="dev-item">
      <div className="dev-item-head">
        <button type="button" className="dev-item-title" aria-expanded={open} onClick={() => setOpen(!open)}>
          <span className={`dev-kind${issue ? "" : " is-request"}`}>{item ? t("清单") : issue ? "Issue" : "PR"}</span>
          <strong>{item ? finding.title : `#${finding.number} ${finding.title}`}</strong>
        </button>
        <span className="dev-item-status">{findingText(finding)}</span>
      </div>
      {open && (issue || item) ? (
        <div className="dev-item-body">
          {finding.why ? <p className="dev-brief">{finding.why}</p> : null}
          <ul className="dev-points">
            {finding.points.map((point, at) => (
              <li key={at} className={point.met ? "is-met" : undefined}>
                <span>
                  {point.met ? t("有了") : t("没找到")}：{point.what}
                </span>
                {point.met && !code ? (
                  <code>
                    {point.file}:{point.line}
                  </code>
                ) : point.met ? (
                  <a href={`${code}${point.file.split("/").map(encodeURIComponent).join("/")}#L${point.line}`} target="_blank" rel="noreferrer">
                    {point.file}:{point.line}
                  </a>
                ) : null}
              </li>
            ))}
          </ul>
        </div>
      ) : null}
      {comment !== null ? (
        <form
          className="dev-item-body"
          onSubmit={async (event) => {
            event.preventDefault();
            if (await send("close", t("#{number} 已关闭", { number: finding.number }), { comment })) setComment(null);
          }}
        >
          <label>
            {t("关闭时留的话（会公开写在 GitHub 上，可以改，也可以清空）")}
            <textarea rows={6} value={comment} onChange={(e) => setComment(e.target.value)} />
          </label>
          <div className="dev-row">
            <button type="submit" className="dev-button is-primary" disabled={busy}>
              {issue ? t("关闭这个 Issue") : t("关闭这个 PR")}
            </button>
            <button type="button" className="dev-button" onClick={() => setComment(null)}>
              {t("取消")}
            </button>
          </div>
        </form>
      ) : (
        <div className="dev-row dev-item-actions">
          {item ? null : (
            <a className="dev-button" href={finding.url} target="_blank" rel="noreferrer">
              <ExternalLink size={13} aria-hidden="true" />
              {t("在 GitHub 上看")}
            </a>
          )}
          {settled ? null : item ? (
            finding.verdict === "done" ? (
              <>
                <button type="button" className="dev-button is-primary" disabled={busy} onClick={() => void send("close", t("好，算做完了"))}>
                  {t("确实做完了")}
                </button>
                <button type="button" className="dev-button" disabled={busy} onClick={() => void send("keep", t("放回待选了"))}>
                  {t("还没有，放回待选")}
                </button>
              </>
            ) : null
          ) : (
            <>
              <button type="button" className="dev-button" disabled={busy} onClick={() => setComment(finding.comment)}>
                {t("关闭…")}
              </button>
              {issue && finding.verdict === "done" && !finding.decided ? (
                <button type="button" className="dev-button" disabled={busy} onClick={() => void send("mark", t("#{number} 已打上标签", { number: finding.number }))}>
                  {t("只打标签")}
                </button>
              ) : null}
              <button type="button" className="dev-button" disabled={busy} onClick={() => void send("keep", t("好，先留着"))}>
                {t("先留着")}
              </button>
            </>
          )}
        </div>
      )}
    </article>
  );
}
