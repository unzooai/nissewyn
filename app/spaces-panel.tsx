"use client";

import { Archive, ArchiveRestore, FolderOpen, Pencil, ShieldAlert, ShieldCheck, Trash2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { t } from "./i18n";
import { explainRuntime, type RuntimeMore, type Space } from "./lib/runtime-more";

type Draft = Pick<Space, "id" | "name" | "folder" | "browser_profile" | "archived">;
const empty: Draft = { id: "", name: "", folder: "", browser_profile: "", archived: false };

/** 设置 › 工作区：把工作和私事分开，各有各的文件夹、浏览器身份和记忆。 */
export function SpacesPanel({
  more,
  profiles,
  notify,
}: {
  more: RuntimeMore;
  /** Unzoo 浏览器里的身份。 */
  profiles: () => Promise<{ id: string; name: string }[]>;
  notify: (message: string) => void;
}) {
  const [spaces, setSpaces] = useState<Space[] | null>(null);
  const [identities, setIdentities] = useState<{ id: string; name: string }[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [deleting, setDeleting] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      setSpaces(await more.spaces());
      setError(null);
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    }
  }, [more]);
  useEffect(() => {
    const first = window.setTimeout(() => {
      void load();
      profiles().then(setIdentities, () => undefined);
    }, 0);
    return () => window.clearTimeout(first);
    // profiles 每次渲染都是新的，只读一次。
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [load]);

  async function act(what: () => Promise<Space[]>, message: string): Promise<boolean> {
    setBusy(true);
    try {
      setSpaces(await what());
      notify(message);
      return true;
    } catch (failure) {
      notify(t("没有做成：{error}", { error: explainRuntime(failure instanceof Error ? failure.message : String(failure)) }));
      return false;
    } finally {
      setBusy(false);
    }
  }
  const save = (space: Draft, trust: boolean, message: string) =>
    act(async () => (await more.saveSpace(space, trust)).spaces, message);

  return (
    <section className="settings-group clients-group" id="settings-spaces" aria-label={t("工作区")}>
      <div className="skills-heading">
        <span>{t("工作区")}</span>
        <h2>{t("把工作和私事分开")}</h2>
        <button type="button" onClick={() => setDraft(empty)}>
          {t("新建")}
        </button>
      </div>
      <p className="skills-intro">
        {t("每个工作区有自己的文件夹、浏览器身份（也就是自己的登录账号）和记忆，互相看不到。新任务可以选放在哪个工作区；不选就照“智能体”里的设置。")}
      </p>
      {error ? (
        <p className="skills-empty">{t("读不到工作区：{error}", { error })}</p>
      ) : !spaces ? (
        <p className="skills-empty">{t("正在读取…")}</p>
      ) : (
        <ul className="clients-list spaces-list">
          {spaces.map((space) => (
            <li key={space.id} className={space.archived ? "is-archived" : ""}>
              {space.trusted ? <ShieldCheck size={15} aria-hidden="true" /> : <ShieldAlert size={15} aria-hidden="true" />}
              <span>
                <strong>
                  {space.name}
                  {space.archived ? t("（已归档）") : ""}
                </strong>
                <small>
                  {space.folder || t("每个任务用自己的文件夹")}
                  {" · "}
                  {t("{tasks} 个任务，{memories} 条记忆", { tasks: space.tasks, memories: space.memories })}
                </small>
                {!space.trusted && (
                  <small className="spaces-trust">
                    {space.brings.length
                      ? t("这个文件夹还没有信任，智能体不会在里面工作。里面有会影响智能体的东西：{names}。", { names: space.brings.join(", ") })
                      : t("这个文件夹还没有信任，智能体不会在里面工作。确认是你自己的或来源可靠的再信任。")}
                    <button type="button" disabled={busy} onClick={() => void save(space, true, t("已信任这个文件夹"))}>
                      {t("信任这个文件夹")}
                    </button>
                  </small>
                )}
                {deleting === space.id && (
                  <small className="spaces-trust">
                    {t("删除后：{memories} 条记忆一起删掉；{tasks} 个任务、文件夹里的文件和浏览器里的登录都留着。", {
                      memories: space.memories,
                      tasks: space.tasks,
                    })}
                    <button
                      type="button"
                      className="danger"
                      disabled={busy}
                      onClick={() => {
                        setDeleting(null);
                        void act(() => more.deleteSpace(space.id), t("已删除工作区“{name}”", { name: space.name }));
                      }}
                    >
                      {t("确定删除")}
                    </button>
                    <button type="button" onClick={() => setDeleting(null)}>
                      {t("取消")}
                    </button>
                  </small>
                )}
              </span>
              <button type="button" disabled={busy} onClick={() => setDraft(space)} aria-label={t("修改")} title={t("修改")}>
                <Pencil size={14} aria-hidden="true" />
              </button>
              <button
                type="button"
                disabled={busy}
                aria-label={space.archived ? t("恢复") : t("归档")}
                title={space.archived ? t("恢复") : t("归档")}
                onClick={() => void save({ ...space, archived: !space.archived }, false, space.archived ? t("已恢复") : t("已归档"))}
              >
                {space.archived ? <ArchiveRestore size={14} aria-hidden="true" /> : <Archive size={14} aria-hidden="true" />}
              </button>
              <button type="button" disabled={busy} onClick={() => setDeleting(space.id)} aria-label={t("删除")} title={t("删除")}>
                <Trash2 size={14} aria-hidden="true" />
              </button>
            </li>
          ))}
        </ul>
      )}
      {draft && (
        <form
          className="memory-form"
          onSubmit={async (event) => {
            event.preventDefault();
            if (await save(draft, false, t("已保存"))) setDraft(null);
          }}
        >
          <div>
            <input
              value={draft.name}
              maxLength={60}
              placeholder={t("名称，比如“工作”")}
              aria-label={t("工作区名称")}
              onChange={(event) => setDraft({ ...draft, name: event.target.value })}
            />
            <span className="agent-run-input">
              <FolderOpen size={14} aria-hidden="true" />
              <input
                value={draft.folder}
                spellCheck={false}
                placeholder={t("文件夹（不填则每个任务一个）")}
                aria-label={t("工作区的文件夹")}
                onChange={(event) => setDraft({ ...draft, folder: event.target.value })}
              />
            </span>
            <select
              aria-label={t("浏览器身份")}
              value={draft.browser_profile}
              onChange={(event) => setDraft({ ...draft, browser_profile: event.target.value })}
            >
              <option value="">{t("浏览器身份：跟“智能体”里一样")}</option>
              {identities.map((profile) => (
                <option key={profile.id} value={profile.id}>
                  {profile.name}
                </option>
              ))}
            </select>
            <button type="submit" disabled={busy || !draft.name.trim()}>
              {t("保存")}
            </button>
            <button type="button" onClick={() => setDraft(null)}>
              {t("取消")}
            </button>
          </div>
        </form>
      )}
    </section>
  );
}
