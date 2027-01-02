"use client";

import { Check, Columns2, Maximize2, Monitor, Palette, PenLine, Smartphone, Sparkles, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { locale, t } from "./i18n";
import { bornFrom, resultText, ideaSize, type DevProduct } from "./lib/dev-platform";
import { devErrorText, type DevItem, type DevProject } from "./lib/dev-work";
import type { RuntimeTaskPort } from "./lib/provider";

type Port = Pick<RuntimeTaskPort, "devPost">;
type Common = { runtime: Port; busy: boolean; act: (what: () => Promise<unknown>, done?: string) => Promise<boolean> };
type Page = { title: string; why: string; html: string };

function day(at: string): string {
  const time = Date.parse(at);
  return Number.isNaN(time) ? "" : new Date(time).toLocaleDateString(locale(), { month: "long", day: "numeric" });
}

// ---- 设计稿 ----------------------------------------------------------------

/** 一张页面，按真实宽度画好再缩到放得下。里面的东西不能运行，也连不到外面。 */
function Preview({ title, width, html, src, tall = 0.625 }: { title: string; width: number; html?: string; src?: string; tall?: number }) {
  const box = useRef<HTMLDivElement>(null);
  const [room, setRoom] = useState(0);
  useEffect(() => {
    const at = box.current;
    if (!at) return;
    const watch = new ResizeObserver(() => setRoom(at.clientWidth));
    watch.observe(at);
    return () => watch.disconnect();
  }, []);
  const scale = room ? Math.min(1, room / width) : 0;
  const height = Math.round(width * tall);
  return (
    <div className="dev-look-frame" ref={box} style={{ height: scale ? Math.round(height * scale) : 240 }}>
      {scale ? (
        <iframe
          title={title}
          // 项目自己的网页在另一个端口上，和这里不同源，碰不到控制台。
          sandbox={src ? "allow-scripts allow-same-origin" : ""}
          srcDoc={html}
          src={src}
          referrerPolicy="no-referrer"
          style={{ width, height, transform: `scale(${scale})`, marginLeft: Math.max(0, (room - width * scale) / 2) }}
        />
      ) : null}
    </div>
  );
}

/** 盖住整个窗口，看大图。 */
function Large({ title, onClose, children }: { title: string; onClose: () => void; children: ReactNode }) {
  const box = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    box.current?.showModal();
  }, []);
  return (
    <dialog ref={box} className="dev-look-large" aria-label={title} onClose={onClose}>
      <header>
        <strong>{title}</strong>
        <button type="button" className="dev-button" onClick={() => box.current?.close()}>
          <X size={13} aria-hidden="true" />
          {t("关上")}
        </button>
      </header>
      {children}
    </dialog>
  );
}

/** 挑一张设计稿；挑过的，以后还能翻出来看。 */
export function Looks({ item, runtime, busy, act }: Common & { item: DevItem }) {
  const look = item.goal?.look;
  const choosing = look?.state === "choose" && item.status === "held";
  const [pages, setPages] = useState<Page[] | null>(null);
  const [failed, setFailed] = useState("");
  const [at, setAt] = useState(look?.state === "chosen" ? look.chosen : 0);
  const [phone, setPhone] = useState(false);
  const [large, setLarge] = useState(false);
  const [say, setSay] = useState<string | null>(null);
  const stamp = `${item.id}-${look?.state}-${look?.shown.map((s) => s.title).join("|")}`;
  useEffect(() => {
    if (look?.state !== "choose" && look?.state !== "chosen") return;
    let live = true;
    runtime.devPost("looks", { id: item.id }).then(
      (got) => {
        if (live) setPages((got.pages as Page[]) ?? []);
      },
      (failure) => {
        if (live) setFailed(devErrorText(failure));
      },
    );
    return () => {
      live = false;
    };
    // 换了一批才重新取。
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [stamp]);
  if (!look || (look.state !== "choose" && look.state !== "chosen")) return null;
  if (failed) return <p className="dev-item-why is-bad">{failed}</p>;
  if (!pages) return <p className="plugins-hint">{t("正在打开设计稿…")}</p>;
  const page = pages[at] ?? pages[0];
  if (!page) return <p className="plugins-hint">{t("这份设计稿已经不在了")}</p>;
  const logo = look.kind === "logo";
  const width = phone ? 390 : 1200;
  const preview = <Preview title={page.title} width={width} html={page.html} tall={phone ? 1.8 : 0.625} />;
  return (
    <div className="dev-looks">
      <div className="dev-look-tabs" role="tablist" aria-label={t("设计稿")}>
        {pages.map((one, i) => (
          <button key={i} type="button" role="tab" aria-selected={i === at} className={i === at ? "is-active" : ""} onClick={() => setAt(i)}>
            <b>{String.fromCharCode(65 + i)}</b>
            {one.title}
            {look.state === "chosen" && i === look.chosen ? <Check size={13} aria-label={t("选中的")} /> : null}
          </button>
        ))}
      </div>
      {page.why ? <p className="dev-brief">{page.why}</p> : null}
      <div className="dev-row">
        {choosing ? (
          <button
            type="button"
            className="dev-button is-primary"
            disabled={busy}
            onClick={() => void act(() => runtime.devPost("item", { id: item.id, action: "agree", look: at }), t("就照这张做，开始了"))}
          >
            <Check size={13} aria-hidden="true" />
            {t("就用 {name}，开始做", { name: String.fromCharCode(65 + at) })}
          </button>
        ) : null}
        <button type="button" className="dev-button" onClick={() => setLarge(true)}>
          <Maximize2 size={13} aria-hidden="true" />
          {t("放大看")}
        </button>
        {logo ? null : (
          <button type="button" className="dev-button" aria-pressed={phone} onClick={() => setPhone(!phone)}>
            {phone ? <Monitor size={13} aria-hidden="true" /> : <Smartphone size={13} aria-hidden="true" />}
            {phone ? t("看电脑上的样子") : t("看手机上的样子")}
          </button>
        )}
        {choosing && say === null ? (
          <button type="button" className="dev-button" onClick={() => setSay("")}>
            <PenLine size={13} aria-hidden="true" />
            {t("都不太对，重画…")}
          </button>
        ) : null}
      </div>
      {say !== null ? (
        <form
          className="dev-item-body"
          onSubmit={async (event) => {
            event.preventDefault();
            if (await act(() => runtime.devPost("looks/again", { id: item.id, say }), t("重新画了，几分钟后来看"))) setSay(null);
          }}
        >
          <textarea
            autoFocus
            rows={2}
            value={say}
            onChange={(e) => setSay(e.target.value)}
            placeholder={logo ? t("想要什么感觉，比如：更圆润，像一只狐狸") : t("想要什么感觉，比如：颜色暖一点，字大一点，像 B 但更简洁")}
            aria-label={t("想要什么样的")}
          />
          <div className="dev-row">
            <button type="submit" className="dev-button is-primary" disabled={busy}>
              {t("重画")}
            </button>
            <button type="button" className="dev-button" onClick={() => setSay(null)}>
              {t("取消")}
            </button>
          </div>
        </form>
      ) : null}
      {choosing ? <p className="plugins-hint">{t("这是示意图，里面的内容是举例，按钮点不动。选中之后才开始写代码。")}</p> : null}
      {preview}
      {large ? (
        <Large title={page.title} onClose={() => setLarge(false)}>
          <iframe title={page.title} sandbox="" srcDoc={page.html} referrerPolicy="no-referrer" style={phone ? { maxWidth: 390 } : undefined} />
        </Large>
      ) : null}
    </div>
  );
}

/** 随时可以要求重新设计界面或者 logo：先画，挑中了才改。 */
export function AskLook({ project, runtime, busy, act }: Common & { project: DevProject }) {
  const [kind, setKind] = useState<"ui" | "logo" | null>(null);
  const [say, setSay] = useState("");
  if (!kind) {
    return (
      <div className="dev-row">
        <button type="button" className="dev-button" onClick={() => setKind("ui")}>
          <Palette size={13} aria-hidden="true" />
          {t("重新设计界面…")}
        </button>
        <button type="button" className="dev-button" onClick={() => setKind("logo")}>
          <Sparkles size={13} aria-hidden="true" />
          {t("重新设计 logo…")}
        </button>
      </div>
    );
  }
  return (
    <form
      className="dev-item-body"
      onSubmit={async (event) => {
        event.preventDefault();
        if (await act(() => runtime.devPost("looks/ask", { id: project.id, kind, say }), t("开始画了，几分钟后来挑"))) {
          setKind(null);
          setSay("");
        }
      }}
    >
      <strong>{kind === "ui" ? t("重新设计界面") : t("重新设计 logo")}</strong>
      <textarea
        autoFocus
        rows={2}
        value={say}
        onChange={(e) => setSay(e.target.value)}
        placeholder={kind === "ui" ? t("想要什么感觉？不说也行，比如：清爽一点，重点更突出") : t("想要什么感觉？不说也行，比如：简单，一眼能认出来")}
        aria-label={t("想要什么样的")}
      />
      <div className="dev-row">
        <button type="submit" className="dev-button is-primary" disabled={busy}>
          {t("先画几张给我挑")}
        </button>
        <button type="button" className="dev-button" onClick={() => setKind(null)}>
          {t("取消")}
        </button>
      </div>
      <p className="plugins-hint">{t("先给你看两三张图，你挑中了才动代码。")}</p>
    </form>
  );
}

/** 改前改后并排看。只有直接能打开的网页才行。 */
export function ComparePages({ item, runtime }: { item: DevItem; runtime: Port }) {
  const [got, setGot] = useState<{ before: string | null; after: string } | null>(null);
  const [failed, setFailed] = useState("");
  const [busy, setBusy] = useState(false);
  return (
    <>
      <button
        type="button"
        className="dev-button"
        disabled={busy}
        onClick={async () => {
          if (got) {
            setGot(null);
            return;
          }
          setBusy(true);
          setFailed("");
          try {
            setGot((await runtime.devPost("compare", { id: item.id })) as { before: string | null; after: string });
          } catch (failure) {
            setFailed(/\bnothing_to_open\b/.test(String(failure)) ? t("这个项目的页面要先启动才能看，还不能并排对比。") : devErrorText(failure));
          } finally {
            setBusy(false);
          }
        }}
      >
        <Columns2 size={13} aria-hidden="true" />
        {got ? t("收起对比") : t("改前改后")}
      </button>
      {failed ? <p className="plugins-hint">{failed}</p> : null}
      {got ? (
        <div className="dev-compare">
          {[
            { name: t("改之前"), url: got.before },
            { name: t("改之后"), url: got.after },
          ].map((side) => (
            <figure key={side.name}>
              <figcaption>{side.name}</figcaption>
              {side.url ? <Preview title={side.name} width={1200} src={side.url} tall={0.75} /> : <p className="plugins-hint">{t("以前没有这一页")}</p>}
            </figure>
          ))}
        </div>
      ) : null}
    </>
  );
}

/** 说明里写了色号的，直接看颜色。 */
function Colours({ style }: { style: string }) {
  const all = [...new Set((style.match(/#(?:[0-9a-f]{6}|[0-9a-f]{3})\b/gi) ?? []).map((c) => c.toLowerCase()))].slice(0, 10);
  if (all.length === 0) return null;
  return (
    <div className="dev-colours" role="img" aria-label={t("这套风格的颜色")}>
      {all.map((c) => (
        <i key={c} style={{ background: c }} title={c} />
      ))}
    </div>
  );
}

/** 设计：正在画的、等你挑的、选过的，和现在的风格。 */
export function DesignTab({ project, items, runtime, busy, act }: Common & { project: DevProject; items: DevItem[] }) {
  const { got, post } = useProduct(project, runtime, act);
  const [style, setStyle] = useState<string | null>(null);
  const [seen, setSeen] = useState<string | null>(null);
  const drawn = items.filter((i) => i.goal?.look?.state && i.status !== "dismissed").reverse();
  const now = drawn.filter((i) => i.goal?.look?.state !== "chosen" && i.status === "held");
  const before = drawn.filter((i) => i.goal?.look?.state === "chosen");
  return (
    <div className="dev-list">
      {now.map((item) => (
        <section key={item.id} className="dev-item">
          <h3>{item.goal?.look?.state === "making" ? t("正在画：{title}", { title: item.title }) : t("等你挑：{title}", { title: item.title })}</h3>
          {item.goal?.look?.state === "making" ? <p className="plugins-hint">{t("要几分钟，画好会提醒你。")}</p> : <Looks item={item} runtime={runtime} busy={busy} act={act} />}
        </section>
      ))}
      <section>
        <h3>{t("界面和 logo")}</h3>
        <p className="plugins-hint">{t("新页面和整体改版，都先画两三张给你挑，挑中了才写代码。")}</p>
        <AskLook project={project} runtime={runtime} busy={busy} act={act} />
      </section>
      <section>
        <h3>{t("现在的风格")}</h3>
        {style !== null ? (
          <form
            className="dev-item-body"
            onSubmit={async (event) => {
              event.preventDefault();
              if (await post({ action: "style", text: style }, t("记住了，以后的页面都照这个来"))) setStyle(null);
            }}
          >
            <textarea autoFocus rows={6} value={style} onChange={(e) => setStyle(e.target.value)} aria-label={t("现在的风格")} />
            <div className="dev-row">
              <button type="submit" className="dev-button is-primary" disabled={busy}>
                {t("保存")}
              </button>
              <button type="button" className="dev-button" onClick={() => setStyle(null)}>
                {t("取消")}
              </button>
            </div>
          </form>
        ) : (
          <>
            {got?.style ? (
              <>
                <Colours style={got.style} />
                <details>
                  <summary>{t("颜色、字体、间距的说明")}</summary>
                  <p className="dev-brief">{got.style}</p>
                </details>
              </>
            ) : (
              <p className="plugins-hint">{t("还没选过。选中一张设计稿以后，它的颜色、字体和间距会记在这里，以后的页面都照着来。")}</p>
            )}
            <button type="button" className="link-button" onClick={() => setStyle(got?.style ?? "")}>
              {got?.style ? t("修改") : t("自己写")}
            </button>
          </>
        )}
      </section>
      {before.length > 0 ? (
        <section>
          <h3>{t("选过的设计稿")}</h3>
          {before.map((item) => (
            <article key={item.id} className="dev-item">
              <button type="button" className="dev-item-title" aria-expanded={seen === item.id} onClick={() => setSeen(seen === item.id ? null : item.id)}>
                <strong>{item.title}</strong>
                <span className="dev-item-status">{item.goal?.look?.shown[item.goal.look.chosen]?.title}</span>
              </button>
              {seen === item.id ? <Looks item={item} runtime={runtime} busy={busy} act={act} /> : null}
            </article>
          ))}
        </section>
      ) : null}
    </div>
  );
}

// ---- 规划 ------------------------------------------------------------------

function useProduct(project: DevProject, runtime: Port, act: Common["act"]) {
  const [got, setGot] = useState<DevProduct | null>(null);
  const [failed, setFailed] = useState("");
  const load = useCallback(async () => {
    try {
      setGot((await runtime.devPost("product", { id: project.id })) as unknown as DevProduct);
      setFailed("");
    } catch (failure) {
      setFailed(devErrorText(failure));
    }
  }, [runtime, project.id]);
  useEffect(() => {
    const first = window.setTimeout(() => void load(), 0);
    const timer = window.setInterval(() => {
      if (document.visibilityState === "visible") void load();
    }, 5000);
    return () => {
      window.clearTimeout(first);
      window.clearInterval(timer);
    };
  }, [load]);
  const post = useCallback(
    async (body: Record<string, unknown>, done?: string) => {
      const ok = await act(() => runtime.devPost("product", { id: project.id, ...body }), done);
      await load();
      return ok;
    },
    [act, load, project.id, runtime],
  );
  return { got, failed, post };
}

/** 接下来做什么、为什么、不做什么，和做完以后有没有用。 */
export function ProductTab({ project, runtime, busy, act, onOpenList }: Common & { project: DevProject; onOpenList: () => void }) {
  const { got, failed, post } = useProduct(project, runtime, act);
  const [direction, setDirection] = useState<string | null>(null);
  const [say, setSay] = useState("");
  if (!got) return <p className={failed ? "dev-item-why is-bad" : "plugins-hint"}>{failed || t("正在读…")}</p>;
  const plan = got.plan;
  const asks = got.agreed && plan ? plan.next.filter((i) => i.state === "ask") : [];
  const own = plan?.next.filter((i) => i.state !== "ask" && i.state !== "no") ?? [];
  const waits = Boolean(plan) && !got.agreed;
  const bets = got.bets.filter((bet) => bet.result || bet.status === "done").reverse();
  const editing = direction !== null || waits;
  const weigh = (
    <button type="button" className={`dev-button${plan ? "" : " is-primary"}`} disabled={busy || got.weighing} onClick={() => void post({ action: "weigh" }, t("开始想了，几分钟后好"))}>
      <Sparkles size={13} aria-hidden="true" />
      {got.weighing ? t("正在想…") : plan ? t("现在重新想一遍") : t("帮我想想接下来做什么")}
    </button>
  );
  const ideas = (all: typeof own, yours: boolean) =>
    all.map((idea) => (
      <article key={idea.id} className={`dev-item${yours ? " is-held" : ""}`}>
        <div className="dev-item-head">
          <span className="dev-item-title">
            <span className={`dev-kind${idea.size === "direction" ? " is-urgent" : idea.size === "feature" ? " is-request" : ""}`}>{ideaSize(idea.size)}</span>
            <strong>{idea.title}</strong>
          </span>
          <span className="dev-item-status">{yours ? t("等你点头") : idea.state === "going" ? (idea.status === "done" ? t("做完了") : t("在做")) : got.begins && got.agreed ? t("排着，轮到就做") : t("等你开始")}</span>
        </div>
        <p className="dev-brief">{idea.what}</p>
        <p className="plugins-hint">{idea.why}</p>
        <p className="plugins-hint">
          {t("依据：{from}", { from: bornFrom(idea.from) })}
          {idea.expect ? ` · ${t("怎么看有没有用：{expect}", { expect: idea.expect })}` : ""}
        </p>
        <div className="dev-row">
          {idea.state === "going" ? (
            <button type="button" className="dev-button" onClick={onOpenList}>
              {t("去清单看")}
            </button>
          ) : got.agreed ? (
            <>
              <button type="button" className={`dev-button${yours ? " is-primary" : ""}`} disabled={busy} onClick={() => void post({ action: "yes", idea: idea.id }, t("开始做了"))}>
                {yours ? t("做") : t("现在就做")}
              </button>
              <button type="button" className="dev-button" disabled={busy} onClick={() => void post({ action: "no", idea: idea.id }, t("记住了，以后不再提"))}>
                {t("不做")}
              </button>
              {!yours && own.indexOf(idea) > 0 ? (
                <button type="button" className="dev-button" disabled={busy} onClick={() => void post({ action: "first", idea: idea.id })}>
                  {t("排到最前")}
                </button>
              ) : null}
            </>
          ) : null}
        </div>
      </article>
    ));
  return (
    <div className="dev-list">
      <section>
        <h3>
          {t("接下来做什么")}
          {weigh}
        </h3>
        <p className="plugins-hint">
          {got.begins
            ? t("每周想一遍。方向你定；方向以内的，它一件一件自己做。")
            : got.weekly
              ? t("每周想一遍，列给你看。要做哪件，你来点。")
              : t("现在只在你点的时候想。想让它每周自己想，去设置里改。")}
        </p>
        {got.error && !got.weighing ? <p className="dev-item-why">{t("上次没想成，明天会再试：{detail}", { detail: devErrorText(got.error) })}</p> : null}
        {plan ? (
          <>
            <p className="dev-brief">{plan.summary}</p>
            <p className="plugins-hint">{t("写于 {at}", { at: day(plan.at) })}</p>
          </>
        ) : null}
      </section>

      {plan || got.agreed ? (
        <section className={`dev-item${waits ? " is-held" : ""}`}>
          <h3>{waits ? t("轮到你了：方向对吗？") : t("产品方向")}</h3>
          {waits ? <p className="plugins-hint">{t("给谁用、帮他们做什么、不做什么，这个由你定。可以直接改。你点头之前，它不会照规划开始做新东西。")}</p> : null}
          {editing ? (
            <form
              className="dev-item-body"
              onSubmit={async (event) => {
                event.preventDefault();
                if (await post({ action: "direction", text: direction ?? got.direction }, t("方向定了"))) setDirection(null);
              }}
            >
              <textarea rows={6} value={direction ?? got.direction} onChange={(e) => setDirection(e.target.value)} aria-label={t("产品方向")} />
              <div className="dev-row">
                <button type="submit" className="dev-button is-primary" disabled={busy || !(direction ?? got.direction).trim()}>
                  <Check size={13} aria-hidden="true" />
                  {waits && direction === null ? t("对，就按这个方向") : t("就按我写的")}
                </button>
                {direction !== null ? (
                  <button type="button" className="dev-button" onClick={() => setDirection(null)}>
                    {t("取消")}
                  </button>
                ) : null}
              </div>
            </form>
          ) : (
            <>
              <p className="dev-brief">{got.direction}</p>
              <button type="button" className="link-button" onClick={() => setDirection(got.direction)}>
                {t("修改")}
              </button>
            </>
          )}
        </section>
      ) : null}

      {asks.length > 0 ? (
        <section>
          <h3>{t("要你点头的")}</h3>
          {ideas(asks, true)}
        </section>
      ) : null}
      {own.length > 0 ? (
        <section>
          <h3>{got.begins ? t("它会自己做的") : t("可以做的")}</h3>
          {ideas(own, false)}
        </section>
      ) : null}
      {plan && plan.not.length > 0 ? (
        <details>
          <summary>{t("建议先不做的 {count} 件", { count: plan.not.length })}</summary>
          <ul className="dev-points">
            {plan.not.map((n, i) => (
              <li key={i}>
                <strong>{n.title}</strong>
                <span>{n.why}</span>
              </li>
            ))}
          </ul>
        </details>
      ) : null}
      {bets.length > 0 ? (
        <section>
          <h3>{t("做完以后有没有用")}</h3>
          <ul className="dev-points">
            {bets.slice(0, 10).map((bet) => (
              <li key={bet.item} className={bet.result === "better" ? "is-met" : ""}>
                <strong>
                  {bet.title} · {bet.result ? resultText(bet.result) : t("刚做完，还看不出来")}
                </strong>
                {bet.why ? <span>{bet.why}</span> : null}
              </li>
            ))}
          </ul>
          <p className="plugins-hint">{t("只根据收到的反馈和你告诉它的数字判断，不收集用户的数据。")}</p>
        </section>
      ) : null}
      <section>
        <h3>{t("有话对它说")}</h3>
        <form
          className="dev-item-body"
          onSubmit={async (event) => {
            event.preventDefault();
            if (await post({ action: "say", text: say }, t("记下了，下次会考虑"))) setSay("");
          }}
        >
          <textarea rows={2} value={say} onChange={(e) => setSay(e.target.value)} placeholder={t("想法、数字都行，比如：这周下载 120 次，很多人装完不会用")} aria-label={t("有话对它说")} />
          <div className="dev-row">
            <button type="submit" className="dev-button" disabled={busy || !say.trim()}>
              {t("记下")}
            </button>
          </div>
        </form>
        {got.words.length > 0 ? (
          <ul className="dev-points">
            {[...got.words].reverse().map((w) => (
              <li key={w.at} className="is-met">
                <span>{w.text}</span>
                <button type="button" className="link-button" disabled={busy} onClick={() => void post({ action: "unsay", at: w.at })}>
                  {t("删掉")}
                </button>
              </li>
            ))}
          </ul>
        ) : null}
      </section>
    </div>
  );
}
