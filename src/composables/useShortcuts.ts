import { computed, onMounted, onUnmounted } from "vue";
import { authPrompt } from "../api/authPrompt";
import { vaultPrompt } from "../api/vaultPrompt";
import { activeDiffTab, effectiveCommitMode, setError, state, t } from "../stores/appStore";
import { wasOverlayJustDismissed } from "../utils/overlayGuard";
import { canRecordCombo, displayCombo, formatCombo, isPlainKey } from "../utils/shortcutKeys";

export const SHORTCUT_SCOPES = ["app", "workspace", "repo", "changes", "index", "diff"] as const;
type Scope = typeof SHORTCUT_SCOPES[number];
const shortcut = <Id extends string>(id: Id, defaultWin: string, scope: Scope, defaultMac = defaultWin.replace(/^Ctrl\+/, "Meta+")) =>
  ({ id, defaultWin, defaultMac, scope });

export const SHORTCUT_DEFINITIONS = [
  shortcut("openRepository", "Ctrl+O", "app"),
  shortcut("initRepo", "Ctrl+N", "app"),
  shortcut("cloneRepo", "Ctrl+Shift+O", "app"),
  shortcut("settings", "Ctrl+,", "app"),
  shortcut("shortcuts", "F1", "app"),
  shortcut("toggleConsole", "Alt+4", "app"),
  shortcut("repoPicker", "Ctrl+E", "workspace"),
  shortcut("toggleOverview", "Alt+1", "workspace"),
  shortcut("refresh", "F5", "workspace"),
  shortcut("fetch", "Ctrl+Shift+F", "workspace"),
  shortcut("focusCommit", "Ctrl+K", "workspace"),
  shortcut("pushPreview", "Ctrl+Shift+K", "workspace"),
  shortcut("branchPicker", "Ctrl+B", "workspace"),
  shortcut("newBranch", "Ctrl+Alt+N", "repo"),
  shortcut("updateFf", "Ctrl+T", "repo"),
  shortcut("worktrees", "Ctrl+Alt+W", "repo"),
  shortcut("pullRequests", "Ctrl+Shift+P", "repo"),
  shortcut("applyPatch", "Ctrl+Alt+P", "repo"),
  shortcut("focusCommitPanel", "Alt+0", "repo"),
  shortcut("toggleChanges", "Alt+2", "repo"),
  shortcut("toggleDetail", "Alt+3", "repo"),
  shortcut("showShelf", "Alt+5", "repo"),
  shortcut("showStash", "Alt+6", "repo"),
  shortcut("focusLog", "Alt+9", "repo"),
  shortcut("newLogTab", "Ctrl+Shift+L", "repo"),
  shortcut("prevTab", "Ctrl+Shift+Tab", "repo", "Ctrl+Shift+Tab"),
  shortcut("nextTab", "Ctrl+Tab", "repo", "Ctrl+Tab"),
  shortcut("closeTab", "Ctrl+W", "repo"),
  shortcut("search", "Ctrl+F", "repo"),
  shortcut("goToRef", "Ctrl+G", "repo"),
  shortcut("toggleBranches", "Alt+7", "repo"),
  shortcut("commitPreview", "Ctrl+Enter", "changes"),
  shortcut("commitPushPreview", "Ctrl+Shift+Enter", "changes"),
  shortcut("toggleAmend", "Alt+M", "changes"),
  shortcut("commitHistory", "Ctrl+M", "changes", "Meta+Shift+M"),
  shortcut("stashSave", "Ctrl+Shift+S", "changes"),
  shortcut("shelve", "Ctrl+Alt+S", "changes"),
  shortcut("revert", "Ctrl+Alt+Z", "changes"),
  shortcut("stageFile", "Alt+S", "index"),
  shortcut("unstageFile", "Alt+U", "index"),
  shortcut("openDiff", "Ctrl+D", "repo"),
  shortcut("combinedDiff", "Ctrl+Shift+D", "repo"),
  shortcut("blankDiff", "Ctrl+Alt+D", "repo", "Meta+Shift+U"),
  shortcut("fileHistory", "Ctrl+H", "repo", "Meta+Shift+H"),
  shortcut("blame", "Ctrl+Shift+B", "repo"),
  shortcut("prevDiffFile", "Alt+Shift+ArrowLeft", "diff", "Ctrl+Shift+ArrowLeft"),
  shortcut("nextDiffFile", "Alt+Shift+ArrowRight", "diff", "Ctrl+Shift+ArrowRight"),
  shortcut("prevHunk", "Shift+F7", "diff"),
  shortcut("nextHunk", "F7", "diff"),
  shortcut("prevMatch", "Shift+F3", "diff"),
  shortcut("nextMatch", "F3", "diff"),
  shortcut("toggleDiffView", "Alt+8", "diff"),
];

export type ShortcutDefinition = typeof SHORTCUT_DEFINITIONS[number];
export type ShortcutId = ShortcutDefinition["id"];
export type ShortcutActions = Record<ShortcutId, (event: KeyboardEvent) => void | Promise<void>>;
export const isMac = typeof navigator !== "undefined" && navigator.platform.toLowerCase().includes("mac");

export function shortcutLabel(id: ShortcutId) {
  return t(`shortcuts.${id}`);
}

export function defaultBinding(def: ShortcutDefinition, mac = isMac) {
  return mac ? def.defaultMac : def.defaultWin;
}

export function resolveBindings(overrides: Record<string, string>, mac = isMac) {
  const byKey = new Map<string, ShortcutDefinition>();
  const byId = new Map<ShortcutId, string>();
  const conflicts = new Set<ShortcutId>();
  for (const def of SHORTCUT_DEFINITIONS) {
    const binding = overrides[def.id] || defaultBinding(def, mac);
    const key = binding.toLowerCase();
    const previous = byKey.get(key);
    if (previous) {
      conflicts.add(previous.id);
      conflicts.add(def.id);
    }
    byKey.set(key, def);
    byId.set(def.id, binding);
  }
  return { byKey, byId, conflicts };
}

export const bindings = computed(() => resolveBindings(state.settings.keybindings ?? {}));

export function shortcutHint(id: ShortcutId): string {
  return displayCombo(bindings.value.byId.get(id) ?? "", isMac);
}

function enabled(scope: Scope): boolean {
  if (scope === "app") return true;
  if (!state.repositories.length) return false;
  if (scope === "workspace") return true;
  if (!state.activeWorktreeId || state.viewMode !== "single") return false;
  if (scope === "diff") return Boolean(activeDiffTab.value);
  if (scope === "changes" || scope === "index") {
    return state.leftSubTab === "changes" && state.leftPaneOpen && (scope === "changes" || effectiveCommitMode.value === "stage");
  }
  return true;
}

function allowedInControl(id: ShortcutId, target: HTMLElement | null, combo: string) {
  if (target?.isContentEditable || target?.closest?.(".cm-editor, [contenteditable=true]")) return false;
  if (!target || !["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName)) return true;
  if (target.tagName === "INPUT" && ["checkbox", "radio", "button"].includes((target as HTMLInputElement).type)) return true;
  if (!canRecordCombo(combo) || (isMac && /^Alt\+(Shift\+)?.$/.test(combo))) return false;
  if (combo.endsWith("+Tab") && (id === "nextTab" || id === "prevTab")) return true;
  if (target.classList?.contains("commit-textarea")) {
    return ["focusCommit", "focusCommitPanel", "commitPreview", "commitPushPreview", "commitHistory", "shortcuts", "search", "goToRef"].includes(id);
  }
  if (target.classList?.contains("diff-search-input")) {
    return ["search", "prevMatch", "nextMatch", "prevHunk", "nextHunk", "goToRef", "shortcuts"].includes(id);
  }
  return ["search", "goToRef", "focusCommit", "shortcuts"].includes(id) && target.tagName === "INPUT";
}

function overlayOpen() {
  return state.modal.kind !== "none" || authPrompt.open || vaultPrompt.open ||
    (typeof document !== "undefined" && Boolean(document.querySelector(
      '[role="dialog"]:not([data-state="closed"]), [role="menu"]:not([data-state="closed"]), .ui-popover[data-state="open"]',
    )));
}

export function handleShortcut(event: KeyboardEvent, actions: ShortcutActions, onEscape: () => boolean) {
  if (event.defaultPrevented || event.isComposing || event.keyCode === 229) return;
  const target = event.target as HTMLElement | null;
  if (event.key === "Escape") {
    if (!isPlainKey(event) || event.repeat || wasOverlayJustDismissed() || overlayOpen() || target?.closest?.(".cm-editor")) return;
    if (onEscape()) event.preventDefault();
    return;
  }

  const combo = formatCombo(event);
  if (!combo) return;
  const key = combo.toLowerCase();
  const { byKey, conflicts } = bindings.value;
  let def = byKey.get(key);
  // The original composer accepted both Ctrl+Enter and Cmd+Enter. An explicit mapping always wins.
  if (!def && target?.classList?.contains("commit-textarea") && !state.settings.keybindings?.commitPreview &&
      (key === "ctrl+enter" || key === "meta+enter")) {
    def = byKey.get(isMac ? "meta+enter" : "ctrl+enter");
  }
  if (!def || conflicts.has(def.id) || !enabled(def.scope) || !allowedInControl(def.id, target, combo) || overlayOpen()) return;
  event.preventDefault();
  if (event.repeat) return;
  void Promise.resolve(actions[def.id](event)).catch(setError);
}

export function useShortcuts(actions: ShortcutActions, onEscape: () => boolean) {
  const onKeyDown = (event: KeyboardEvent) => handleShortcut(event, actions, onEscape);
  onMounted(() => window.addEventListener("keydown", onKeyDown));
  onUnmounted(() => window.removeEventListener("keydown", onKeyDown));
}
