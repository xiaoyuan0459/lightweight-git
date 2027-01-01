type KeyEvent = Pick<KeyboardEvent, "key" | "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey" | "keyCode" | "isComposing" | "getModifierState">;

export function isPlainKey(event: KeyboardEvent): boolean {
  return !event.defaultPrevented && !event.isComposing && event.keyCode !== 229 &&
    !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey;
}

export function formatCombo(event: KeyEvent): string {
  let key = event.key;
  if (event.isComposing || event.keyCode === 229 || event.getModifierState?.("AltGraph") ||
      !key || ["Control", "Meta", "Alt", "Shift", "AltGraph", "Process", "Unidentified", "CapsLock"].includes(key)) return "";

  // Option on macOS can produce a symbol or dead key instead of the shortcut letter.
  if (event.altKey && /^Key[A-Z]$/.test(event.code)) key = event.code.slice(3);
  if ((event.altKey || event.shiftKey) && /^Digit\d$/.test(event.code)) key = event.code.slice(5);
  if (key === "Dead") return "";
  if (key === " ") key = "Space";
  const parts: string[] = [];
  if (event.ctrlKey) parts.push("Ctrl");
  if (event.metaKey) parts.push("Meta");
  if (event.altKey) parts.push("Alt");
  if (event.shiftKey) parts.push("Shift");
  parts.push(key.length === 1 ? key.toUpperCase() : key);
  return parts.join("+");
}

export function canRecordCombo(combo: string): boolean {
  if (/^(?:.*\+)?(?:Escape|Backspace|Delete|Insert|ContextMenu|NumLock|ScrollLock|Pause|PrintScreen)$/i.test(combo)) return false;
  if (/^(Ctrl|Meta)\+(Shift\+)?[ACVXYZ]$/i.test(combo) || /^(Alt\+(Shift\+)?(F4|Tab)|Meta\+Q)$/i.test(combo)) return false;
  return /^(Ctrl|Meta|Alt)\+.+/.test(combo) || /^(Shift\+)?F([1-9]|1\d|2[0-4])$/.test(combo);
}

export function displayCombo(combo: string, mac: boolean): string {
  const keys = combo.replaceAll("ArrowLeft", "←").replaceAll("ArrowRight", "→")
    .replaceAll("ArrowUp", "↑").replaceAll("ArrowDown", "↓");
  return mac ? keys.replace("Meta+", "Cmd+").replace("Alt+", "Option+") : keys.replace("Meta+", "Win+");
}
