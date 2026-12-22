<script setup lang="ts">
import { onMounted, onUnmounted, ref, shallowRef, watch } from "vue";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { highlightSelectionMatches, openSearchPanel, search, searchKeymap } from "@codemirror/search";
import { Compartment, EditorState, RangeSetBuilder, StateField, type Extension } from "@codemirror/state";
import {
  Decoration, type DecorationSet, drawSelection, EditorView, highlightActiveLine,
  highlightActiveLineGutter, highlightSpecialChars, keymap, lineNumbers,
} from "@codemirror/view";
import {
  type ConflictBlock, findActiveConflictBlockIndex, parseConflictBlocks,
} from "../utils/conflictBlocks";

const props = withDefaults(defineProps<{
  modelValue: string;
  theme: "dark" | "light";
  readOnly?: boolean;
}>(), {
  readOnly: false,
});

const emit = defineEmits<{
  (e: "update:modelValue", value: string): void;
  (e: "cursorLineChange", lineNo: number): void;
}>();

const hostRef = ref<HTMLElement | null>(null);
const viewRef = shallowRef<EditorView | null>(null);
const themeCompartment = new Compartment();
const readOnlyCompartment = new Compartment();

interface ConflictHighlightState {
  blocks: ConflictBlock[];
  activeIdx: number;
  decorations: DecorationSet;
}

const decoCache = new Map<string, Decoration>();
function lineDeco(className: string): Decoration {
  let d = decoCache.get(className);
  if (!d) {
    d = Decoration.line({ class: className });
    decoCache.set(className, d);
  }
  return d;
}

function buildConflictDecorations(
  state: EditorState,
  blocks: readonly ConflictBlock[],
  activeIdx: number,
): DecorationSet {
  if (blocks.length === 0) return Decoration.none;
  const builder = new RangeSetBuilder<Decoration>();
  const { doc } = state;

  const pushLine = (lineNo: number, baseCls: string, isActive: boolean) => {
    if (lineNo < 1 || lineNo > doc.lines) return;
    const cls = isActive ? `${baseCls} cm-conflict-active` : baseCls;
    builder.add(doc.line(lineNo).from, doc.line(lineNo).from, lineDeco(cls));
  };

  for (const b of blocks) {
    const active = b.index === activeIdx;
    pushLine(b.startLine, "cm-conflict-marker", active);
    const oursEnd = b.baseLine ?? b.sepLine;
    for (let ln = b.startLine + 1; ln < oursEnd; ln += 1) {
      pushLine(ln, "cm-conflict-ours", active);
    }
    if (b.baseLine !== null) {
      pushLine(b.baseLine, "cm-conflict-marker", active);
      for (let ln = b.baseLine + 1; ln < b.sepLine; ln += 1) {
        pushLine(ln, "cm-conflict-base", active);
      }
    }
    pushLine(b.sepLine, "cm-conflict-marker", active);
    for (let ln = b.sepLine + 1; ln < b.endLine; ln += 1) {
      pushLine(ln, "cm-conflict-theirs", active);
    }
    pushLine(b.endLine, "cm-conflict-marker", active);
  }

  return builder.finish();
}

const conflictHighlightField = StateField.define<ConflictHighlightState>({
  create(state) {
    const blocks = parseConflictBlocks(state.doc.toString());
    const cursorLine = state.doc.lineAt(state.selection.main.head).number;
    const activeIdx = findActiveConflictBlockIndex(blocks, cursorLine);
    return {
      blocks,
      activeIdx,
      decorations: buildConflictDecorations(state, blocks, activeIdx),
    };
  },
  update(value, tr) {
    if (tr.docChanged) {
      const blocks = parseConflictBlocks(tr.state.doc.toString());
      const cursorLine = tr.state.doc.lineAt(tr.state.selection.main.head).number;
      const activeIdx = findActiveConflictBlockIndex(blocks, cursorLine);
      return {
        blocks,
        activeIdx,
        decorations: buildConflictDecorations(tr.state, blocks, activeIdx),
      };
    }
    if (tr.selection) {
      const cursorLine = tr.state.doc.lineAt(tr.state.selection.main.head).number;
      const nextActiveIdx = findActiveConflictBlockIndex(value.blocks, cursorLine);
      if (nextActiveIdx === value.activeIdx) return value;
      return {
        blocks: value.blocks,
        activeIdx: nextActiveIdx,
        decorations: buildConflictDecorations(tr.state, value.blocks, nextActiveIdx),
      };
    }
    return value;
  },
  provide: (field) => EditorView.decorations.from(field, (val) => val.decorations),
});

function buildThemeExtension(theme: "dark" | "light"): Extension {
  const isDark = theme === "dark";
  return EditorView.theme({
    "&": {
      height: "100%",
      backgroundColor: "var(--bg-input)",
      color: "var(--text-strong)",
      fontSize: "12px",
    },
    "&.cm-focused": { outline: "none" },
    ".cm-scroller": {
      fontFamily: "var(--font-mono)",
      fontVariantLigatures: "none",
      lineHeight: "1.52",
      overflow: "auto",
    },
    ".cm-content": {
      padding: "6px 0",
      caretColor: "var(--text-strong)",
    },
    ".cm-line": {
      padding: "0 10px 0 8px",
    },
    ".cm-gutters": {
      backgroundColor: "var(--bg-surface)",
      color: "var(--text-secondary)",
      borderRight: "1px solid var(--border-subtle)",
      userSelect: "none",
    },
    ".cm-lineNumbers .cm-gutterElement": {
      minWidth: "42px",
      padding: "0 8px 0 6px",
      fontVariantNumeric: "tabular-nums",
    },
    ".cm-activeLineGutter": {
      backgroundColor: "var(--bg-hover)",
      color: "var(--text-strong)",
    },
    ".cm-activeLine": {
      backgroundColor: isDark ? "rgba(255, 255, 255, 0.035)" : "rgba(0, 0, 0, 0.03)",
    },
    "&.cm-focused .cm-cursor": {
      borderLeftColor: "var(--text-strong)",
    },
    "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, .cm-content ::selection": {
      backgroundColor: "var(--bg-selected)",
    },
    ".cm-selectionMatch": {
      backgroundColor: "rgba(228, 173, 95, 0.2)",
      outline: "1px solid rgba(228, 173, 95, 0.45)",
    },
    ".cm-searchMatch": {
      backgroundColor: "rgba(228, 173, 95, 0.28)",
    },
    ".cm-searchMatch.cm-searchMatch-selected": {
      backgroundColor: "rgba(228, 173, 95, 0.55)",
      outline: "1px solid var(--status-warning)",
    },
    ".cm-conflict-marker": {
      backgroundColor: isDark ? "rgba(228, 173, 95, 0.16)" : "rgba(204, 138, 22, 0.14)",
      color: "var(--status-warning)",
      fontWeight: "600",
    },
    ".cm-conflict-ours": {
      backgroundColor: "var(--status-added-bg)",
    },
    ".cm-conflict-base": {
      backgroundColor: isDark ? "rgba(113, 161, 254, 0.11)" : "rgba(56, 113, 225, 0.08)",
    },
    ".cm-conflict-theirs": {
      backgroundColor: isDark ? "rgba(112, 174, 255, 0.16)" : "rgba(56, 113, 225, 0.13)",
    },
    ".cm-conflict-active": {
      boxShadow: "inset 3px 0 0 var(--status-warning)",
    },
    ".cm-panels": {
      backgroundColor: "var(--bg-surface)",
      color: "var(--text-primary)",
      borderTop: "1px solid var(--border-subtle)",
    },
    ".cm-panels.cm-panels-top": {
      borderBottom: "1px solid var(--border-subtle)",
      borderTop: "none",
    },
    ".cm-panel.cm-search": {
      padding: "6px 10px",
      display: "flex",
      flexWrap: "wrap",
      alignItems: "center",
      gap: "6px",
      fontSize: "12px",
    },
    ".cm-panel.cm-search input, .cm-panel.cm-search button": {
      fontFamily: "var(--font-sans)",
      fontSize: "12px",
      borderRadius: "4px",
      border: "1px solid var(--border-control)",
      color: "var(--text-primary)",
      backgroundColor: "var(--bg-input)",
      padding: "2px 6px",
    },
    ".cm-panel.cm-search button": {
      backgroundImage: "none",
      backgroundColor: "var(--bg-surface-alt)",
      cursor: "pointer",
      padding: "2px 8px",
    },
    ".cm-panel.cm-search button:hover": {
      backgroundColor: "var(--bg-hover)",
      borderColor: "var(--border-strong)",
    },
    ".cm-panel.cm-search label": {
      display: "inline-flex",
      alignItems: "center",
      gap: "4px",
      color: "var(--text-muted)",
    },
  }, { dark: isDark });
}

onMounted(() => {
  if (!hostRef.value) return;

  const initialDoc = props.modelValue.replace(/\r\n?/g, "\n");
  const startState = EditorState.create({
    doc: initialDoc,
    extensions: [
      lineNumbers(),
      highlightActiveLineGutter(),
      highlightSpecialChars(),
      history(),
      drawSelection(),
      EditorState.allowMultipleSelections.of(true),
      highlightActiveLine(),
      highlightSelectionMatches(),
      search(),
      keymap.of([...defaultKeymap, ...historyKeymap, ...searchKeymap, indentWithTab]),
      conflictHighlightField,
      themeCompartment.of(buildThemeExtension(props.theme)),
      readOnlyCompartment.of(EditorState.readOnly.of(Boolean(props.readOnly))),
      EditorView.updateListener.of((update) => {
        if (update.docChanged) {
          emit("update:modelValue", update.state.doc.toString());
        }
        if (update.docChanged || update.selectionSet) {
          const lineNo = update.state.doc.lineAt(update.state.selection.main.head).number;
          emit("cursorLineChange", lineNo);
        }
      }),
    ],
  });

  const view = new EditorView({
    state: startState,
    parent: hostRef.value,
  });
  viewRef.value = view;
  emit("cursorLineChange", view.state.doc.lineAt(view.state.selection.main.head).number);
});

watch(() => props.modelValue, (val) => {
  const view = viewRef.value;
  if (!view) return;
  const normalized = val.replace(/\r\n?/g, "\n");
  const current = view.state.doc.toString();
  if (normalized === current) return;
  view.dispatch({
    changes: { from: 0, to: view.state.doc.length, insert: normalized },
  });
});

watch(() => props.theme, (theme) => {
  const view = viewRef.value;
  if (!view) return;
  view.dispatch({ effects: themeCompartment.reconfigure(buildThemeExtension(theme)) });
});

watch(() => props.readOnly, (ro) => {
  const view = viewRef.value;
  if (!view) return;
  view.dispatch({ effects: readOnlyCompartment.reconfigure(EditorState.readOnly.of(Boolean(ro))) });
});

function scrollToLine(lineNo: number) {
  const view = viewRef.value;
  if (!view) return;
  const clamped = Math.max(1, Math.min(view.state.doc.lines, Math.floor(lineNo)));
  const pos = view.state.doc.line(clamped).from;
  view.dispatch({
    selection: { anchor: pos },
    effects: EditorView.scrollIntoView(pos, { y: "center" }),
  });
  view.focus();
}

function applyEdit(from: number, to: number, insert: string) {
  const view = viewRef.value;
  if (!view) return;
  const docLen = view.state.doc.length;
  const safeFrom = Math.max(0, Math.min(docLen, from));
  const safeTo = Math.max(safeFrom, Math.min(docLen, to));
  const anchor = safeFrom + insert.length;
  view.dispatch({
    changes: { from: safeFrom, to: safeTo, insert },
    selection: { anchor },
    effects: EditorView.scrollIntoView(anchor, { y: "center" }),
  });
  view.focus();
}

function openSearch() {
  const view = viewRef.value;
  if (!view) return;
  openSearchPanel(view);
}

function focus() {
  viewRef.value?.focus();
}

onUnmounted(() => {
  viewRef.value?.destroy();
  viewRef.value = null;
});

defineExpose({ scrollToLine, applyEdit, openSearch, focus });
</script>

<template>
  <div ref="hostRef" class="cm-conflict-host" />
</template>

<style scoped>
.cm-conflict-host {
  flex: 1;
  min-height: 0;
  min-width: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  user-select: text;
}
</style>
