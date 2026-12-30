"use client";

import { Check, Copy, ExternalLink, FolderOpen, Play, RefreshCw, Rocket } from "lucide-react";
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { locale, t } from "./i18n";
import { inDesktopApp, openLocal, revealPath } from "./lib/core-connection";
import { hasNewer, onlineStage } from "./lib/dev-platform";
import { devErrorText, devNoteText, type DevProject } from "./lib/dev-work";
import type { RuntimeTaskPort } from "./lib/provider";

type Port = Pick<RuntimeTaskPort, "devPost">;
type Act = (what: () => Promise<unknown>, done?: string) => Promise<boolean>;
type Account = { id: string; name: string };

/**
 * 做完以后：给别人用，再听他们怎么说。一次只给一个该点的按钮。
 * 第一次公开一定由人点，点的就是刚才看过的那一版。
 */
export function GoLive({ project, runtime, busy, act }: { project: DevProject; runtime: Port; busy: boolean; act: Act }) {
  const online = project.online ?? null;
  const stage = onlineStage(online);
  const send = (what: string, more: Record<string, unknown> = {}, done?: string) => act(() => runtime.devPost("online", { id: project.id, do: what, ...more }), done);
  const error = online?.error ?? null;
  const wrong = error ? <p className="is-bad" role="alert">{devNoteText(error)}</p> : null;
  // 看过说不是密钥的，照样做。
  const anyway = error?.code === "online_secret";
  const again = (what: "build" | "update") => {
    if (anyway && !window.confirm(t("你看过了，这些不是密钥？公开后谁都看得到。"))) return;
    void send(what, anyway ? { anyway: true } : {});
  };

  switch (stage) {
    case "building":
      return <Box title={t("正在准备给别人用的版本")}>{t("打包、跑一遍测试，再检查里面有没有不该公开的东西。还没有公开，你不用管。")}</Box>;
    case "work":
      return (
        <Box title={t("还差一点才能给别人用，智能体正在改")}>
          {project.has_remote ? t("改好后会开一个草稿 PR，你合并了我就接着准备。") : t("改好会自动放进你的文件夹，再接着准备。公开之前会先问你。")}
          <div className="dev-row">
            <button type="button" className="link-button" disabled={busy} onClick={() => void send("stop")}>
              {t("先不弄了")}
            </button>
          </div>
        </Box>
      );
    case "putting":
      return <Box title={t("正在放到网上")}>{t("一般一两分钟。放好后我会打开看一眼，确认能用。")}</Box>;
    case "removing":
      return <Box title={t("正在下线")}>{t("马上就好。")}</Box>;
    case "server":
      return (
        <Box title={t("这个软件暂时不能一键上线")}>
          {t("它要有一台电脑一直开着才能用：{why}", { why: online?.why ?? "" })}
          <div className="dev-row">
            <button type="button" className="dev-button" disabled={busy} onClick={() => void send("build")}>
              <RefreshCw size={13} aria-hidden="true" />
              {t("改过了，再看一次")}
            </button>
          </div>
        </Box>
      );
    case "package":
      return (
        <Box title={t("安装包做好了")} extra={wrong}>
          {t("在这里：{path}。把里面的文件发给别人就行。没有签名，对方电脑可能会提醒一次。", { path: online?.folder ?? "" })}
          <div className="dev-row">
            {inDesktopApp() ? (
              <button type="button" className="dev-button is-primary" onClick={() => void act(() => revealPath(online?.folder ?? ""))}>
                <FolderOpen size={13} aria-hidden="true" />
                {t("打开文件夹")}
              </button>
            ) : null}
            <button type="button" className="dev-button" disabled={busy} onClick={() => again("build")}>
              <RefreshCw size={13} aria-hidden="true" />
              {online && hasNewer(online) ? t("有新改动，重新打包") : t("重新打包")}
            </button>
          </div>
          <Feedback project={project} runtime={runtime} busy={busy} act={act} />
        </Box>
      );
    case "show":
      return <Show project={project} runtime={runtime} busy={busy} act={act} wrong={wrong} rebuild={() => again("build")} />;
    case "live":
      return <Live project={project} runtime={runtime} busy={busy} act={act} wrong={wrong} update={() => again("update")} send={send} />;
    default:
      return (
        <Box title={t("下一步：让别人也能用")} extra={wrong}>
          {error ? null : t("网页会放到网上，得到一个网址；电脑程序会做成安装包。先准备好给你看，你点头才公开。")}
          <div className="dev-row">
            <button type="button" className="dev-button is-primary" disabled={busy} onClick={() => again("build")}>
              <Rocket size={13} aria-hidden="true" />
              {anyway ? t("看过了，不是密钥，继续") : error ? t("再试一次") : t("开始准备")}
            </button>
          </div>
        </Box>
      );
  }
}

function Box({ title, extra, children }: { title: string; extra?: ReactNode; children: ReactNode }) {
  const [words, ...rest] = Array.isArray(children) ? children : [children];
  return (
    <section className="dev-online" aria-label={title} aria-live="polite">
      <h4>{title}</h4>
      {extra}
      {words ? <p>{words}</p> : null}
      {rest}
    </section>
  );
}

/** 准备好了还没公开：看一眼，登录，起个网址，点公开。 */
function Show({ project, runtime, busy, act, wrong, rebuild }: { project: DevProject; runtime: Port; busy: boolean; act: Act; wrong: ReactNode; rebuild: () => void }) {
  const online = project.online;
  const [who, setWho] = useState<{ accounts: Account[]; name: string } | null>(null);
  const [need, setNeed] = useState<{ code: string; words: string } | null>(null);
  const [name, setName] = useState<string | null>(null);
  const [page, setPage] = useState<string | null>(null);
  const [starting, setStarting] = useState(false);
  const here = useRef(true);

  const look = useCallback(async () => {
    try {
      const got = (await runtime.devPost("online", { id: project.id, do: "who" })) as { accounts: Account[]; name: string };
      if (!here.current) return;
      setWho(got);
      setNeed(null);
    } catch (failure) {
      const raw = failure instanceof Error ? failure.message : String(failure);
      if (here.current) setNeed({ code: /note:([a-z_]+):/.exec(raw)?.[1] ?? "", words: devErrorText(failure) });
    }
  }, [project.id, runtime]);

  useEffect(() => {
    here.current = true;
    const first = window.setTimeout(() => void look(), 0);
    return () => {
      here.current = false;
      window.clearTimeout(first);
    };
  }, [look]);

  async function signIn() {
    setStarting(true);
    try {
      const { url } = (await runtime.devPost("online", { id: project.id, do: "sign_in" })) as { url: string };
      if (!here.current) return;
      setPage(url);
      window.open(url, "_blank", "noopener");
      for (let going = true; going && here.current; ) {
        await new Promise((next) => window.setTimeout(next, 2000));
        going = ((await runtime.devPost("online", { id: project.id, do: "signing" })) as { going: boolean }).going;
      }
      if (here.current) await look();
    } catch (failure) {
      if (here.current) setNeed({ code: "online_sign_in", words: devErrorText(failure) });
    } finally {
      if (here.current) {
        setPage(null);
        setStarting(false);
      }
    }
  }

  const see = () =>
    act(async () => {
      const { url } = (await runtime.devPost("online", { id: project.id, do: "see" })) as { url: string };
      await openLocal(url);
    });
  const address = name ?? who?.name ?? "";
  const pick = who && who.accounts.length > 1 && !who.accounts.some((a) => a.id === online?.account);

  return (
    <Box title={t("准备好了，还没有公开")} extra={wrong}>
      {who ? t("点「公开」之后，知道网址的人都能打开。随时可以下线。") : t("先看一眼别人会看到的样子。")}
      <div className="dev-row">
        <button type="button" className="dev-button" disabled={busy} onClick={() => void see()}>
          <Play size={13} aria-hidden="true" />
          {t("看看别人会看到的样子")}
        </button>
        <button type="button" className="dev-button" disabled={busy} onClick={rebuild}>
          <RefreshCw size={13} aria-hidden="true" />
          {t("重新准备")}
        </button>
      </div>
      {!who && !need ? <p role="status">{t("正在看 Cloudflare 登录了没有，第一次要准备一两分钟…")}</p> : null}
      {need?.code === "online_sign_in" ? (
        <>
          <p>{t("网站放在你自己的 Cloudflare 账号里，免费，不经过我们。没有账号的，在打开的页面上可以注册。登录信息由 Cloudflare 的工具保存在这台电脑上。")}</p>
          <div className="dev-row">
            <button type="button" className="dev-button is-primary" disabled={starting} onClick={() => void signIn()}>
              <ExternalLink size={13} aria-hidden="true" />
              {page ? t("等你在浏览器里点同意…") : starting ? t("正在打开…") : t("登录 Cloudflare")}
            </button>
            {page ? (
              <a href={page} target="_blank" rel="noreferrer">
                {t("没弹出来？点这里")}
              </a>
            ) : null}
          </div>
        </>
      ) : need ? (
        <>
          <p className="is-bad">{need.words}</p>
          <div className="dev-row">
            {need.code === "online_node" ? (
              <a className="dev-button is-primary" href="https://nodejs.org" target="_blank" rel="noreferrer">
                <ExternalLink size={13} aria-hidden="true" />
                {t("去下载 Node.js")}
              </a>
            ) : null}
            <button
              type="button"
              className="dev-button"
              onClick={() => {
                setNeed(null);
                void look();
              }}
            >
              <RefreshCw size={13} aria-hidden="true" />
              {t("再看一次")}
            </button>
          </div>
        </>
      ) : null}
      {who && pick ? (
        <label className="dev-online-name">
          {t("放到哪个 Cloudflare 账号")}
          <select value="" disabled={busy} onChange={(e) => void act(() => runtime.devPost("online", { id: project.id, do: "account", account: e.target.value }))}>
            <option value="">{t("请选择")}</option>
            {who.accounts.map((a) => (
              <option key={a.id} value={a.id}>
                {a.name}
              </option>
            ))}
          </select>
        </label>
      ) : who ? (
        <form
          className="dev-row"
          onSubmit={(event) => {
            event.preventDefault();
            void act(() => runtime.devPost("online", { id: project.id, do: "put", commit: online?.next?.commit ?? "", name: address }));
          }}
        >
          {online?.name ? null : (
            <label className="dev-online-name">
              {t("网址")}
              <input value={address} onChange={(e) => setName(e.target.value.toLowerCase())} pattern="[a-z0-9]([a-z0-9\-]{0,56}[a-z0-9])?" required spellCheck={false} />
              <span>.pages.dev</span>
            </label>
          )}
          <button type="submit" className="dev-button is-primary" disabled={busy || (!online?.name && !address)}>
            <Rocket size={13} aria-hidden="true" />
            {t("公开")}
          </button>
        </form>
      ) : null}
    </Box>
  );
}

function Live({
  project,
  runtime,
  busy,
  act,
  wrong,
  update,
  send,
}: {
  project: DevProject;
  runtime: Port;
  busy: boolean;
  act: Act;
  wrong: ReactNode;
  update: () => void;
  send: (what: string, more?: Record<string, unknown>, done?: string) => Promise<boolean>;
}) {
  const online = project.online;
  if (!online?.live) return null;
  const down = online.up === false;
  const newer = hasNewer(online) || Boolean(online.next);
  const at = new Date(online.live.at).toLocaleString(locale(), { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" });
  const secret = online.error?.code === "online_secret";
  return (
    <Box title={down ? t("网站现在打不开") : t("别人可以用这个网址打开")} extra={wrong}>
      {down
        ? t("连着几次都没打开，我会接着看。要是你自己能打开，就不用管。")
        : online.up
          ? t("{time} 放上去的，我每半小时看一次它还能不能打开。", { time: at })
          : t("{time} 放上去的。新网址要等几分钟才能在各地打开。", { time: at })}
      <a className="dev-online-address" href={online.url} target="_blank" rel="noreferrer">
        {online.url}
      </a>
      {newer ? <p>{online.auto && !online.error ? t("你的文件夹里有新改动，马上自动更新。") : t("你的文件夹里有新改动，别人看到的还是旧的。")}</p> : null}
      <div className="dev-row">
        {newer && (!online.auto || online.error) ? (
          <button type="button" className="dev-button is-primary" disabled={busy} onClick={update}>
            <Rocket size={13} aria-hidden="true" />
            {secret ? t("看过了，不是密钥，继续") : t("更新网站")}
          </button>
        ) : null}
        <button type="button" className="dev-button" onClick={() => void act(() => navigator.clipboard.writeText(online.url), t("已复制"))}>
          <Copy size={13} aria-hidden="true" />
          {t("复制网址")}
        </button>
      </div>
      <label className="dev-online-auto">
        <input type="checkbox" checked={online.auto} disabled={busy} onChange={(e) => void send("auto", { on: e.target.checked }, e.target.checked ? t("以后改好了会自动更新网站") : t("以后更新由你来点"))} />
        <span>{t("以后改好了自动更新网站：测试通过才更新，更新后打不开就换回上一版")}</span>
      </label>
      <Feedback project={project} runtime={runtime} busy={busy} act={act} />
      <details>
        <summary>{t("换回上一版、下线")}</summary>
        <div className="dev-row">
          {online.before ? (
            <button
              type="button"
              className="dev-button"
              disabled={busy}
              onClick={() => {
                if (window.confirm(t("把网站换回上一版？你文件夹里的东西不变。"))) void send("back");
              }}
            >
              {t("换回上一版")}
            </button>
          ) : null}
          <button
            type="button"
            className="dev-button"
            disabled={busy}
            onClick={() => {
              if (window.confirm(t("把 {url} 下线？别人就打不开了。你文件夹里的东西不变。", { url: online.url }))) void send("down", { confirm: online.name });
            }}
          >
            {t("下线")}
          </button>
        </div>
      </details>
    </Box>
  );
}

/** 别人说了什么，原样粘贴进来；整理好的在下面等人挑。 */
function Feedback({ project, runtime, busy, act }: { project: DevProject; runtime: Port; busy: boolean; act: Act }) {
  const [text, setText] = useState("");
  const sorting = project.unread > 0;
  return (
    <form
      className="dev-item-body"
      onSubmit={async (event) => {
        event.preventDefault();
        if (await act(() => runtime.devPost("paste", { project: project.id, text }), t("收到了，正在整理"))) setText("");
      }}
    >
      <label>
        {t("用的人说了什么？把聊天直接粘贴进来，我整理成一条条，你挑要改的。")}
        <textarea rows={2} value={text} onChange={(e) => setText(e.target.value)} />
      </label>
      <div className="dev-row">
        <button type="submit" className="dev-button" disabled={busy || !text.trim()}>
          <Check size={13} aria-hidden="true" />
          {t("交给它整理")}
        </button>
        {sorting ? <span role="status">{t("还在整理，整理好的会出现在下面。")}</span> : null}
      </div>
    </form>
  );
}
