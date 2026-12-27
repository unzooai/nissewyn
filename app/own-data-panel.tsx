"use client";

import { useCallback, useEffect, useState } from "react";
import { FolderOpen, History } from "lucide-react";
import { dateLocale, t } from "./i18n";
import { restartService, revealPath } from "./lib/core-connection";
import { explainRuntime, type OwnData, type RuntimeMore } from "./lib/runtime-more";

const kindLabel = (kind: OwnData["kinds"][number]["kind"]): string =>
  ({
    tasks: t("任务和对话"),
    results: t("任务做出来的文件的留底"),
    memory: t("记忆和提醒习惯"),
    records: t("操作记录"),
    snapshots: t("升级前的数据留底"),
    setup: t("工作区、连接、技能和设置"),
    other: t("其他"),
  })[kind];

function size(bytes: number): string {
  const [value, unit] = bytes >= 1024 * 1024 ? [bytes / 1024 / 1024, "MB"] : [bytes / 1024, "KB"];
  return `${value.toLocaleString(dateLocale(), { maximumFractionDigits: 1 })} ${unit}`;
}

/** 设置 › 数据：都存了什么、在哪，卸载后留下什么，升级出了问题怎么回去。 */
export function OwnDataPanel({ more, notify }: { more: RuntimeMore; notify: (message: string) => void }) {
  const [data, setData] = useState<OwnData | null>(null);
  const [sure, setSure] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const load = useCallback(() => more.ownData().then(setData, () => undefined), [more]);
  useEffect(() => {
    const first = window.setTimeout(() => void load(), 0);
    return () => window.clearTimeout(first);
  }, [load]);
  if (!data) return null;

  const fail = (error: unknown) => notify(explainRuntime(error instanceof Error ? error.message : String(error)));
  const when = (at: string) => new Date(at).toLocaleString(dateLocale(), { dateStyle: "medium", timeStyle: "short" });

  async function goBack(id: string) {
    setBusy(true);
    try {
      setData(await more.restoreAtNextStart(id));
      // 换文件要在后台服务重启的那一刻。有任务或终端开着就等它们完。
      if (await restartService(false)) window.location.reload();
      else notify(t("有任务在跑或终端开着。都结束后，后台服务下次启动时回到那一份。"));
    } catch (error) {
      fail(error);
    } finally {
      setSure(null);
      setBusy(false);
    }
  }

  return (
    <section className="settings-group clients-group own-data" id="settings-own-data" aria-label={t("这台电脑上的数据")}>
      <div>
        <span>{t("都在这台电脑上")}</span>
        <h2>{t("存了什么，在哪里")}</h2>
      </div>
      <ul className="own-data-list">
        {data.kinds
          .filter((kind) => kind.bytes > 0)
          .map((kind) => (
            <li key={kind.kind}>
              <span>{kindLabel(kind.kind)}</span>
              <strong>{size(kind.bytes)}</strong>
            </li>
          ))}
      </ul>
      <p className="skills-intro">
        <code>{data.folder}</code>{" "}
        <button type="button" onClick={() => revealPath(data.folder).catch(fail)}>
          <FolderOpen size={13} aria-hidden="true" /> {t("打开文件夹")}
        </button>
      </p>

      <h3>{t("卸载以后留下什么")}</h3>
      <p className="skills-intro">
        {t("卸载只删程序。上面这个文件夹会留着，重新安装后任务和设置都还在。不想留，卸载后自己删掉它。")}
        {data.service_folder && ` ${t("还有 {folder}，只有后台服务的运行记录，可以一起删。", { folder: data.service_folder })}`}
      </p>
      <p className="skills-intro">
        {data.keys.length > 0
          ? t("{names} 的登录存在系统的凭据库里，不在这个文件夹。卸载前先在 设置 › 能力 › 连接器 里断开，就会一起删掉。", { names: data.keys.join(", ") })
          : t("连接器的登录存在系统的凭据库里，不在这个文件夹。你现在没有连接任何服务。")}{" "}
        {t("后台服务会停下，“登录系统后在后台运行”和手机在外面用的地址也会一起撤掉。你自己的文件夹、智能体程序和 Unzoo 浏览器都不会动。")}
      </p>

      <h3>{t("回到升级之前")}</h3>
      <p className="skills-intro">
        {t("每次换版本，后台服务启动前都会先把任务和设置留一份，保留最近 5 份。新版本有问题时，可以把数据退回去；退回之前也会把现在的留一份。任务做出来的文件不受影响。")}
      </p>
      {data.snapshots.length === 0 ? (
        <p className="skills-empty">{t("还没有留底。下次升级时会留第一份。")}</p>
      ) : (
        <ul className="own-data-list">
          {data.snapshots.slice(0, 8).map((snapshot) => (
            <li key={snapshot.id}>
              <span>
                <History size={13} aria-hidden="true" /> {when(snapshot.taken_at)}
                <small>{t("版本 {version} 的数据", { version: snapshot.version })}</small>
              </span>
              {data.restore_next === snapshot.id ? (
                <button type="button" disabled={busy} onClick={() => void more.restoreAtNextStart(null).then(setData, fail)}>
                  {t("下次启动时退回 · 取消")}
                </button>
              ) : (
                <button
                  type="button"
                  className={sure === snapshot.id ? "is-sure" : ""}
                  disabled={busy}
                  onClick={() => (sure === snapshot.id ? void goBack(snapshot.id) : setSure(snapshot.id))}
                >
                  {sure === snapshot.id ? t("再按一次，退回到这一份") : t("退回到这一份")}
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
