"use client";

import { t } from "./i18n";
import type { WorkMode } from "./lib/dev-work";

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
