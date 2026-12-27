"use client";

import { Bell, Globe, QrCode, RefreshCw, Smartphone } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { dateLocale, t } from "./i18n";
import type { RuntimeAway, RuntimePhone, RuntimeTaskPort } from "./lib/provider";

/**
 * 设置 › 能力 › 手机。
 *
 * 同一个 Wi-Fi（或都装了 Tailscale）的手机扫码配对后，在手机浏览器里看对话、
 * 回答智能体的问题和接手请求、发新任务。连接只在局域网里，不经过任何服务器；
 * 手机开着这个页面时，外部客户端要确认的操作也会等它回答，而不是直接拒绝。
 */
export function PhonePanel({
  runtime,
  notify,
}: {
  runtime: Pick<RuntimeTaskPort, "phone" | "pairPhone" | "unpairPhone" | "setPhoneEnabled" | "away" | "setAway">;
  notify: (message: string) => void;
}) {
  const [data, setData] = useState<RuntimePhone | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [now, setNow] = useState(() => Date.now());

  const load = useCallback(async () => {
    try {
      setData(await runtime.phone());
      setError(null);
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    }
  }, [runtime]);

  useEffect(() => {
    void load();
  }, [load]);

  // 配对码显示期间：每秒走一次倒计时，每 3 秒看一次手机配上了没有。
  const pairing = data?.pairing && data.pairing.expiresAt > now ? data.pairing : undefined;
  useEffect(() => {
    if (!data?.pairing) return;
    const tick = setInterval(() => setNow(Date.now()), 1000);
    const poll = setInterval(() => void load(), 3000);
    return () => {
      clearInterval(tick);
      clearInterval(poll);
    };
  }, [data?.pairing, load]);

  async function act(work: () => Promise<RuntimePhone>, done?: string) {
    setBusy(true);
    try {
      setData(await work());
      setNow(Date.now());
      if (done) notify(done);
    } catch (failure) {
      notify(t("没有做成：{error}", { error: failure instanceof Error ? failure.message : String(failure) }));
    } finally {
      setBusy(false);
    }
  }

  const kindLabel = (kind: string) => (kind === "away" ? t("在哪里都能用，能收通知") : kind === "tailscale" ? t("Tailscale") : t("Wi-Fi / 局域网"));
  const seconds = pairing ? Math.max(0, Math.round((pairing.expiresAt - now) / 1000)) : 0;

  return (
    <section className="settings-group clients-group phone-group" id="settings-phone" aria-label={t("手机")}>
      <div className="skills-heading">
        <span>{t("手机")}</span>
        <h2>{t("在手机上看对话、批准、发任务")}</h2>
        <button type="button" onClick={() => void load()} aria-label={t("重新检查")} title={t("重新检查")} disabled={busy}>
          <RefreshCw size={14} aria-hidden="true" />
        </button>
      </div>
      <p className="skills-intro">
        {t("手机和这台电脑连着同一个 Wi-Fi，或都装了 Tailscale 时，扫码就能配对。手机上能看对话进展、回答智能体的问题和接手请求，也能发新任务。连接只在你的网络里，不经过任何服务器。手机上开着这个页面时，外部客户端要确认的操作也会等你在手机上回答。")}
      </p>

      {error ? (
        <p className="skills-empty">{t("读不到手机连接的状态：{error}", { error })}</p>
      ) : !data ? (
        <p className="skills-empty">{t("正在读取…")}</p>
      ) : (
        <>
          {pairing ? (
            <div className="phone-pairing">
              {pairing.addresses.length === 0 ? (
                <p className="skills-empty">{t("这台电脑现在没有连在局域网里，手机连不上它。")}</p>
              ) : (
                <ul className="phone-codes">
                  {pairing.addresses.map((address) => (
                    <li key={address.ip}>
                      {address.qr && (
                        <img
                          src={`data:image/svg+xml;charset=utf-8,${encodeURIComponent(address.qr)}`}
                          alt={t("配对二维码")}
                          width={168}
                          height={168}
                        />
                      )}
                      <small>{kindLabel(address.kind)}</small>
                      <code>{address.url}</code>
                    </li>
                  ))}
                </ul>
              )}
              <p className="phone-code">
                {t("或在手机上打开上面的地址，输入配对码")} <strong>{pairing.code}</strong>
                <small>{t("{seconds} 秒内有效，只能用一次", { seconds })}</small>
              </p>
            </div>
          ) : (
            <div className="phone-actions">
              <button type="button" className="primary" disabled={busy} onClick={() => void act(() => runtime.pairPhone())}>
                <QrCode size={14} aria-hidden="true" /> {t("配对一台手机")}
              </button>
              {data.enabled && (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => void act(() => runtime.setPhoneEnabled(false), t("已关闭手机连接，配对过的手机暂时连不上"))}
                >
                  {t("关闭手机连接")}
                </button>
              )}
              {!data.enabled && data.devices.length > 0 && (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => void act(() => runtime.setPhoneEnabled(true), t("已打开手机连接"))}
                >
                  {t("打开手机连接")}
                </button>
              )}
            </div>
          )}

          {data.devices.length > 0 && (
            <ul className="clients-list">
              {data.devices.map((device) => (
                <li key={device.id}>
                  <Smartphone size={15} aria-hidden="true" />
                  <span>
                    <strong>{device.name}</strong>
                    <small>
                      {t("上次连接：{when}", { when: formatWhen(device.lastSeen) })}
                      {device.scope === "readonly" ? ` · ${t("只能看")}` : ""}
                      {device.notified ? ` · ${t("会收到通知")}` : ""}
                    </small>
                  </span>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void act(() => runtime.unpairPhone(device.id), t("已取消 {name} 的配对", { name: device.name }))}
                  >
                    {t("取消配对")}
                  </button>
                </li>
              ))}
            </ul>
          )}

          <AwayPart runtime={runtime} notify={notify} changed={() => void load()} />

          <p className="skills-empty">
            {t("第一次配对时，Windows 可能会问是否允许 Nissewyn 访问网络：选“专用网络”并允许，手机才连得上。")}
          </p>
        </>
      )}
    </section>
  );
}

const NO_TAILSCALE = "https://tailscale.com/download";

/** 在外面也能用：让 Tailscale 给手机页面一个 https 地址。通知只在这种地址上能开。 */
function AwayPart({
  runtime,
  notify,
  changed,
}: {
  runtime: Pick<RuntimeTaskPort, "away" | "setAway">;
  notify: (message: string) => void;
  changed: () => void;
}) {
  const [away, setAway] = useState<RuntimeAway | null>(null);
  const [busy, setBusy] = useState(false);
  const look = useCallback(() => runtime.away().then(setAway, () => undefined), [runtime]);
  useEffect(() => {
    const first = setTimeout(() => void look(), 0);
    return () => clearTimeout(first);
  }, [look]);
  if (!away) return null;

  async function set(on: boolean) {
    setBusy(true);
    try {
      const now = await runtime.setAway(on);
      setAway(now);
      if (now.on) notify(t("已打开。配对时扫标着“在哪里都能用”的那个码。"));
      else if (!on) notify(t("已关闭，手机在外面连不上了"));
      changed();
    } catch (failure) {
      notify(explainAway(failure instanceof Error ? failure.message : String(failure)));
    } finally {
      setBusy(false);
    }
  }

  const link = (address: string, label: string) => (
    <a href={address} target="_blank" rel="noreferrer">
      {label}
    </a>
  );

  return (
    <div className="phone-away">
      <h3>
        <Globe size={14} aria-hidden="true" /> {t("在外面也能用，有事手机会响")}
      </h3>
      {away.state === "missing" ? (
        <>
          <p className="skills-intro">
            {t("用 Tailscale 把手机和这台电脑连成一个只有你自己的网络，个人用免费。电脑和手机都装上，登录同一个账号，再回到这里。")}
          </p>
          <div className="phone-actions">
            {link(NO_TAILSCALE, t("打开 Tailscale 下载页"))}
            <button type="button" onClick={() => void look()}>{t("装好了，重新检查")}</button>
          </div>
        </>
      ) : away.state !== "ready" ? (
        <>
          <p className="skills-intro">
            {away.state === "signed_out" ? t("Tailscale 装好了，还没登录。打开它，登录后回到这里。") : t("Tailscale 现在没有连接。打开它，连上后回到这里。")}
          </p>
          <div className="phone-actions">
            <button type="button" onClick={() => void look()}>{t("重新检查")}</button>
          </div>
        </>
      ) : away.on ? (
        <>
          <p className="skills-intro">
            {t("已打开：{url}。只有登录了你 Tailscale 账号的设备打得开。", { url: away.url ?? "" })}{" "}
            {t("重新配对一次，扫标着“在哪里都能用”的码，再在手机页面最下面打开通知。")}
            {away.phones === 0 && ` ${t("你的 Tailscale 网络里还没有手机：手机上也要装 Tailscale 并登录同一个账号。")}`}
          </p>
          <div className="phone-actions">
            <button type="button" disabled={busy} onClick={() => void set(false)}>{t("关闭外面的访问")}</button>
          </div>
        </>
      ) : (
        <>
          <p className="skills-intro">
            {t("Tailscale 已连上。打开后，手机在哪里都能连这台电脑，也能收通知，数据不经过我们的服务器。")}{" "}
            {t("注意：这会为这台电脑申请一张证书，它的名字 {name} 会出现在公开的证书记录里。别人看得到名字，打不开页面。", { name: away.name })}
          </p>
          {away.taken ? (
            <p className="skills-empty">{t("你在 Tailscale 的 19891 端口上放了别的东西。先把它换个端口，再回来打开。")}</p>
          ) : (
            <div className="phone-actions">
              <button type="button" className="primary" disabled={busy} onClick={() => void set(true)}>
                <Bell size={14} aria-hidden="true" /> {busy ? t("正在打开…") : t("打开外面的访问")}
              </button>
              {away.allow_at && link(away.allow_at, t("到 Tailscale 的页面上同意"))}
            </div>
          )}
          {away.allow_at && <p className="skills-empty">{t("你的 Tailscale 还没开这个功能。在它的页面上同意后，回来再按一次“打开外面的访问”。")}</p>}
        </>
      )}
    </div>
  );
}

/** 运行时说的原因 → 给人看的话。 */
function explainAway(raw: string): string {
  if (raw.includes("[no_tailscale]")) return t("这台电脑上没有装 Tailscale");
  if (raw.includes("[tailscale_not_ready]")) return t("Tailscale 没有连接，先打开它并登录");
  if (raw.includes("[port_taken]")) return t("你在 Tailscale 的 19891 端口上放了别的东西。先把它换个端口，再回来打开。");
  const said = raw.split("[tailscale_said]")[1]?.trim();
  return said ? t("Tailscale 没有照做：{said}", { said }) : t("没有做成：{error}", { error: raw });
}

function formatWhen(iso: string): string {
  const at = Date.parse(iso);
  if (Number.isNaN(at)) return iso;
  return new Date(at).toLocaleString(dateLocale(), { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" });
}
