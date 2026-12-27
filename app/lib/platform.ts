/** 是不是在 Mac 上。只在浏览器里问。 */
export function onMac(): boolean {
  return typeof navigator !== "undefined" && /mac/i.test(navigator.platform);
}

/**
 * 页面自己的快捷键按的是哪个键：Mac 用 ⌘，别处用 Ctrl。Mac 上 Ctrl 要留给
 * 终端里的程序（Ctrl+C 是中断，不是复制）。
 */
export function shortcutHeld(event: { ctrlKey: boolean; metaKey: boolean }, mac = onMac()): boolean {
  return mac ? event.metaKey : event.ctrlKey;
}
