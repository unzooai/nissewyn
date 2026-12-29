"use client";

import { FolderOpen } from "lucide-react";
import { useEffect, useState } from "react";
import { locale, t } from "./i18n";
import { inDesktopApp, pickFolder } from "./lib/core-connection";
import { devErrorText, type DevBoard, type WorkAccess, type WorkMode } from "./lib/dev-work";
import type { RuntimeTaskPort } from "./lib/provider";
import { AccessPicker, ModePicker } from "./work-mode";

export type DevPort = Pick<RuntimeTaskPort, "dev" | "devPost">;

/** 从零开始时能选的几样，全都可以不管；位置没动过是 null，放在默认的地方。 */
export type NewProjectOptions = { name: string; into: string | null; github: boolean; mode: WorkMode; access: WorkAccess };
export const plainNewProject: NewProjectOptions = { name: "", into: null, github: false, mode: "go", access: "" };

/** 从一句话建一个新项目：建好文件夹、列步骤；等不等人同意，看工作方式。 */
export async function startNewProject(
  runtime: DevPort,
  text: string,
  options: NewProjectOptions,
): Promise<{ id: string; warning: string }> {
  const made = await runtime.devPost("project/new", { text, ...options, into: options.into ?? "", lang: locale() });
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
  const home = value.into ?? board?.new_home ?? "";

  async function choose() {
    try {
      const picked = await pickFolder(home);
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
        <label>
          <span>{t("放在哪")}</span>
          <input value={home} onChange={(e) => onChange({ ...value, into: e.target.value })} title={home} />
        </label>
        {inDesktopApp() ? (
          <button type="button" className="dev-button" onClick={() => void choose()}>
            <FolderOpen size={14} aria-hidden="true" />
            {t("选择文件夹…")}
          </button>
        ) : null}
      </div>
      <p>{t("会在这里面新建一个文件夹放代码，不动里面已有的东西。")}</p>
      <ModePicker value={value.mode} onChange={(mode) => onChange({ ...value, mode })} />
      <AccessPicker value={value.access} onChange={(access) => onChange({ ...value, access })} />
      {board?.github_connected ? (
        <label className="new-project-github">
          <input type="checkbox" checked={value.github} onChange={(e) => onChange({ ...value, github: e.target.checked })} />
          <span>{t("同时放到 GitHub，建成只有你能看的私有仓库")}</span>
        </label>
      ) : null}
    </div>
  );
}
