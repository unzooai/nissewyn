"use client";

import { FileCheck2, FolderOutput, RefreshCw, ShieldAlert, ShieldCheck } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { t } from "./i18n";
import { inDesktopApp, pickFolder } from "./lib/core-connection";
import type { RuntimeRecordCopy, RuntimeRecords, RuntimeTaskPort } from "./lib/provider";

const MB = 1024 * 1024;

function size(bytes: number): string {
  if (bytes >= 1024 * MB) return `${(bytes / 1024 / MB).toFixed(1)} GB`;
  if (bytes >= MB) return `${(bytes / MB).toFixed(1)} MB`;
  return `${Math.max(bytes ? 1 : 0, Math.round(bytes / 1024))} KB`;
}

/**
 * 设置 › 数据 › 运行记录。
 *
 * 每次运行做出的文件都留一份副本，之后改了原文件也查得到当时的样子。
 * 这里定副本留多久、占多少，删之前先说会删什么；也能把一项任务的完整记录导出来交给别人核对。
 */
export function RecordsPanel({
  runtime,
  tasks,
  notify,
}: {
  runtime: Pick<RuntimeTaskPort, "records" | "recordsImpact" | "setRecordsPolicy" | "taskRecords" | "exportRecord" | "verifyRecord">;
  tasks: Array<{ id: string; title: string }>;
  notify: (message: string) => void;
}) {
  const [data, setData] = useState<RuntimeRecords | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [quota, setQuota] = useState(2048);
  const [days, setDays] = useState(0);
  const [warning, setWarning] = useState<string | null>(null);
  const [taskId, setTaskId] = useState("");
  const [copies, setCopies] = useState<RuntimeRecordCopy[] | null>(null);

  const show = useCallback((next: RuntimeRecords) => {
    setData(next);
    setQuota(Math.round(next.quotaBytes / MB));
    setDays(next.keepDays ?? 0);
    setWarning(null);
  }, []);

  const load = useCallback(async () => {
    try {
      show(await runtime.records());
      setError(null);
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    }
  }, [runtime, show]);

  useEffect(() => {
    // eslint-disable-next-line react-hooks/set-state-in-effect
    void load();
  }, [load]);

  async function work(action: () => Promise<void>) {
    setBusy(true);
    try {
      await action();
    } catch (failure) {
      notify(t("没有做成：{error}", { error: failure instanceof Error ? failure.message : String(failure) }));
    } finally {
      setBusy(false);
    }
  }

  const changed = data !== null && (quota !== Math.round(data.quotaBytes / MB) || days !== (data.keepDays ?? 0));

  function save() {
    void work(async () => {
      const keepDays = days || null;
      if (!warning) {
        const impact = await runtime.recordsImpact(quota, keepDays);
        if (impact.copies > 0) {
          setWarning(
            t("会删掉 {tasks} 项任务的 {copies} 份副本，腾出 {size}。你文件夹里的原文件不动。再按一次确认。", {
              tasks: impact.tasks,
              copies: impact.copies,
              size: size(impact.bytes),
            }),
          );
          return;
        }
      }
      show(await runtime.setRecordsPolicy(quota, keepDays));
      notify(t("已保存"));
    });
  }

  function choose(id: string) {
    setTaskId(id);
    setCopies(null);
    if (id) void work(async () => setCopies(await runtime.taskRecords(id)));
  }

  const quotas = [512, 2048, 10240, 51200];
  const periods = [0, 7, 30, 90, 365];

  return (
    <section className="settings-group clients-group" id="settings-records" aria-label={t("运行记录")}>
      <div className="skills-heading">
        <span>{t("运行记录")}</span>
        <h2>{t("每次运行做了什么，事后都查得到")}</h2>
        <button type="button" onClick={() => void load()} aria-label={t("重新检查")} title={t("重新检查")} disabled={busy}>
          <RefreshCw size={14} aria-hidden="true" />
        </button>
      </div>
      <p className="skills-intro">
        {t("运行做出的文件会留一份副本，之后改了原文件也看得到当时的样子。副本和操作记录只存在这台电脑上；超过 50 MB 的文件不留副本。")}
      </p>
      {error ? (
        <p className="skills-empty">{t("读取失败：{error}", { error })}</p>
      ) : !data ? (
        <p className="skills-empty">{t("正在读取…")}</p>
      ) : (
        <ul className="clients-list">
          <li>
            {data.auditIntact ? <ShieldCheck size={15} aria-hidden="true" /> : <ShieldAlert size={15} aria-hidden="true" />}
            <span>
              <strong>{data.auditIntact ? t("操作记录完整，没有被改过") : t("操作记录对不上，可能被改过或删过")}</strong>
              <small>
                {data.auditIntact ? t("共 {count} 条", { count: data.auditEntries }) : (data.auditDetail ?? "")}
              </small>
            </span>
          </li>
          <li>
            <FileCheck2 size={15} aria-hidden="true" />
            <span>
              <strong>{t("{count} 份文件副本，占 {size}", { count: data.copies, size: size(data.bytes) })}</strong>
              <small>{t("最多占 {size}，满了先删最早的", { size: size(data.quotaBytes) })}</small>
            </span>
          </li>
        </ul>
      )}
      {data && (
        <form
          className="agent-rule-form"
          onSubmit={(event) => {
            event.preventDefault();
            save();
          }}
        >
          <select aria-label={t("副本最多占多少")} value={quota} onChange={(event) => { setQuota(Number(event.target.value)); setWarning(null); }}>
            {[...new Set([...quotas, quota])].sort((a, b) => a - b).map((value) => (
              <option key={value} value={value}>{t("最多占 {size}", { size: size(value * MB) })}</option>
            ))}
          </select>
          <select aria-label={t("副本留多久")} value={days} onChange={(event) => { setDays(Number(event.target.value)); setWarning(null); }}>
            {[...new Set([...periods, days])].sort((a, b) => a - b).map((value) => (
              <option key={value} value={value}>{value ? t("留 {days} 天", { days: value }) : t("一直留着")}</option>
            ))}
          </select>
          <button type="submit" disabled={busy || !changed}>{warning ? t("确认删除并保存") : t("保存")}</button>
        </form>
      )}
      {warning && <p className="skills-empty" role="alert">{warning}</p>}

      <div className="agent-rule-form">
        <select aria-label={t("选一项任务")} value={taskId} onChange={(event) => choose(event.target.value)}>
          <option value="">{t("选一项任务")}</option>
          {tasks.map((task) => (
            <option key={task.id} value={task.id}>{task.title}</option>
          ))}
        </select>
        {inDesktopApp() && (
          <>
            <button
              type="button"
              disabled={busy || !taskId}
              onClick={() =>
                void work(async () => {
                  const folder = await pickFolder("");
                  if (folder) notify(t("已导出到 {folder}", { folder: await runtime.exportRecord(taskId, folder) }));
                })
              }
            >
              <FolderOutput size={14} aria-hidden="true" />
              {t("导出记录")}
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={() =>
                void work(async () => {
                  const folder = await pickFolder("");
                  if (!folder) return;
                  const verdict = await runtime.verifyRecord(folder);
                  notify(verdict.intact ? t("这份记录完整，没有被改过") : t("这份记录对不上：{problems}", { problems: verdict.problems.join("; ") }));
                })
              }
            >
              <FileCheck2 size={14} aria-hidden="true" />
              {t("核对一份记录")}
            </button>
          </>
        )}
      </div>
      <p className="skills-intro">
        {t("导出的文件夹里有这项任务的对话、步骤、授权和文件副本，记录里像密钥的内容会遮掉，文件副本保持原样。交给别人之前先自己看一遍。")}
      </p>
      {copies && copies.length === 0 && <p className="skills-empty">{t("这项任务还没有文件副本。")}</p>}
      {copies && copies.length > 0 && (
        <ul className="clients-list">
          {copies.map((copy) => (
            <li key={copy.id}>
              {copy.trusted ? <FileCheck2 size={15} aria-hidden="true" /> : <ShieldAlert size={15} aria-hidden="true" />}
              <span>
                <strong>{copy.name}</strong>
                <small>
                  {[
                    size(copy.bytes),
                    new Date(copy.createdAt).toLocaleString(),
                    copy.provider ? t("来自 {name}", { name: copy.provider }) : null,
                    copy.trusted ? null : t("内容和来源说的不一致"),
                  ].filter(Boolean).join(" · ")}
                </small>
              </span>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
