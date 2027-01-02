"use client";

import { t } from "./i18n";
import type { WorkAccess, WorkMode } from "./lib/dev-work";

/** 一句话说清选了会怎样。能不能删东西、花钱不归这里管。 */
function modeText(mode: WorkMode): string {
  switch (mode) {
    case "go":
      return t("你说一句，我做到底：列好步骤直接开工，做不对就换个办法或换个智能体。要你授权的事 10 分钟没人答，就当你不同意，绕开接着做。");
    case "step":
      return t("每做完一步停下来，你打开看过，点一下再做下一步。");
    case "usual":
      return t("自己改两次还不行，就停下来问你怎么办。");
  }
}

export function ModePicker({ value, disabled, onChange }: { value: WorkMode; disabled?: boolean; onChange: (mode: WorkMode) => void }) {
  return (
    <div className="work-mode">
      <label>
        <span>{t("工作方式")}</span>
        <select value={value} disabled={disabled} onChange={(e) => onChange(e.target.value as WorkMode)}>
          <option value="go">{t("一直做到好，少打扰我")}</option>
          <option value="step">{t("每做完一步，让我看一眼")}</option>
          <option value="usual">{t("拿不准就停下来问我")}</option>
        </select>
      </label>
      <p>{modeText(value)}</p>
    </div>
  );
}

/** 打开完全权限之前说清楚；设置里和项目里用同一段。 */
export function agreeToFullAccess(): boolean {
  return window.confirm(
    t("打开完全权限？\n\n它会用你这台电脑的账号直接动手，不再问你：删文件、改别处的文件、装东西、上网发请求、推送代码。做错了有些撤不回来。\n\n仍然不做：花钱、读账号和密钥、替你点同意，以及一眼就能看出会清空硬盘或系统的命令。遇到就跳过，写在结果里。"),
  );
}

export function AccessPicker({ value, disabled, onChange }: { value: WorkAccess; disabled?: boolean; onChange: (access: WorkAccess) => void }) {
  return (
    <div className="work-mode">
      <label>
        <span>{t("权限")}</span>
        <select
          value={value}
          disabled={disabled}
          onChange={(e) => {
            const next = e.target.value as WorkAccess;
            if (next !== "full" || agreeToFullAccess()) onChange(next);
          }}
        >
          <option value="">{t("跟着设置里的自主程度")}</option>
          <option value="full">{t("完全权限，什么都不问")}</option>
          <option value="ask">{t("这个项目照常问我")}</option>
        </select>
      </label>
      <p>
        {value === "full"
          ? t("删除、安装、推送都自己做，做完直接放进你的文件夹，在 GitHub 上的由智能体判断合并。花钱和密钥跳过。做别人提的 Issue 时，有风险的操作照常问你。")
          : value === "ask"
            ? t("就算设置里开了完全权限，这个项目有风险的操作也先问你。")
            : t("在「设置 › 智能体 › 自主程度」里统一选。")}
      </p>
    </div>
  );
}
