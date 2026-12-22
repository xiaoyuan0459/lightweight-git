<script setup lang="ts">
import { computed } from "vue";
import type { Icon } from "@icon-park/vue-next/es/runtime";
import Code from "@icon-park/vue-next/es/icons/Code";
import DataFile from "@icon-park/vue-next/es/icons/DataFile";
import DocDetail from "@icon-park/vue-next/es/icons/DocDetail";
import FileCode from "@icon-park/vue-next/es/icons/FileCode";
import FileHash from "@icon-park/vue-next/es/icons/FileHash";
import FileSettings from "@icon-park/vue-next/es/icons/FileSettings";
import FileText from "@icon-park/vue-next/es/icons/FileText";
import Notes from "@icon-park/vue-next/es/icons/Notes";
import Picture from "@icon-park/vue-next/es/icons/Picture";
import Terminal from "@icon-park/vue-next/es/icons/Terminal";

const props = defineProps<{
  path: string;
  size?: number;
}>();

type FileIconKind =
  | "markdown"
  | "image"
  | "kotlin"
  | "typescript"
  | "javascript"
  | "vue"
  | "rust"
  | "java"
  | "python"
  | "json"
  | "yaml"
  | "markup"
  | "css"
  | "config"
  | "shell"
  | "text"
  | "generic";

const kind = computed<FileIconKind>(() => {
  const clean = props.path.endsWith("/") ? props.path.slice(0, -1) : props.path;
  const base = (clean.split("/").pop() ?? clean).toLowerCase();
  const dot = base.lastIndexOf(".");
  const ext = dot >= 0 ? base.slice(dot + 1) : "";

  if (ext === "md" || ext === "markdown" || ext === "mdx") return "markdown";
  if (["png", "jpg", "jpeg", "gif", "webp", "ico", "icns", "bmp", "avif"].includes(ext)) return "image";
  if (ext === "kt" || ext === "kts") return "kotlin";
  if (ext === "ts" || ext === "tsx" || ext === "mts" || ext === "cts") return "typescript";
  if (ext === "js" || ext === "jsx" || ext === "mjs" || ext === "cjs") return "javascript";
  if (ext === "vue") return "vue";
  if (ext === "rs") return "rust";
  if (ext === "java") return "java";
  if (ext === "py" || ext === "pyi") return "python";
  if (ext === "json" || ext === "jsonc" || ext === "json5") return "json";
  if (ext === "yml" || ext === "yaml") return "yaml";
  if (["xml", "html", "htm", "xhtml", "svg", "iml", "plist"].includes(ext)) return "markup";
  if (["css", "scss", "sass", "less"].includes(ext)) return "css";
  if (["toml", "ini", "conf", "cfg", "properties", "env", "gitignore", "gitattributes", "editorconfig"].includes(ext) || base.startsWith(".git")) return "config";
  if (["sh", "bash", "zsh", "cmd", "bat", "ps1"].includes(ext)) return "shell";
  if (["txt", "log", "lock"].includes(ext) || base === "license" || base === "notice") return "text";
  return "generic";
});

const FILE_ICON_SPEC: Record<FileIconKind, { icon: Icon; color: string }> = {
  markdown: { icon: DocDetail, color: "#548AF7" },
  image: { icon: Picture, color: "#548AF7" },
  kotlin: { icon: FileCode, color: "#9572C7" },
  typescript: { icon: FileCode, color: "#3178C6" },
  javascript: { icon: FileCode, color: "#E5B84B" },
  vue: { icon: FileCode, color: "#42B883" },
  rust: { icon: FileCode, color: "#CF7659" },
  java: { icon: FileCode, color: "#C77D55" },
  python: { icon: FileCode, color: "#548AF7" },
  json: { icon: DataFile, color: "#B589EC" },
  yaml: { icon: DataFile, color: "#DB5C5C" },
  markup: { icon: Code, color: "#E18C71" },
  css: { icon: FileHash, color: "#548AF7" },
  config: { icon: FileSettings, color: "#548AF7" },
  shell: { icon: Terminal, color: "#6DB083" },
  text: { icon: Notes, color: "var(--icon-muted)" },
  generic: { icon: FileText, color: "var(--icon-default)" },
};

const iconSize = computed(() => props.size ?? 15);
const spec = computed(() => FILE_ICON_SPEC[kind.value]);
</script>

<template>
  <component
    :is="spec.icon"
    :size="iconSize"
    theme="outline"
    :fill="spec.color"
    :stroke-width="3.8"
    stroke-linecap="round"
    stroke-linejoin="round"
    class="file-ip-icon"
    aria-hidden="true"
  />
</template>

<style scoped>
.file-ip-icon,
:deep(.i-icon) {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  line-height: 0;
  vertical-align: middle;
  flex-shrink: 0;
}

.file-ip-icon :deep(svg),
:deep(.i-icon svg) {
  display: block;
}
</style>
