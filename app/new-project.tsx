"use client";

import { FolderOpen } from "lucide-react";
import { useEffect, useState } from "react";
import { locale, t } from "./i18n";
import { inDesktopApp, pickFolder } from "./lib/core-connection";
import { devErrorText, type DevBoard } from "./lib/dev-work";
import type { RuntimeTaskPort } from "./lib/provider";

export type DevPort = Pick<RuntimeTaskPort, "dev" | "devPost">;

/** 从零开始时能选的几样，全都可以不管。 */
export type NewProjectOptions = { name: string; into: string; github: boolean };
export const plainNewProject: NewProjectOptions = { name: "", into: "", github: false };

/** 从一句话建一个新项目：建好文件夹，先列步骤，等人同意才写代码。 */
export async function startNewProject(
  runtime: DevPort,
  text: string,
  options: NewProjectOptions,
): Promise<{ id: string; warning: string }> {
  const made = await runtime.devPost("project/new", { text, ...options, lang: locale() });
  const refused = typeof made.github_error === "string" ? made.github_error : "";
  return {
    id: String(made.id ?? ""),
    warning: refused ? t("项目建好了，但没能放到 GitHub：{error}", { error: devErrorText(refused) }) : "",
  };
}

/** 项目看板，打开时读一次。 */
export function useDevBoard(runtime: DevPort | undefined, wanted: boolean): DevBoard | null {
  const [board, setBoard] = useState<DevBoard | null>(null);
  useEffect(() => {
    if (!runtime || !wanted) return;
    let alive = true;
    runtime.dev().then(
      (value) => {
        if (alive) setBoard(value);
      },
      () => undefined,
    );
    return () => {
      alive = false;
    };
  }, [runtime, wanted]);
  return board;
}

export function NewProjectFields({
  board,
  value,
  onChange,
  notify,
}: {
  board: Pick<DevBoard, "new_home" | "github_connected"> | null;
  value: NewProjectOptions;
  onChange: (value: NewProjectOptions) => void;
  notify: (message: string) => void;
}) {
  const home = value.into || board?.new_home || "";

  async function choose() {
    try {
      const picked = await pickFolder(value.into);
      if (picked) onChange({ ...value, into: picked });
    } catch (failure) {
      notify(t("没能打开文件夹选择：{error}", { error: devErrorText(failure) }));
    }
  }

  return (
    <div className="new-project-fields">
      <label>
        <span>{t("名字")}</span>
        <input value={value.name} maxLength={80} onChange={(e) => onChange({ ...value, name: e.target.value })} placeholder={t("不填就让它起")} />
      </label>
      <div className="new-project-place">
        <span>{t("位置")}</span>
        <code title={home}>{home}</code>
        {inDesktopApp() ? (
          <button type="button" className="link-button" onClick={() => void choose()}>
            <FolderOpen size={13} aria-hidden="true" />
            {t("换个位置…")}
          </button>
        ) : null}
      </div>
      {board?.github_connected ? (
        <label className="new-project-github">
          <input type="checkbox" checked={value.github} onChange={(e) => onChange({ ...value, github: e.target.checked })} />
          <span>{t("同时放到 GitHub，建成只有你能看的私有仓库")}</span>
        </label>
      ) : null}
      <p>{t("它先列出步骤，你同意了才开始写。不勾 GitHub，代码就只在这台电脑上。")}</p>
    </div>
  );
}
