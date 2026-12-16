<script setup lang="ts">
import { computed } from "vue";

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
</script>

<template>
  <svg
    :width="size ?? 15"
    :height="size ?? 15"
    viewBox="0 0 16 16"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
    aria-hidden="true"
  >
    <!-- Markdown: blue M↓ badge -->
    <template v-if="kind === 'markdown'">
      <path fill-rule="evenodd" clip-rule="evenodd" d="M12.5929 9.9438V4.7H13.7929V9.94379L15.0763 8.66037L15.9248 9.5089L13.1929 12.2409L10.4609 9.5089L11.3095 8.66037L12.5929 9.9438Z" fill="#548AF7" />
      <path d="M0.8 4.7H3.1L4.7 9.1L6.4 4.7H8.8V12H7.1V7.6L5.3 12H4.1L2.4 7.6V12H0.8V4.7Z" fill="#548AF7" />
    </template>

    <!-- Image frame -->
    <template v-else-if="kind === 'image'">
      <rect x="2.5" y="2.5" width="11" height="11" rx="1.5" fill="#548AF7" fill-opacity="0.14" stroke="#548AF7" stroke-width="1.05" />
      <path d="M2.5 9.5L4.3 7.7C4.7 7.3 5.3 7.3 5.7 7.7L12 13.5" stroke="#548AF7" stroke-width="1.05" />
      <circle cx="10" cy="6" r="1.4" stroke="#548AF7" stroke-width="1" />
    </template>

    <!-- Kotlin -->
    <template v-else-if="kind === 'kotlin'">
      <path d="M2.5 2.5H13.5L8 8L13.5 13.5H2.5V2.5Z" fill="#9572C7" fill-opacity="0.22" stroke="#9572C7" stroke-width="1.15" stroke-linejoin="round" />
    </template>

    <!-- TypeScript -->
    <template v-else-if="kind === 'typescript'">
      <rect x="2" y="2" width="12" height="12" rx="2" fill="#548AF7" />
      <path d="M3.6 6.2H7.8V7.1H6.2V11.8H5.2V7.1H3.6V6.2Z" fill="#FFFFFF" />
      <path d="M10.6 11.9C9.4 11.9 8.6 11.2 8.6 10.2H9.6C9.6 10.7 10 11 10.6 11C11.2 11 11.5 10.7 11.5 10.3C11.5 9.9 11.2 9.7 10.4 9.5C9.3 9.2 8.7 8.8 8.7 7.8C8.7 6.8 9.5 6.1 10.6 6.1C11.7 6.1 12.5 6.8 12.5 7.7H11.5C11.5 7.2 11.1 7 10.6 7C10.1 7 9.7 7.2 9.7 7.7C9.7 8.1 10 8.3 10.8 8.5C11.9 8.8 12.5 9.2 12.5 10.2C12.5 11.3 11.7 11.9 10.6 11.9Z" fill="#FFFFFF" />
    </template>

    <!-- JavaScript -->
    <template v-else-if="kind === 'javascript'">
      <rect x="2" y="2" width="12" height="12" rx="2" fill="#F2C55C" />
      <path d="M6.2 6.2H7.2V10.3C7.2 11.3 6.5 11.9 5.4 11.9H4.4V11H5.3C5.9 11 6.2 10.7 6.2 10.1V6.2Z" fill="#1E1F22" />
      <path d="M10.6 11.9C9.4 11.9 8.6 11.2 8.6 10.2H9.6C9.6 10.7 10 11 10.6 11C11.2 11 11.5 10.7 11.5 10.3C11.5 9.9 11.2 9.7 10.4 9.5C9.3 9.2 8.7 8.8 8.7 7.8C8.7 6.8 9.5 6.1 10.6 6.1C11.7 6.1 12.5 6.8 12.5 7.7H11.5C11.5 7.2 11.1 7 10.6 7C10.1 7 9.7 7.2 9.7 7.7C9.7 8.1 10 8.3 10.8 8.5C11.9 8.8 12.5 9.2 12.5 10.2C12.5 11.3 11.7 11.9 10.6 11.9Z" fill="#1E1F22" />
    </template>

    <!-- Vue -->
    <template v-else-if="kind === 'vue'">
      <polygon points="8,13 1.5,2.5 4.2,2.5 8,8.8 11.8,2.5 14.5,2.5" fill="#42B883" />
      <polygon points="8,8.8 4.2,2.5 6.4,2.5 8,5.2 9.6,2.5 11.8,2.5" fill="#35495E" />
    </template>

    <!-- Rust -->
    <template v-else-if="kind === 'rust'">
      <circle cx="8" cy="8" r="5" fill="#CF7659" fill-opacity="0.16" stroke="#CF7659" stroke-width="1.2" />
      <circle cx="8" cy="8" r="1.8" fill="#CF7659" />
    </template>

    <!-- Java -->
    <template v-else-if="kind === 'java'">
      <rect x="2" y="13" width="12" height="1" rx="0.5" fill="#C77D55" />
      <path d="M2.5 3C2.5 2.72386 2.72386 2.5 3 2.5H12C12.2761 2.5 12.5 2.72386 12.5 3V8C12.5 9.933 10.933 11.5 9 11.5H6C4.067 11.5 2.5 9.933 2.5 8V3Z" fill="#C77D55" fill-opacity="0.18" stroke="#C77D55" stroke-width="1.05" />
      <path d="M12.5 2.5H14.5C14.7761 2.5 15 2.72386 15 3V4.18121C15 4.78125 14.6424 5.32356 14.0909 5.55993L12.5 6.24173V2.5Z" stroke="#C77D55" stroke-width="1.05" />
    </template>

    <!-- Python -->
    <template v-else-if="kind === 'python'">
      <rect x="3" y="2" width="7" height="5.5" rx="2" fill="#548AF7" fill-opacity="0.22" stroke="#548AF7" stroke-width="1.1" />
      <rect x="6" y="8.5" width="7" height="5.5" rx="2" fill="#F2C55C" fill-opacity="0.22" stroke="#E4AD5F" stroke-width="1.1" />
    </template>

    <!-- JSON -->
    <template v-else-if="kind === 'json'">
      <path d="M5.5 2.5C4.2 2.5 3.6 3.2 3.6 4.4V6.3C3.6 7.2 3.1 7.7 2.2 8C3.1 8.3 3.6 8.8 3.6 9.7V11.6C3.6 12.8 4.2 13.5 5.5 13.5" stroke="#B589EC" stroke-width="1.35" stroke-linecap="round" />
      <path d="M10.5 2.5C11.8 2.5 12.4 3.2 12.4 4.4V6.3C12.4 7.2 12.9 7.7 13.8 8C12.9 8.3 12.4 8.8 12.4 9.7V11.6C12.4 12.8 11.8 13.5 10.5 13.5" stroke="#B589EC" stroke-width="1.35" stroke-linecap="round" />
    </template>

    <!-- YAML -->
    <template v-else-if="kind === 'yaml'">
      <path d="M3.5 13V5.4L7 1.8H11C11.8 1.8 12.5 2.5 12.5 3.3V12.7C12.5 13.5 11.8 14.2 11 14.2H4.8C4.1 14.2 3.5 13.6 3.5 13Z" fill="#DB5C5C" fill-opacity="0.14" stroke="#DB5C5C" stroke-width="1.05" />
      <path d="M6.2 6.8L8 9.6L9.8 6.8M8 9.6V12.2" stroke="#DB5C5C" stroke-width="1.15" stroke-linecap="round" stroke-linejoin="round" />
    </template>

    <!-- XML / HTML -->
    <template v-else-if="kind === 'markup'">
      <path d="M5.2 4.8L1.4 8L5.2 11.2" stroke="#E18C71" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round" />
      <path d="M10.8 4.8L14.6 8L10.8 11.2" stroke="#E18C71" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round" />
      <path d="M9.3 2.5L6.7 13.5" stroke="#E18C71" stroke-width="1.2" stroke-linecap="round" />
    </template>

    <!-- CSS -->
    <template v-else-if="kind === 'css'">
      <path d="M5.5 3.5L4.5 12.5M11.5 3.5L10.5 12.5M3 6H13M2.5 10H12.5" stroke="#548AF7" stroke-width="1.3" stroke-linecap="round" />
    </template>

    <!-- Config / TOML / Git files -->
    <template v-else-if="kind === 'config'">
      <circle cx="8" cy="8" r="2.1" stroke="#548AF7" stroke-width="1.2" />
      <path d="M8 2.2V3.6M8 12.4V13.8M2.2 8H3.6M12.4 8H13.8M3.9 3.9L4.9 4.9M11.1 11.1L12.1 12.1M12.1 3.9L11.1 4.9M4.9 11.1L3.9 12.1" stroke="#548AF7" stroke-width="1.15" stroke-linecap="round" />
    </template>

    <!-- Shell / Scripts -->
    <template v-else-if="kind === 'shell'">
      <rect x="1.8" y="2.8" width="12.4" height="10.4" rx="1.6" fill="#6DB083" fill-opacity="0.14" stroke="#6DB083" stroke-width="1.05" />
      <path d="M4.2 6.2L6.2 8.1L4.2 10" stroke="#6DB083" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" />
      <path d="M7.6 10.3H11.4" stroke="#6DB083" stroke-width="1.2" stroke-linecap="round" />
    </template>

    <!-- Text / Logs -->
    <template v-else-if="kind === 'text'">
      <rect x="2.5" y="3" width="11" height="1" rx="0.5" fill="var(--icon-muted)" />
      <rect x="2.5" y="6" width="7.5" height="1" rx="0.5" fill="var(--icon-muted)" />
      <rect x="2.5" y="9" width="11" height="1" rx="0.5" fill="var(--icon-muted)" />
      <rect x="2.5" y="12" width="7.5" height="1" rx="0.5" fill="var(--icon-muted)" />
    </template>

    <!-- Fallback Generic File -->
    <template v-else>
      <path fill-rule="evenodd" clip-rule="evenodd" d="M11 1H7.91421C7.51639 1 7.13486 1.15803 6.85355 1.43934L3.43934 4.85355C3.15804 5.13486 3 5.51639 3 5.91421V13C3 14.1046 3.89543 15 5 15H11C12.1046 15 13 14.1046 13 13V3C13 1.89543 12.1046 1 11 1ZM4 13C4 13.5523 4.44772 14 5 14H11C11.5523 14 12 13.5523 12 13V3C12 2.44772 11.5523 2 11 2H8V4.5C8 5.32843 7.32843 6 6.5 6H4V13ZM4.70711 5L7 2.70711V4.5C7 4.77614 6.77614 5 6.5 5H4.70711Z" fill="var(--icon-default)" />
    </template>
  </svg>
</template>
