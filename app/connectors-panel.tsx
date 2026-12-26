"use client";

import { Check, ExternalLink, KeyRound, Link2, Plus, RefreshCw, Trash2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { locale, t } from "./i18n";
import { BrowserSignIn, GithubSignIn, type SignInPort } from "./connector-sign-in";
import type { RuntimeConnector, RuntimeTaskPort } from "./lib/provider";

/** The catalog's own text is English; the Chinese for it lives here. */
const zhCatalog: Record<string, { about: string; help: string; secret: string; fields?: Record<string, string> }> = {
  github: {
    about: "仓库、Issue、Pull Request 和 Actions。",
    secret: "个人访问令牌",
    help: "建一个细粒度令牌，只选你允许的仓库，按需要给内容、Issue、Pull Request、Actions 的读写权限。",
  },
  linear: {
    about: "Issue、项目、周期和评论。",
    secret: "API 密钥",
    help: "Settings › Account › Security & access › Personal API keys。",
  },
  stripe: {
    about: "客户、付款、订阅和发票。",
    secret: "受限 API 密钥",
    help: "建一个受限密钥（标记给智能体用），只给你要它做的权限。先用测试模式的密钥试。",
  },
  notion: {
    about: "你分享给它的页面、数据库和评论。",
    secret: "内部集成密钥",
    help: "建一个内部集成，复制它的密钥，再把允许它用的页面分享给它（••• › Connections）。",
  },
  atlassian: {
    about: "你的 Atlassian Cloud 站点上的 Jira 和 Confluence。",
    secret: "API 令牌",
    help: "为下面这个账号建一个 API 令牌。",
    fields: { site: "站点地址", email: "账号邮箱" },
  },
};

function text(connector: RuntimeConnector) {
  const zh = locale() === "zh-CN" ? zhCatalog[connector.id] : undefined;
  return {
    about: zh?.about ?? connector.about,
    secret: zh?.secret ?? connector.secretLabel,
    help: zh?.help ?? connector.secretHelp ?? "",
    field: (key: string, label: string) => zh?.fields?.[key] ?? label,
  };
}

function message(failure: unknown): string {
  return failure instanceof Error ? failure.message : String(failure);
}

/**
 * 设置 › 能力 › 连接器。
 *
 * 把 GitHub、Linear、Notion 这类在线服务作为工具交给受管智能体。密钥只存在系统凭据库里，
 * 智能体启动的是替它拿着密钥的桥（`connector-stdio`），配置、参数、提示词里都没有密钥。
 * 读的工具直接用，改动服务的要你批准，付款和删除每次都问。
 */
export function ConnectorsPanel({
  runtime,
  notify,
  onOpenTerminal,
}: {
  runtime: Pick<RuntimeTaskPort, "connectors" | "testConnector" | "enableConnector" | "disconnectConnector"> & SignInPort;
  notify: (message: string) => void;
  onOpenTerminal?: (sessionId: string) => void;
}) {
  const [list, setList] = useState<RuntimeConnector[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  /** The connector whose form is open; "custom" for adding one. */
  const [open, setOpen] = useState<string | null>(null);
  const [secret, setSecret] = useState("");
  const [fields, setFields] = useState<Record<string, string>>({});
  const [customName, setCustomName] = useState("");
  const [customUrl, setCustomUrl] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  /** 用密钥，而不是登录。 */
  const [withKey, setWithKey] = useState(false);

  const load = useCallback(async () => {
    try {
      setList(await runtime.connectors());
      setError(null);
    } catch (failure) {
      setError(message(failure));
    }
  }, [runtime]);

  useEffect(() => {
    let live = true;
    runtime.connectors().then(
      (connectors) => {
        if (!live) return;
        setList(connectors);
        setError(null);
      },
      (failure) => {
        if (live) setError(message(failure));
      },
    );
    return () => {
      live = false;
    };
  }, [runtime]);

  function openForm(connector: RuntimeConnector | null) {
    setOpen(connector ? connector.id : "custom");
    setSecret("");
    setFields(connector ? { ...connector.values } : {});
    setCustomName("");
    setCustomUrl("");
    setProblem(null);
    // Stripe 动的是钱：受限密钥能只给要用的权限，先给这个。
    setWithKey(!connector || connector.signIn === null || connector.id === "stripe");
  }

  /** 登录成了：运行时已经测试过、存好了。 */
  async function signedIn(name: string, tools: string[]) {
    notify(t("已连接 {name}，智能体可以用它的 {count} 个工具", { name, count: tools.length }));
    setOpen(null);
    await load();
  }

  async function connect(connector: RuntimeConnector | null) {
    const id = connector ? connector.id : "custom";
    setBusy(id);
    setProblem(null);
    try {
      const tools = connector
        ? await runtime.connectConnector({ id: connector.id, secret: secret.trim(), fields })
        : await runtime.connectConnector({ id: "custom", name: customName.trim(), url: customUrl.trim(), secret: secret.trim() });
      const name = connector ? connector.name : customName.trim();
      notify(t("已连接 {name}，智能体可以用它的 {count} 个工具", { name, count: tools.length }));
      setOpen(null);
      setSecret("");
      await load();
    } catch (failure) {
      setProblem(message(failure));
    } finally {
      setBusy(null);
    }
  }

  async function act(connector: RuntimeConnector, what: "test" | "on" | "off" | "disconnect") {
    setBusy(connector.id);
    try {
      if (what === "test") {
        const tools = await runtime.testConnector(connector.id);
        notify(t("{name} 连接正常，有 {count} 个工具", { name: connector.name, count: tools.length }));
      } else if (what === "disconnect") {
        await runtime.disconnectConnector(connector.id);
        notify(
          connector.via === "gh"
            ? t("已断开 {name}。gh 里的登录还在，要退出就运行 gh auth logout。", { name: connector.name })
            : connector.via === "browser"
              ? t("已断开 {name}，这台电脑上的登录已删除，也通知了 {name} 作废它。", { name: connector.name })
              : t("已断开 {name} 并删除这台电脑上的密钥。密钥在 {name} 那边仍然有效，不用了就去那里撤销。", { name: connector.name }),
        );
      } else {
        await runtime.enableConnector(connector.id, what === "on");
        notify(what === "on" ? t("{name} 已打开", { name: connector.name }) : t("{name} 已关闭，智能体暂时用不到它", { name: connector.name }));
      }
      await load();
    } catch (failure) {
      notify(t("没有做成：{error}", { error: message(failure) }));
    } finally {
      setBusy(null);
    }
  }

  function form(connector: RuntimeConnector | null) {
    const words = connector ? text(connector) : null;
    if (connector && !withKey) {
      return (
        <li className="connector-form" key={`form-${connector.id}`}>
          {connector.signIn === "gh" ? (
            <GithubSignIn
              runtime={runtime}
              current={connector.via === "gh" ? connector.account : null}
              onDone={(tools) => void signedIn(connector.name, tools)}
              onOpenTerminal={onOpenTerminal}
            />
          ) : (
            <>
              <BrowserSignIn
                runtime={runtime}
                name={connector.name}
                change={{ id: connector.id }}
                onDone={(tools) => void signedIn(connector.name, tools)}
              />
              <p className="proxy-hint">{t("登录只存在这台电脑的凭据库里，不经过我们的服务器，也不给智能体。")}</p>
            </>
          )}
          <div className="proxy-footer">
            {connector.custom ? (
              <span />
            ) : (
              <button type="button" className="link-button" onClick={() => setWithKey(true)}>
                {t("改用密钥")}
              </button>
            )}
            <span className="connector-actions">
              <button type="button" onClick={() => setOpen(null)}>
                {t("关闭")}
              </button>
            </span>
          </div>
        </li>
      );
    }
    const signIn = connector ? connector.signIn : "browser";
    const ready = connector
      ? (secret.trim() !== "" || connector.connected) && connector.fields.every((f) => (fields[f.key] ?? "").trim() !== "")
      : customName.trim() !== "" && customUrl.trim() !== "";
    return (
      <li className="connector-form" key={`form-${connector?.id ?? "custom"}`}>
        <div className="proxy-fields">
          {connector ? (
            connector.fields.map((field) => (
              <label key={field.key}>
                <strong>{words!.field(field.key, field.label)}</strong>
                <input
                  value={fields[field.key] ?? ""}
                  placeholder={field.placeholder}
                  onChange={(event) => setFields({ ...fields, [field.key]: event.target.value })}
                />
              </label>
            ))
          ) : (
            <>
              <label>
                <strong>{t("名称")}</strong>
                <input value={customName} placeholder={t("例如 公司知识库")} onChange={(event) => setCustomName(event.target.value)} />
              </label>
              <label>
                <strong>{t("MCP 服务地址")}</strong>
                <input value={customUrl} placeholder="https://example.com/mcp" onChange={(event) => setCustomUrl(event.target.value)} />
              </label>
            </>
          )}
          <label>
            <strong>{connector ? words!.secret : t("密钥（可选）")}</strong>
            <input
              type="password"
              autoComplete="off"
              value={secret}
              placeholder={connector?.connected ? t("留空就沿用已保存的密钥") : ""}
              onChange={(event) => setSecret(event.target.value)}
            />
          </label>
        </div>
        {connector && (words!.help || connector.secretUrl) && (
          <p className="proxy-note">
            <KeyRound size={14} aria-hidden="true" />
            <span>
              {words!.help}{" "}
              {connector.secretUrl && (
                <a href={connector.secretUrl} target="_blank" rel="noreferrer">
                  {t("去 {name} 创建", { name: connector.name })} <ExternalLink size={12} aria-hidden="true" />
                </a>
              )}
            </span>
          </p>
        )}
        {connector?.needs && (
          <p className="proxy-note">
            {t("它在这台电脑上通过 {program} 运行，第一次连接会下载它的程序，可能要一两分钟。", { program: connector.needs })}
          </p>
        )}
        {!connector && (
          <p className="proxy-note">{t("自定义服务的每个工具都会先问你，你可以在批准时选“以后都允许”。")}</p>
        )}
        {problem && <p className="proxy-problem">{problem}</p>}
        {connector ? (
          signIn && (
            <button type="button" className="link-button" disabled={busy !== null} onClick={() => setWithKey(false)}>
              {signIn === "gh" ? t("改用 GitHub 账号登录") : t("改为在浏览器里登录")}
            </button>
          )
        ) : (
          <>
            <p className="proxy-note">{t("服务要登录的话，填好名称和地址，在浏览器里登录就行，不用密钥。")}</p>
            <BrowserSignIn
              runtime={runtime}
              name={customName.trim()}
              change={{ id: "custom", name: customName.trim(), url: customUrl.trim() }}
              disabled={busy !== null || !ready}
              primary={false}
              onDone={(tools) => void signedIn(customName.trim(), tools)}
            />
          </>
        )}
        <div className="proxy-footer">
          <span className="proxy-hint">{t("先测试连接，能列出工具才会保存。密钥存在系统凭据库，不给智能体。")}</span>
          <span className="connector-actions">
            <button type="button" onClick={() => setOpen(null)} disabled={busy !== null}>
              {t("取消")}
            </button>
            <button type="button" className="primary" disabled={!ready || busy !== null} onClick={() => void connect(connector)}>
              {busy === (connector?.id ?? "custom") ? t("正在测试…") : t("测试并连接")}
            </button>
          </span>
        </div>
      </li>
    );
  }

  return (
    <section className="settings-group clients-group" id="settings-connectors-live" aria-label={t("连接器")}>
      <div className="skills-heading">
        <span>{t("连接器")}</span>
        <h2>{t("让智能体直接用你的在线服务")}</h2>
        <button type="button" onClick={() => void load()} aria-label={t("重新检查")} title={t("重新检查")} disabled={busy !== null}>
          <RefreshCw size={14} aria-hidden="true" />
        </button>
      </div>
      <p className="skills-intro">
        {t("连上以后，智能体用这些服务的接口做事，不用去网页上点。登录和密钥只存在这台电脑上，智能体拿不到。读取直接做；改动服务的操作按“自主程度”等你批准；付款和删除每次都问。")}
      </p>
      {error ? (
        <p className="skills-empty">{t("读不到连接器：{error}", { error })}</p>
      ) : !list ? (
        <p className="skills-empty">{t("正在读取…")}</p>
      ) : (
        <ul className="clients-list">
          {list.flatMap((connector) => {
            const words = text(connector);
            const row = (
              <li key={connector.id}>
                <Link2 size={15} aria-hidden="true" />
                <span>
                  <strong>{connector.name}</strong>
                  <small>
                    <em className={connector.connected && connector.enabled ? "is-on" : ""}>
                      {!connector.connected ? t("未连接") : connector.enabled ? t("已连接") : t("已关闭")}
                    </em>
                    {connector.connected && connector.account && <span>@{connector.account}</span>}
                    <span className="connector-about">{words.about}</span>
                  </small>
                </span>
                {connector.connected ? (
                  <span className="connector-actions">
                    <button type="button" disabled={busy !== null} onClick={() => void act(connector, "test")}>
                      {busy === connector.id ? t("正在测试…") : t("测试")}
                    </button>
                    <button type="button" disabled={busy !== null} onClick={() => void act(connector, connector.enabled ? "off" : "on")}>
                      {connector.enabled ? t("停用") : t("启用")}
                    </button>
                    {(!connector.custom || connector.via === "browser") && (
                      <button type="button" disabled={busy !== null} onClick={() => openForm(connector)}>
                        {connector.via === "key" ? t("换密钥") : connector.via === "gh" ? t("换账号") : t("重新登录")}
                      </button>
                    )}
                    <button
                      type="button"
                      disabled={busy !== null}
                      onClick={() => void act(connector, "disconnect")}
                      aria-label={t("断开")}
                      title={t("断开")}
                    >
                      <Trash2 size={14} aria-hidden="true" />
                    </button>
                  </span>
                ) : (
                  <button type="button" className="primary" disabled={busy !== null} onClick={() => openForm(connector)}>
                    <Check size={14} aria-hidden="true" /> {t("连上")}
                  </button>
                )}
              </li>
            );
            return open === connector.id ? [row, form(connector)] : [row];
          })}
          {open === "custom" ? (
            form(null)
          ) : (
            <li key="add-custom" className="connector-add">
              <Plus size={15} aria-hidden="true" />
              <span>
                <strong>{t("其它服务")}</strong>
                <small>{t("任何提供 MCP 地址的服务，比如公司内部的工具。")}</small>
              </span>
              <button type="button" disabled={busy !== null} onClick={() => openForm(null)}>
                {t("添加")}
              </button>
            </li>
          )}
        </ul>
      )}
    </section>
  );
}
