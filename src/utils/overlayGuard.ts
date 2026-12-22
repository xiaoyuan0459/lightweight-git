let lastDismissedAt = 0;

export function markOverlayDismissed(now = Date.now()): void {
  lastDismissedAt = now;
}

export function wasOverlayJustDismissed(now = Date.now(), windowMs = 60): boolean {
  return lastDismissedAt > 0 && now >= lastDismissedAt && now - lastDismissedAt <= windowMs;
}

const NON_TEXT_INPUT_TYPES = new Set([
  "checkbox",
  "radio",
  "button",
  "submit",
  "reset",
  "range",
  "color",
  "file",
  "image",
  "hidden",
]);

/** Allows native WebView copy/paste menu only on text-editing controls or non-empty text selections. */
export function shouldAllowNativeContextMenu(event: {
  defaultPrevented?: boolean;
  target?: EventTarget | null;
}): boolean {
  if (event.defaultPrevented) return false;
  const el = event.target as HTMLElement | null;
  if (el && typeof el.closest === "function") {
    const editable = el.closest("input, textarea, [contenteditable]");
    if (editable) {
      if (editable.tagName === "INPUT") {
        const type = ((editable as HTMLInputElement).type || "text").toLowerCase();
        if (!NON_TEXT_INPUT_TYPES.has(type)) return true;
      } else {
        const ce = editable.getAttribute("contenteditable");
        if (editable.tagName === "TEXTAREA" || ce === "" || ce === "true") return true;
      }
    }
  }
  const sel = typeof window !== "undefined" ? window.getSelection?.() : null;
  return Boolean(sel && sel.toString().trim().length > 0);
}
