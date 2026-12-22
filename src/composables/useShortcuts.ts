import { onMounted, onUnmounted } from "vue";
import {
  activeCenterTab, activeDiffTab, baseNameOf, closeDiffTab, expandUntrackedDirectory, openConflictTab, openDiffTab,
  openPushPreview, openUpdateFfPreview, state, stepDiffFile, toggleAmend,
} from "../stores/appStore";
import { wasOverlayJustDismissed } from "../utils/overlayGuard";

export interface ShortcutDefinition {
  id: string;
  label: string;
  defaultWin: string;
  defaultMac: string;
}

export const SHORTCUT_DEFINITIONS: ShortcutDefinition[] = [
  { id: "focusCommit", label: "打开提交说明框", defaultWin: "Ctrl+K", defaultMac: "Meta+K" },
  { id: "updateFf", label: "拉取更新", defaultWin: "Ctrl+T", defaultMac: "Meta+T" },
  { id: "pushPreview", label: "推送预览", defaultWin: "Ctrl+Shift+K", defaultMac: "Meta+Shift+K" },
  { id: "openDiff", label: "打开差异", defaultWin: "Ctrl+D", defaultMac: "Meta+D" },
  { id: "search", label: "搜索（日志 / 差异）", defaultWin: "Ctrl+F", defaultMac: "Meta+F" },
  { id: "goToRef", label: "定位提交 / 分支", defaultWin: "Ctrl+G", defaultMac: "Meta+G" },
  { id: "prevDiffFile", label: "上一个变更文件", defaultWin: "Alt+Shift+ArrowLeft", defaultMac: "Ctrl+Shift+ArrowLeft" },
  { id: "nextDiffFile", label: "下一个变更文件", defaultWin: "Alt+Shift+ArrowRight", defaultMac: "Ctrl+Shift+ArrowRight" },
  { id: "focusCommitPanel", label: "聚焦提交工具栏", defaultWin: "Alt+0", defaultMac: "Alt+0" },
  { id: "toggleAmend", label: "切换修改上次提交 (Amend)", defaultWin: "Alt+M", defaultMac: "Alt+M" },
];

export function formatCombo(event: KeyboardEvent): string {
  const parts: string[] = [];
  if (event.ctrlKey) parts.push("Ctrl");
  if (event.metaKey) parts.push("Meta");
  if (event.altKey) parts.push("Alt");
  if (event.shiftKey) parts.push("Shift");
  let key = event.key;
  if (key.length === 1) key = key.toUpperCase();
  if (!["Control", "Meta", "Alt", "Shift"].includes(key)) parts.push(key);
  return parts.join("+");
}

function getBinding(id: string): string {
  const override = state.settings.keybindings?.[id];
  if (override) return override;
  const def = SHORTCUT_DEFINITIONS.find((d) => d.id === id);
  if (!def) return "";
  const isMac = typeof navigator !== "undefined" && navigator.platform.toLowerCase().includes("mac");
  return isMac ? def.defaultMac : def.defaultWin;
}

const ACTIONS: Record<string, () => void> = {
  pushPreview: () => void openPushPreview(),
  focusCommit: () => { state.leftPaneOpen = true; state.triggerFocusMessageTick += 1; },
  focusCommitPanel: () => { state.leftPaneOpen = true; state.triggerFocusMessageTick += 1; },
  updateFf: () => void openUpdateFfPreview(),
  openDiff: () => {
    const path = state.selectedChangePath;
    if (!path) return;
    const entries = [...(state.status?.entries ?? []), ...Object.values(state.expandedUntrackedDirs).flat()];
    const entry = entries.find((e) => e.path === path);
    if (entry?.isConflict) {
      void openConflictTab(entry.path);
      return;
    }
    if (entry?.isUntracked && entry.path.endsWith("/")) {
      void expandUntrackedDirectory(entry.path);
      return;
    }
    const kind = entry?.isUntracked
      ? "untracked"
      : state.selectedChangeSection === "staged"
        ? "indexVsHead"
        : state.selectedChangeSection === "unstaged"
          ? "worktreeVsIndex"
          : "worktreeVsHead";
    void openDiffTab(baseNameOf(path), { kind, path }, "changes");
  },
  search: () => {
    if (activeDiffTab.value) state.triggerDiffSearchTick += 1;
    else state.triggerFocusSearchTick += 1;
  },
  goToRef: () => { state.triggerGoToRefTick += 1; },
  prevDiffFile: () => void stepDiffFile(-1),
  nextDiffFile: () => void stepDiffFile(1),
  toggleAmend: () => void toggleAmend(!state.amendMode),
};

export function useShortcuts() {
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.isComposing || event.keyCode === 229) return;
    if (event.key === "Escape") {
      if (
        event.defaultPrevented ||
        wasOverlayJustDismissed() ||
        (typeof document !== "undefined" &&
          Boolean(document.querySelector('[data-reka-popper-content-wrapper], [role="dialog"][data-state="open"], [role="menu"][data-state="open"]')))
      ) {
        return;
      }
      if (state.modal.kind !== "none") {
        event.preventDefault();
        state.modal = { kind: "none" };
      } else if (activeCenterTab.value) {
        event.preventDefault();
        closeDiffTab(activeCenterTab.value.id);
      } else if (state.bannerError || state.bannerNotice) {
        state.bannerError = null;
        state.bannerNotice = null;
      }
      return;
    }

    // Never fire workspace shortcuts while a modal dialog is open.
    if (state.modal.kind !== "none") return;
    const target = event.target as HTMLElement | null;
    const inEditable = Boolean(target && (target.tagName === "TEXTAREA" || target.tagName === "INPUT" || target.isContentEditable));
    if (inEditable && !(event.ctrlKey || event.metaKey)) return;

    const combo = formatCombo(event).toLowerCase();
    for (const def of SHORTCUT_DEFINITIONS) {
      if (getBinding(def.id).toLowerCase() === combo) {
        event.preventDefault();
        ACTIONS[def.id]?.();
        return;
      }
    }
  };

  onMounted(() => window.addEventListener("keydown", onKeyDown));
  onUnmounted(() => window.removeEventListener("keydown", onKeyDown));
}
