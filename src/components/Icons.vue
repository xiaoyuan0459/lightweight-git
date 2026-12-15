<script setup lang="ts">
defineProps<{
  name:
    | "branch"
    | "repo"
    | "refresh"
    | "update"
    | "push"
    | "search"
    | "settings"
    | "star"
    | "eye"
    | "sun"
    | "moon"
    | "folder"
    | "file"
    | "close"
    | "check"
    | "alert"
    | "tree";
  size?: number;
}>();
</script>

<template>
  <svg
    :width="size ?? 15"
    :height="size ?? 15"
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.4"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
  >
    <template v-if="name === 'branch'">
      <circle cx="5" cy="3.5" r="1.5" />
      <circle cx="5" cy="12.5" r="1.5" />
      <circle cx="11.5" cy="6" r="1.5" />
      <path d="M5 5v6M11.5 7.5c0 2.5-3.5 2-6.5 2" />
    </template>
    <template v-else-if="name === 'repo'">
      <rect x="2.5" y="2.5" width="11" height="11" rx="2" />
      <path d="M5.5 2.5v11M8 6h3.5M8 9h3.5" />
    </template>
    <template v-else-if="name === 'refresh'">
      <path d="M13 4.5A5.5 5.5 0 1 0 13.5 9" />
      <path d="M13.5 2v3h-3" />
    </template>
    <template v-else-if="name === 'update'">
      <path d="M8 2.5v8.5M4.5 7.5L8 11l3.5-3.5M3 13.5h10" />
    </template>
    <template v-else-if="name === 'push'">
      <path d="M8 13.5V5M4.5 8.5L8 5l3.5 3.5M3 2.5h10" />
    </template>
    <template v-else-if="name === 'search'">
      <circle cx="7" cy="7" r="4.5" />
      <path d="M10.5 10.5L14 14" />
    </template>
    <template v-else-if="name === 'settings'">
      <circle cx="8" cy="8" r="2.2" />
      <path d="M8 1.8v1.4M8 12.8v1.4M1.8 8h1.4M12.8 8h1.4M3.6 3.6l1 1M11.4 11.4l1 1M12.4 3.6l-1 1M4.6 11.4l-1 1" />
    </template>
    <template v-else-if="name === 'star'">
      <path d="M8 2l1.8 3.7 4 .6-2.9 2.8.7 4-3.6-1.9-3.6 1.9.7-4-2.9-2.8 4-.6z" />
    </template>
    <template v-else-if="name === 'eye'">
      <path d="M1.5 8s2.4-4 6.5-4 6.5 4 6.5 4-2.4 4-6.5 4S1.5 8 1.5 8z" />
      <circle cx="8" cy="8" r="1.8" />
    </template>
    <template v-else-if="name === 'sun'">
      <circle cx="8" cy="8" r="2.8" />
      <path d="M8 1.8v1.3M8 12.9v1.3M1.8 8h1.3M12.9 8h1.3M3.6 3.6l.9.9M11.5 11.5l.9.9M12.4 3.6l-.9.9M4.5 11.5l-.9.9" />
    </template>
    <template v-else-if="name === 'moon'">
      <path d="M12.5 9.8A5 5 0 0 1 6.2 3.5a5.2 5.2 0 1 0 6.3 6.3z" />
    </template>
    <template v-else-if="name === 'folder'">
      <path d="M2 4.5A1.5 1.5 0 0 1 3.5 3h3l1.5 1.5h4.5A1.5 1.5 0 0 1 14 6v6a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 12z" />
    </template>
    <template v-else-if="name === 'file'">
      <path d="M4 2h5.5L13 5.5V14H4z" />
      <path d="M9.5 2v3.5H13" />
    </template>
    <template v-else-if="name === 'close'">
      <path d="M4 4l8 8M12 4l-8 8" />
    </template>
    <template v-else-if="name === 'check'">
      <path d="M3 8.5l3.2 3.2L13 4.5" />
    </template>
    <template v-else-if="name === 'alert'">
      <path d="M8 2.2L14 13H2z" />
      <path d="M8 6.5v3.2M8 11.5h.01" />
    </template>
    <template v-else-if="name === 'tree'">
      <path d="M3 3h4M3 8h7M3 13h10" />
    </template>
  </svg>
</template>
