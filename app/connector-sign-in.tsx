"use client";

import { Copy, ExternalLink, LogIn } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { t } from "./i18n";
import type { RuntimeGithubCli, RuntimeSignIn, RuntimeTaskPort } from "./lib/provider";

export type SignInPort = Pick<
  RuntimeTaskPort,
  "connectConnector" | "signInConnector" | "signInStatus" | "cancelSignIn" | "githubCli" | "installGithubCli"
>;

function message(failure: unknown): string {
  return failure instanceof Error ? failure.message : String(failure);
}

/** 登录没成的原因：运行时的两个码，其余是对方服务的原话。 */
export function signInProblem(problem: string): string {
  if (problem === "timeout") return t("等太久了，没有收到登录结果。再试一次。");
  if (problem === "cancelled") return t("登录取消了。");
  return t("没有登录成：{error}", { error: problem });
}

/** 一次浏览器登录：开始、等着、取消。页面关掉就不再等。 */
function useSignIn(runtime: SignInPort, onDone: (tools: string[]) => void) {
  const [attempt, setAttempt] = useState<RuntimeSignIn | null>(null);
  const [starting, setStarting] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const finished = useRef(onDone);
  const waiting = attempt && (attempt.state === "waiting" || attempt.state === "checking") ? attempt.id : null;

  useEffect(() => {
    finished.current = onDone;
  });

  useEffect(() => {
    if (!waiting) return;
    let live = true;
    const timer = window.setInterval(() => {
      runtime.signInStatus(waiting).then(
        (now) => {
          if (!live) return;
          if (now.state === "done") {
            live = false;
            setAttempt(null);
            finished.current(now.tools);
          } else if (now.state === "failed" || now.state === "none") {
            live = false;
            setAttempt(null);
            setProblem(signInProblem(now.state === "none" ? "cancelled" : now.problem));
          } else {
            setAttempt(now);
          }
        },
        // 后台服务一时没回答：下一次再问。
        () => {},
      );
    }, 1000);
    return () => {
      live = false;
      window.clearInterval(timer);
    };
  }, [runtime, waiting]);

  const begin = useCallback(
    async (change: Parameters<SignInPort["signInConnector"]>[0], open: boolean) => {
      setStarting(true);
      setProblem(null);
      try {
        const begun = await runtime.signInConnector(change);
        setAttempt(begun);
        if (open) window.open(begun.url, "_blank", "noopener");
      } catch (failure) {
        setProblem(signInProblem(message(failure)));
      } finally {
        setStarting(false);
      }
    },
    [runtime],
  );

  const cancel = useCallback(() => {
    if (attempt) void runtime.cancelSignIn(attempt.id).catch(() => {});
    setAttempt(null);
  }, [attempt, runtime]);

  return { attempt, starting, problem, begin, cancel };
}

/** 在浏览器里登录一个服务。`change` 是要连接的那个；自定义的带名称和地址。 */
export function BrowserSignIn({
  runtime,
  name,
  change,
  disabled,
  primary = true,
  onDone,
}: {
  runtime: SignInPort;
  name: string;
  change: { id: string; name?: string; url?: string };
  disabled?: boolean;
  primary?: boolean;
  onDone: (tools: string[]) => void;
}) {
  const { attempt, starting, problem, begin, cancel } = useSignIn(runtime, onDone);
  return (
    <div className="connector-sign-in">
      {attempt ? (
        <>
          <p role="status">
            {attempt.state === "checking" ? t("登录好了，正在测试…") : t("在浏览器里登录 {name} 并点同意，这里会自动继续。", { name })}
          </p>
          <span className="connector-actions">
            <a href={attempt.url} target="_blank" rel="noreferrer">
              {t("没有打开？点这里")} <ExternalLink size={12} aria-hidden="true" />
            </a>
            <button type="button" onClick={cancel}>
              {t("取消")}
            </button>
          </span>
        </>
      ) : (
        <button
          type="button"
          className={primary ? "primary" : ""}
          disabled={disabled || starting}
          onClick={() =>
            void begin(
              { ...change, done: t("登录好了，可以关掉这个页面，回到 Nissewyn。"), failed: t("没有登录成，回到 Nissewyn 再试一次。") },
              true,
            )
          }
        >
          <LogIn size={14} aria-hidden="true" /> {starting ? t("正在准备…") : t("在浏览器里登录")}
        </button>
      )}
      {problem && <p className="proxy-problem">{problem}</p>}
    </div>
  );
}

/** 用这台电脑上的 GitHub 命令行工具（gh）连接：选一个账号，或者登录一个。 */
export function GithubSignIn({
  runtime,
  current,
  onDone,
  onOpenTerminal,
}: {
  runtime: SignInPort;
  /** 现在连着的账号。 */
  current: string | null;
  onDone: (tools: string[]) => void;
  onOpenTerminal?: (sessionId: string) => void;
}) {
  const [cli, setCli] = useState<RuntimeGithubCli | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const signIn = useSignIn(runtime, onDone);
  const missing = cli !== null && !cli.installed;

  // 装的时候每隔几秒看一次：装好就接着往下走。
  useEffect(() => {
    let live = true;
    const look = () =>
      runtime.githubCli().then(
        (now) => {
          if (live) setCli(now);
        },
        (failure) => {
          if (live) setProblem(message(failure));
        },
      );
    if (cli === null) void look();
    const timer = missing ? window.setInterval(look, 4000) : undefined;
    return () => {
      live = false;
      window.clearInterval(timer);
    };
  }, [runtime, cli, missing]);

  async function run(what: () => Promise<void>) {
    setBusy(true);
    setProblem(null);
    try {
      await what();
    } catch (failure) {
      setProblem(message(failure));
    } finally {
      setBusy(false);
    }
  }

  const { attempt } = signIn;
  return (
    <div className="connector-sign-in">
      {attempt ? (
        <>
          <p role="status">
            {attempt.state === "checking" ? t("登录好了，正在测试…") : t("在 GitHub 的页面上输入这个验证码并点同意，这里会自动继续。")}
          </p>
          {attempt.state === "waiting" && <code className="connector-code">{attempt.code}</code>}
          <span className="connector-actions">
            {attempt.state === "waiting" && (
              <button
                type="button"
                className="primary"
                onClick={() => {
                  navigator.clipboard.writeText(attempt.code).then(
                    () => setCopied(true),
                    () => setCopied(false),
                  );
                  window.open(attempt.url, "_blank", "noopener");
                }}
              >
                <Copy size={14} aria-hidden="true" /> {copied ? t("已复制，再打开一次 GitHub") : t("复制验证码并打开 GitHub")}
              </button>
            )}
            <button type="button" onClick={signIn.cancel}>
              {t("取消")}
            </button>
          </span>
        </>
      ) : !cli ? (
        !problem && <p>{t("正在看这台电脑上的 GitHub 登录…")}</p>
      ) : !cli.installed ? (
        <>
          <p>{t("用 GitHub 官方的命令行工具（gh）登录，不用建密钥。这台电脑还没装它。")}</p>
          <span className="connector-actions">
            {cli.canInstall && onOpenTerminal && (
              <button type="button" className="primary" disabled={busy} onClick={() => void run(async () => onOpenTerminal(await runtime.installGithubCli()))}>
                {t("在终端里安装")}
              </button>
            )}
            <a href={cli.installUrl} target="_blank" rel="noreferrer">
              {t("去官网下载")} <ExternalLink size={12} aria-hidden="true" />
            </a>
          </span>
          <p className="proxy-hint">{t("装好后回到这里登录。")}</p>
        </>
      ) : (
        <>
          {cli.accounts.length > 0 && <p>{t("选一个账号。读 Issue、推送代码和开草稿 PR 都用它。")}</p>}
          <span className="connector-actions">
            {cli.accounts.map((account) => (
              <button
                key={account.login}
                type="button"
                className={account.login !== current && account.works ? "primary" : ""}
                disabled={busy || signIn.starting || !account.works}
                title={account.works ? undefined : t("它的登录已经失效，要重新登录")}
                onClick={() =>
                  void run(async () => onDone(await runtime.connectConnector({ id: "github", account: account.login })))
                }
              >
                @{account.login}
                {account.login === current ? t("（正在用）") : account.works ? "" : t("（已失效）")}
              </button>
            ))}
            <button
              type="button"
              className={cli.accounts.length === 0 ? "primary" : ""}
              disabled={busy || signIn.starting}
              onClick={() => {
                setCopied(false);
                void signIn.begin({ id: "github" }, false);
              }}
            >
              <LogIn size={14} aria-hidden="true" />{" "}
              {signIn.starting ? t("正在准备…") : cli.accounts.length ? t("登录另一个账号") : t("登录 GitHub")}
            </button>
          </span>
          {busy && <p role="status">{t("正在测试…")}</p>}
          <p className="proxy-hint">
            {t("登录由 gh 保管，Nissewyn 用的时候才向它要，不另存。它能读写这个账号能进的所有仓库；只想开放几个仓库，就改用密钥。")}
          </p>
        </>
      )}
      {(problem ?? cli?.problem ?? signIn.problem) && <p className="proxy-problem">{problem ?? cli?.problem ?? signIn.problem}</p>}
    </div>
  );
}
