"use client";

import { useEffect, useState } from "react";
import { t } from "./i18n";
import {
  appVersion,
  checkRelease,
  openRelease,
  replaceService,
  serviceStatus,
  type ReleaseCheck,
  type ServiceStatus,
} from "./lib/core-connection";

/** Set to "off" when the person does not want Nissewyn to look for new versions. */
const CHECK_KEY = "nissewyn-update-check";
/** The version whose notice was put away. */
const LATER_KEY = "nissewyn-update-later";
const RELEASE_MS = 24 * 60 * 60 * 1000;
const SERVICE_MS = 60 * 1000;

function read(key: string): string | null {
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
}

function write(key: string, value: string) {
  try {
    window.localStorage.setItem(key, value);
  } catch {
    // This window only, then.
  }
}

const message = (error: unknown) => (error instanceof Error ? error.message : String(error));

/**
 * 升级提示（只在桌面版里）：
 * - 有新版本：打开发布页，由人自己下载安装。不在后台下载，也不替人安装。
 * - 升级后旧的后台服务还没换下来：有任务在跑就等它跑完；开着终端就先问。
 */
export function UpdateNotice() {
  const [release, setRelease] = useState<ReleaseCheck | null>(null);
  const [service, setService] = useState<ServiceStatus | null>(null);
  const [replacing, setReplacing] = useState(false);
  /** 收起到下次打开：它可能挡着正在用的东西。 */
  const [away, setAway] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    const look = () => {
      if (read(CHECK_KEY) === "off") return;
      checkRelease()
        .then((found) => setRelease(found.newer && read(LATER_KEY) !== found.latest ? found : null))
        // Offline, or GitHub is not answering: nothing to say, look again tomorrow.
        .catch(() => undefined);
    };
    look();
    const again = setInterval(look, RELEASE_MS);
    return () => clearInterval(again);
  }, []);

  const outdated = service?.outdated;
  useEffect(() => {
    // Replaced, or never outdated: it stays that way for this window's life.
    if (outdated === false) return;
    const look = () => void serviceStatus().then(setService).catch(() => undefined);
    if (outdated === undefined) look();
    const again = setInterval(look, SERVICE_MS);
    return () => clearInterval(again);
  }, [outdated]);

  async function replace(closeTerminals: boolean) {
    setReplacing(true);
    setError("");
    try {
      const now = await replaceService(closeTerminals);
      if (!now.outdated) {
        // The new service has its own address and token.
        window.location.reload();
        return;
      }
      setService(now);
    } catch (failure) {
      setError(t("没能更新后台服务：{error}", { error: message(failure) }));
    }
    setReplacing(false);
  }

  const showService = outdated && !away;
  if (!release && !showService) return null;
  const work = service?.work ?? null;
  const running = work ? work.runs > 0 : true;
  return (
    <div className="update-notices" role="status">
      {showService && (
        <section className="update-notice">
          <strong>{t("后台服务还是升级前的版本")}</strong>
          <p>
            {!work
              ? t("读不到它在做什么，所以没有替换。重启电脑后会换成新版。")
              : work.runs > 0
                ? t("有 {count} 个任务正在运行，没有打断它们。等它们跑完，就可以在这里更新。", { count: work.runs })
                : work.terminals > 0
                  ? t("还开着 {count} 个终端，更新会关掉它们，里面正在运行的命令也会停止。", { count: work.terminals })
                  : t("现在没有任务在跑，可以更新。页面会重新载入。")}
          </p>
          {error && <p role="alert">{error}</p>}
          <div className="update-notice-actions">
            <button type="button" disabled={replacing} onClick={() => setAway(true)}>
              {t("以后再说")}
            </button>
            {!running && (
              <button className="primary" type="button" disabled={replacing} onClick={() => void replace((work?.terminals ?? 0) > 0)}>
                {replacing ? t("正在更新…") : work?.terminals ? t("关掉终端并更新") : t("更新后台服务")}
              </button>
            )}
          </div>
        </section>
      )}
      {release && (
        <section className="update-notice">
          <strong>{t("Nissewyn {version} 可以下载了", { version: release.latest })}</strong>
          <p>{t("你现在用的是 {version}。下载安装包后直接安装，任务和设置都会保留。", { version: release.current })}</p>
          <div className="update-notice-actions">
            <button
              type="button"
              onClick={() => {
                write(LATER_KEY, release.latest);
                setRelease(null);
              }}
            >
              {t("跳过这个版本")}
            </button>
            <button className="primary" type="button" onClick={() => void openRelease(release.latest).catch(() => undefined)}>
              {t("打开下载页")}
            </button>
          </div>
        </section>
      )}
    </div>
  );
}

/** 设置 › 运行偏好里的一行：当前版本、要不要自动查新版本、现在就查。 */
export function UpdateSetting() {
  const [version, setVersion] = useState("");
  const [enabled, setEnabled] = useState(() => read(CHECK_KEY) !== "off");
  const [checking, setChecking] = useState(false);
  const [result, setResult] = useState("");
  const [newer, setNewer] = useState<string | null>(null);

  useEffect(() => {
    appVersion().then(setVersion).catch(() => undefined);
  }, []);

  async function check() {
    setChecking(true);
    setResult("");
    try {
      const found = await checkRelease();
      setNewer(found.newer ? found.latest : null);
      setResult(found.newer ? t("Nissewyn {version} 可以下载了", { version: found.latest }) : t("已经是最新版本"));
    } catch (failure) {
      setResult(t("没能检查新版本：{error}", { error: message(failure) }));
    }
    setChecking(false);
  }

  return (
    <div className="setting-row update-setting">
      <span>
        <strong>{version ? t("检查新版本（当前 {version}）", { version }) : t("检查新版本")}</strong>
        <small>{t("每天向 GitHub 查一次版本号，不发送你的内容；有新版只提示，不自动安装。")}</small>
        {result && <small role="status">{result}</small>}
      </span>
      <span className="update-setting-actions">
        {newer ? (
          <button type="button" onClick={() => void openRelease(newer).catch(() => undefined)}>
            {t("打开下载页")}
          </button>
        ) : (
          <button type="button" disabled={checking} onClick={() => void check()}>
            {checking ? t("正在检查…") : t("现在检查")}
          </button>
        )}
        <button
          className={`switch-control ${enabled ? "on" : ""}`}
          type="button"
          role="switch"
          aria-checked={enabled}
          aria-label={t("自动检查新版本")}
          onClick={() => {
            write(CHECK_KEY, enabled ? "off" : "on");
            setEnabled(!enabled);
          }}
        >
          <i />
        </button>
      </span>
    </div>
  );
}
