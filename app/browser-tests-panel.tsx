"use client";

import { FolderOpen, Plus, RefreshCw, Trash2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { locale, t } from "./i18n";
import { inDesktopApp, pickFolder } from "./lib/core-connection";
import type { AgentRulePort, BrowserTestFolder } from "./lib/provider";

/**
 * 哪些项目可以让智能体跑自己的浏览器自动化（Playwright 测试之类），到什么时候。
 * 别处一律用给它的浏览器。只有人能开，到点自己关。
 */
export function BrowserTestsPanel({ rules, notify }: { rules: AgentRulePort; notify(message: string): void }) {
  const [folders, setFolders] = useState<BrowserTestFolder[]>([]);
  const [folder, setFolder] = useState("");
  const [hours, setHours] = useState(8);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const reload = useCallback(async () => {
    try {
      setFolders(await rules.browserTests());
      setError(null);
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    }
  }, [rules]);

  useEffect(() => {
    // eslint-disable-next-line react-hooks/set-state-in-effect
    void reload();
  }, [reload]);

  async function change(work: () => Promise<BrowserTestFolder[]>, done: string) {
    setBusy(true);
    try {
      setFolders(await work());
      notify(done);
      return true;
    } catch (reason) {
      notify(reason instanceof Error ? reason.message : String(reason));
      return false;
    } finally {
      setBusy(false);
    }
  }

  async function choose() {
    try {
      const picked = await pickFolder(folder);
      if (picked) setFolder(picked);
    } catch (reason) {
      notify(reason instanceof Error ? reason.message : String(reason));
    }
  }

  return (
    <section className="agent-rules" aria-label={t("项目自己的浏览器测试")}>
      <header>
        <span>
          <strong>{t("项目自己的浏览器测试")}</strong>
          <small>
            {t("智能体平时只能用给它的浏览器，不能装或启动 Playwright、Puppeteer、Selenium 这类工具。项目本身要跑这些测试时，在这里为它的文件夹开一段时间，到点自动关闭。你自己在终端里用不受影响。")}
          </small>
        </span>
        <button type="button" aria-label={t("刷新")} title={t("刷新")} onClick={() => void reload()}>
          <RefreshCw size={14} />
        </button>
      </header>
      {error ? (
        <p className="agent-rules-empty">{t("读取失败：{error}", { error })}</p>
      ) : folders.length === 0 ? (
        <p className="agent-rules-empty">{t("现在没有开放的文件夹。")}</p>
      ) : (
        <ul>
          {folders.map((item) => (
            <li key={item.id}>
              <em className="is-allow">{t("开放中")}</em>
              <span>
                <code>{item.folder}</code>
                <small>
                  {t("到 {time}", {
                    time: new Date(item.expiresAt).toLocaleString(locale(), { dateStyle: "short", timeStyle: "short" }),
                  })}
                </small>
              </span>
              <button
                type="button"
                aria-label={t("现在关闭 {folder}", { folder: item.folder })}
                title={t("现在关闭")}
                disabled={busy}
                onClick={() => void change(() => rules.endBrowserTests(item.id), t("已关闭"))}
              >
                <Trash2 size={14} />
              </button>
            </li>
          ))}
        </ul>
      )}
      <form
        className="agent-rule-form"
        onSubmit={(event) => {
          event.preventDefault();
          void change(() => rules.allowBrowserTests(folder.trim(), hours), t("已开放")).then((ok) => ok && setFolder(""));
        }}
      >
        <input
          type="text"
          aria-label={t("项目文件夹")}
          placeholder={t("项目文件夹")}
          value={folder}
          spellCheck={false}
          onChange={(event) => setFolder(event.target.value)}
        />
        {inDesktopApp() && (
          <button type="button" onClick={() => void choose()}>
            <FolderOpen size={14} />
            {t("选择")}
          </button>
        )}
        <select aria-label={t("开多久")} value={hours} onChange={(event) => setHours(Number(event.target.value))}>
          {[1, 8, 24].map((value) => (
            <option key={value} value={value}>
              {t("{hours} 小时", { hours: value })}
            </option>
          ))}
        </select>
        <button type="submit" disabled={busy || !folder.trim()}>
          <Plus size={14} />
          {t("开放")}
        </button>
      </form>
    </section>
  );
}
