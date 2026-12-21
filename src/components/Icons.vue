<script setup lang="ts">
export type IconName =
  | "rebased"
  | "menu"
  | "branch"
  | "commit"
  | "repo"
  | "fetch"
  | "update"
  | "push"
  | "refresh"
  | "revert"
  | "shelve"
  | "stash"
  | "diff"
  | "changelist"
  | "ref-tag"
  | "search"
  | "settings"
  | "history"
  | "expand-all"
  | "collapse-all"
  | "more-v"
  | "more-h"
  | "locate"
  | "eye"
  | "tree"
  | "filter"
  | "star"
  | "star-filled"
  | "sun"
  | "moon"
  | "folder"
  | "file"
  | "close"
  | "add"
  | "check"
  | "alert"
  | "chevron-right"
  | "chevron-down"
  | "console"
  | "notifications"
  | "reformat"
  | "side-by-side"
  | "unified"
  | "swap"
  | "arrow-left"
  | "arrow-right"
  | "arrow-up"
  | "arrow-down"
  | "panel-right"
  | "panel-bottom"
  | "tag"
  | "win-min"
  | "win-max"
  | "win-restore"
  | "win-close"
  | "edit"
  | "trash"
  | "merge"
  | "rebase"
  | "compare"
  | "info"
  | "copy"
  | "user"
  | "key"
  | "shield"
  | "feedback"
  | "pull-request";

defineProps<{
  name: IconName;
  size?: number;
}>();
</script>

<template>
  <svg
    :width="size ?? 16"
    :height="size ?? 16"
    viewBox="0 0 16 16"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
    aria-hidden="true"
  >
    <!-- Brand Mark: Rebased orange rounded square + graph glyph -->
    <template v-if="name === 'rebased'">
      <defs>
        <linearGradient id="rebased-brand-bg" x1="0" y1="1" x2="1" y2="0">
          <stop offset="0" stop-color="#FF7A1A" />
          <stop offset="0.55" stop-color="#FF5A00" />
          <stop offset="1" stop-color="#F23A00" />
        </linearGradient>
      </defs>
      <rect width="16" height="16" rx="3" fill="url(#rebased-brand-bg)" />
      <path d="M10.5 10.5L6 8L10.5 5.5L6 3V13" fill="none" stroke="#111111" stroke-width="1.05" stroke-linejoin="round" stroke-linecap="round" />
      <g fill="#111111">
        <circle cx="6" cy="3" r="1.65" />
        <circle cx="6" cy="8" r="1.65" />
        <circle cx="6" cy="13" r="1.65" />
        <circle cx="10.3" cy="5.5" r="1.65" />
        <circle cx="10.3" cy="10.5" r="1.65" />
      </g>
    </template>

    <template v-else-if="name === 'menu'">
      <path d="M2 3.5C2 3.22386 2.22386 3 2.5 3H13.5C13.7761 3 14 3.22386 14 3.5C14 3.77614 13.7761 4 13.5 4H2.5C2.22386 4 2 3.77614 2 3.5Z" fill="currentColor" />
      <path d="M2 7.5C2 7.22386 2.22386 7 2.5 7H13.5C13.7761 7 14 7.22386 14 7.5C14 7.77614 13.7761 8 13.5 8H2.5C2.22386 8 2 7.77614 2 7.5Z" fill="currentColor" />
      <path d="M2.5 11C2.22386 11 2 11.2239 2 11.5C2 11.7761 2.22386 12 2.5 12H13.5C13.7761 12 14 11.7761 14 11.5C14 11.2239 13.7761 11 13.5 11H2.5Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'branch'">
      <circle cx="4.5" cy="4" r="2" stroke="currentColor" stroke-width="1.15" />
      <path d="M4.5 11.5H8.5C9.60457 11.5 10.5 10.6046 10.5 9.5V8" stroke="currentColor" stroke-width="1.15" />
      <path d="M4.5 6.5L4.5 14" stroke="currentColor" stroke-width="1.15" stroke-linecap="round" stroke-linejoin="round" />
      <circle cx="10.5" cy="6" r="2" stroke="currentColor" stroke-width="1.15" />
    </template>

    <template v-else-if="name === 'commit'">
      <path fill-rule="evenodd" clip-rule="evenodd" d="M8 10C9.10457 10 10 9.10457 10 8C10 6.89543 9.10457 6 8 6C6.89543 6 6 6.89543 6 8C6 9.10457 6.89543 10 8 10ZM10.9585 7.5C10.7205 6.08114 9.4865 5 8 5C6.5135 5 5.27952 6.08114 5.04148 7.5H0.5C0.223858 7.5 0 7.72386 0 8C0 8.27614 0.223858 8.5 0.5 8.5H5.04148C5.27952 9.91886 6.5135 11 8 11C9.4865 11 10.7205 9.91886 10.9585 8.5H15.5C15.7761 8.5 16 8.27614 16 8C16 7.72386 15.7761 7.5 15.5 7.5H10.9585Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'repo'">
      <path fill-rule="evenodd" clip-rule="evenodd" d="M7.80265 4.71673L8.09379 5H13C13.5523 5 14 5.44772 14 6V11H15V6C15 4.89543 14.1046 4 13 4H8.5L6.73559 2.28327C6.5489 2.10163 6.29871 2 6.03823 2H2.75C1.7835 2 1 2.83574 1 3.86667V12.1333C1 13.1643 1.7835 14 2.75 14H3V13H2.75C2.3956 13 2 12.6738 2 12.1333V3.86667C2 3.32624 2.3956 3 2.75 3H6.03823L7.80265 4.71673Z" fill="currentColor" />
      <path fill-rule="evenodd" clip-rule="evenodd" d="M10.5 15C11.3284 15 12 14.3284 12 13.5C12 12.6716 11.3284 12 10.5 12C9.67157 12 9 12.6716 9 13.5C9 14.3284 9.67157 15 10.5 15ZM12.95 13C12.7184 11.8589 11.7095 11 10.5 11C9.29052 11 8.28164 11.8589 8.05001 13H5.5C5.22386 13 5 13.2239 5 13.5C5 13.7761 5.22386 14 5.5 14H8.05001C8.28164 15.1411 9.29052 16 10.5 16C11.7095 16 12.7184 15.1411 12.95 14H15.5C15.7761 14 16 13.7761 16 13.5C16 13.2239 15.7761 13 15.5 13H12.95Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'fetch'">
      <path d="M12.8536 3.14645C13.0488 3.34171 13.0488 3.65829 12.8536 3.85355L11.4393 5.26777C11.2441 5.46303 10.9275 5.46303 10.7322 5.26777C10.537 5.0725 10.537 4.75592 10.7322 4.56066L12.1464 3.14645C12.3417 2.95118 12.6583 2.95118 12.8536 3.14645Z" fill="currentColor" />
      <path d="M10.0251 5.97487C10.2204 6.17014 10.2204 6.48672 10.0251 6.68198L8.61091 8.09619C8.41565 8.29146 8.09907 8.29146 7.90381 8.09619C7.70854 7.90093 7.70854 7.58435 7.90381 7.38909L9.31802 5.97487C9.51328 5.77961 9.82986 5.77961 10.0251 5.97487Z" fill="currentColor" />
      <path d="M7.1967 8.8033C7.39196 8.99856 7.39196 9.31515 7.1967 9.51041L5.78249 10.9246C5.58722 11.1199 5.27064 11.1199 5.07538 10.9246C4.88012 10.7294 4.88012 10.4128 5.07538 10.2175L6.48959 8.8033C6.68485 8.60804 7.00144 8.60804 7.1967 8.8033Z" fill="currentColor" />
      <path d="M3.5 5C3.77614 5 4 5.22386 4 5.5V7.5C4 7.77614 3.77614 8 3.5 8C3.22386 8 3 7.77614 3 7.5V5.5C3 5.22386 3.22386 5 3.5 5Z" fill="currentColor" />
      <path d="M3.5 9C3.77614 9 4 9.22386 4 9.5V12H6.5C6.77614 12 7 12.2239 7 12.5C7 12.7761 6.77614 13 6.5 13H3.5C3.22386 13 3 12.7761 3 12.5V9.5C3 9.22386 3.22386 9 3.5 9Z" fill="currentColor" />
      <path d="M8 12.5C8 12.2239 8.22386 12 8.5 12H10.5C10.7761 12 11 12.2239 11 12.5C11 12.7761 10.7761 13 10.5 13H8.5C8.22386 13 8 12.7761 8 12.5Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'update'">
      <path fill-rule="evenodd" clip-rule="evenodd" d="M12.8536 3.85355C13.0488 3.65829 13.0488 3.34171 12.8536 3.14645C12.6583 2.95118 12.3417 2.95118 12.1464 3.14645L4 11.2929V5.5C4 5.22386 3.77614 5 3.5 5C3.22386 5 3 5.22386 3 5.5V12.5C3 12.5683 3.01368 12.6333 3.03844 12.6926C3.06171 12.7484 3.09556 12.8009 3.13998 12.847C3.14425 12.8514 3.1486 12.8557 3.15303 12.86C3.24295 12.9467 3.36525 13 3.5 13H10.5C10.7761 13 11 12.7761 11 12.5C11 12.2239 10.7761 12 10.5 12H4.70711L12.8536 3.85355Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'push'">
      <path fill-rule="evenodd" clip-rule="evenodd" d="M3.14643 12.1464C2.95117 12.3417 2.95117 12.6583 3.14643 12.8536C3.34169 13.0488 3.65827 13.0488 3.85353 12.8536L11.9999 4.70715V10.5C11.9999 10.7761 12.2238 11 12.4999 11C12.7761 11 12.9999 10.7761 12.9999 10.5V3.5C12.9999 3.22386 12.7761 3 12.4999 3H5.49994C5.2238 3 4.99994 3.22386 4.99994 3.5C4.99994 3.77614 5.2238 4 5.49994 4H11.2929L3.14643 12.1464Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'refresh'">
      <path d="M2.5 9V8C2.5 4.96243 4.96243 2.5 8 2.5C9.10679 2.5 10.1372 2.82692 11 3.38947" stroke="currentColor" stroke-width="1.1" stroke-linecap="round" />
      <path d="M5 12.6105C5.86278 13.1731 6.89321 13.5 8 13.5C11.0376 13.5 13.5 11.0376 13.5 8V7" stroke="currentColor" stroke-width="1.1" stroke-linecap="round" />
      <path d="M0.8 7.5L2.5 9.4L4.2 7.5" stroke="currentColor" stroke-width="1.1" stroke-linecap="round" stroke-linejoin="round" />
      <path d="M11.8 8.5L13.5 6.6L15.2 8.5" stroke="currentColor" stroke-width="1.1" stroke-linecap="round" stroke-linejoin="round" />
    </template>

    <template v-else-if="name === 'revert'">
      <path fill-rule="evenodd" clip-rule="evenodd" d="M5.85363 1.85355C6.04889 1.65829 6.04889 1.34171 5.85363 1.14645C5.65837 0.951184 5.34178 0.951184 5.14652 1.14645L1.64652 4.64645L1.29297 5L1.64652 5.35355L5.14652 8.85355C5.34178 9.04882 5.65837 9.04882 5.85363 8.85355C6.04889 8.65829 6.04889 8.34171 5.85363 8.14645L3.20718 5.5H10.5001C12.4331 5.5 14.0001 7.067 14.0001 9C14.0001 10.933 12.4331 12.5 10.5001 12.5H5.50008C5.22393 12.5 5.00008 12.7239 5.00008 13C5.00008 13.2761 5.22393 13.5 5.50008 13.5H10.5001C12.9854 13.5 15.0001 11.4853 15.0001 9C15.0001 6.51472 12.9854 4.5 10.5001 4.5H3.20718L5.85363 1.85355Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'shelve'">
      <path d="M4.64645 5.14645C4.45118 5.34171 4.45118 5.65829 4.64645 5.85355L7.64645 8.85355C7.84171 9.04882 8.15829 9.04882 8.35355 8.85355L11.3536 5.85355C11.5488 5.65829 11.5488 5.34171 11.3536 5.14645C11.1583 4.95118 10.8417 4.95118 10.6464 5.14645L8.5 7.29289V1.5C8.5 1.22386 8.27614 1 8 1C7.72386 1 7.5 1.22386 7.5 1.5V7.29289L5.35355 5.14645C5.15829 4.95118 4.84171 4.95118 4.64645 5.14645Z" fill="currentColor" />
      <path fill-rule="evenodd" clip-rule="evenodd" d="M4.77639 8.55279L5.5 10H10.5L11.2236 8.55279C11.393 8.214 11.7393 8 12.118 8H14C14.5523 8 15 8.44772 15 9V13C15 13.5523 14.5523 14 14 14H2C1.44772 14 1 13.5523 1 13V9C1 8.44772 1.44772 8 2 8H3.88197C4.26074 8 4.607 8.214 4.77639 8.55279ZM3.88197 9L4.88197 11H11.118L12.118 9H14V13H2V9H3.88197Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'stash'">
      <path d="M11.3536 4.85355C11.5488 4.65829 11.5488 4.34171 11.3536 4.14645L8.35355 1.14645C8.15829 0.951184 7.84171 0.951184 7.64645 1.14645L4.64645 4.14645C4.45118 4.34171 4.45118 4.65829 4.64645 4.85355C4.84171 5.04882 5.15829 5.04882 5.35355 4.85355L7.5 2.70711L7.5 8.5C7.5 8.77614 7.72386 9 8 9C8.27614 9 8.5 8.77614 8.5 8.5V2.70711L10.6464 4.85355C10.8417 5.04882 11.1583 5.04882 11.3536 4.85355Z" fill="currentColor" />
      <path fill-rule="evenodd" clip-rule="evenodd" d="M4.77639 8.55279L5.5 10H10.5L11.2236 8.55279C11.393 8.214 11.7393 8 12.118 8H14C14.5523 8 15 8.44772 15 9V13C15 13.5523 14.5523 14 14 14H2C1.44772 14 1 13.5523 1 13V9C1 8.44772 1.44772 8 2 8H3.88197C4.26074 8 4.607 8.214 4.77639 8.55279ZM4.60557 10.4472C4.77496 10.786 5.12123 11 5.5 11H10.5C10.8788 11 11.225 10.786 11.3944 10.4472L12.118 9H14V13H2V9H3.88197L4.60557 10.4472Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'diff'">
      <path fill-rule="evenodd" clip-rule="evenodd" d="M5.85355 8.14645C5.65829 7.95118 5.34171 7.95118 5.14645 8.14645C4.95118 8.34171 4.95118 8.65829 5.14645 8.85355L7.29289 11H0.5C0.223858 11 0 11.2239 0 11.5C0 11.7761 0.223858 12 0.5 12H7.29289L5.14645 14.1464C4.95118 14.3417 4.95118 14.6583 5.14645 14.8536C5.34171 15.0488 5.65829 15.0488 5.85355 14.8536L8.85355 11.8536L9.20711 11.5L8.85355 11.1464L5.85355 8.14645Z" fill="currentColor" />
      <path fill-rule="evenodd" clip-rule="evenodd" d="M10.1464 1.14645C10.3417 0.951184 10.6583 0.951184 10.8536 1.14645C11.0488 1.34171 11.0488 1.65829 10.8536 1.85355L8.70711 4H15.5C15.7761 4 16 4.22386 16 4.5C16 4.77614 15.7761 5 15.5 5H8.70711L10.8536 7.14645C11.0488 7.34171 11.0488 7.65829 10.8536 7.85355C10.6583 8.04882 10.3417 8.04882 10.1464 7.85355L7.14645 4.85355L6.79289 4.5L7.14645 4.14645L10.1464 1.14645Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'changelist'">
      <rect x="2.5" y="2.5" width="11" height="11" rx="1.5" stroke="currentColor" stroke-width="1.1" />
      <rect x="5" y="5" width="6" height="1" rx="0.5" fill="currentColor" />
      <rect x="5" y="7.5" width="6" height="1" rx="0.5" fill="currentColor" />
      <rect x="5" y="10" width="6" height="1" rx="0.5" fill="currentColor" />
    </template>

    <template v-else-if="name === 'ref-tag'">
      <path fill-rule="evenodd" clip-rule="evenodd" d="M7.70708 2.29289L1.29497 8.705C0.904444 9.09553 0.904444 9.72869 1.29497 10.1192L5.88075 14.705C6.27128 15.0955 6.90444 15.0955 7.29497 14.705L13.7071 8.29289C13.8946 8.10536 14 7.851 14 7.58579V3C14 2.44772 13.5523 2 13 2H8.41418C8.14897 2 7.89461 2.10536 7.70708 2.29289ZM2.00207 9.41211L8.41418 3H13V7.58579L6.58786 13.9979L2.00207 9.41211Z" fill="currentColor" />
      <circle cx="10" cy="6" r="1.4" stroke="currentColor" stroke-width="1" />
    </template>

    <template v-else-if="name === 'search'">
      <circle cx="7" cy="7" r="4.5" stroke="currentColor" stroke-width="1.2" />
      <path d="M10.2 10.2L13.5 13.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" />
    </template>

    <template v-else-if="name === 'settings'">
      <path fill-rule="evenodd" clip-rule="evenodd" d="M3.22655 4.36961C2.92233 4.76924 2.66735 5.20781 2.47037 5.67626L3.30992 7.0943C3.6406 7.65283 3.6406 8.34718 3.30992 8.9057L2.47037 10.3237C2.66736 10.7922 2.92233 11.2308 3.22656 11.6304L4.87261 11.6124C5.52165 11.6053 6.12297 11.9524 6.44133 12.5181L7.24899 13.953C7.49593 13.984 7.74792 14 8.00408 14C8.2602 14 8.51214 13.984 8.75904 13.9531L9.56671 12.5181C9.88507 11.9524 10.4864 11.6053 11.1354 11.6124L12.7816 11.6304C13.0858 11.2308 13.3408 10.7923 13.5377 10.3239L12.6981 8.9057C12.3674 8.34718 12.3674 7.65283 12.6981 7.0943L13.5377 5.67613C13.3408 5.20773 13.0858 4.76921 12.7816 4.36961L11.1354 4.38764C10.4864 4.39475 9.88507 4.04758 9.56671 3.48194L8.75904 2.04693C8.51214 2.01599 8.2602 2 8.00408 2C7.74792 2 7.49594 2.016 7.24899 2.04695L6.44133 3.48194C6.12297 4.04758 5.52165 4.39475 4.87261 4.38764L3.22655 4.36961ZM4.88356 3.3877C5.16752 3.39081 5.4306 3.23892 5.56988 2.99146L6.43817 1.44875C6.54914 1.25159 6.7401 1.1101 6.96387 1.07676C7.30327 1.0262 7.65062 1 8.00408 1C8.3575 1 8.7048 1.02619 9.04414 1.07674C9.26792 1.11007 9.45889 1.25157 9.56986 1.44873L10.4382 2.99146C10.5774 3.23892 10.8405 3.39081 11.1245 3.3877L12.8938 3.36832C13.1196 3.36585 13.3372 3.46012 13.4781 3.63661C13.9099 4.17766 14.2632 4.78416 14.5207 5.43884C14.6034 5.6491 14.5763 5.88489 14.4612 6.07931L13.5586 7.60376C13.4139 7.84811 13.4139 8.15189 13.5586 8.39625L14.4612 9.92069C14.5763 10.1151 14.6034 10.3509 14.5207 10.5612C14.2632 11.2158 13.9099 11.8223 13.4781 12.3634C13.3372 12.5399 13.1196 12.6342 12.8938 12.6317L11.1245 12.6123C10.8405 12.6092 10.5774 12.7611 10.4382 13.0085L9.56986 14.5513C9.45889 14.7484 9.26792 14.8899 9.04414 14.9233C8.7048 14.9738 8.3575 15 8.00408 15C7.65062 15 7.30327 14.9738 6.96387 14.9232C6.7401 14.8899 6.54914 14.7484 6.43817 14.5512L5.56988 13.0085C5.4306 12.7611 5.16752 12.6092 4.88356 12.6123L3.1144 12.6317C2.8886 12.6342 2.67096 12.5399 2.5301 12.3634C2.09822 11.8223 1.74489 11.2158 1.48738 10.561C1.40469 10.3508 1.43184 10.115 1.54695 9.92057L2.44942 8.39625C2.5941 8.15189 2.5941 7.84811 2.44942 7.60376L1.54695 6.07944C1.43184 5.88502 1.40469 5.64924 1.48738 5.43898C1.74489 4.78425 2.09822 4.1777 2.53009 3.63661C2.67096 3.46012 2.8886 3.36585 3.1144 3.36832L4.88356 3.3877ZM9.655 8.00001C9.655 8.91183 8.91582 9.65101 8.004 9.65101C7.09218 9.65101 6.353 8.91183 6.353 8.00001C6.353 7.08819 7.09218 6.34902 8.004 6.34902C8.91582 6.34902 9.655 7.08819 9.655 8.00001Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'history'">
      <circle cx="8" cy="8" r="6" stroke="currentColor" stroke-width="1.15" />
      <path d="M8 5V8L10.5 9.5" stroke="currentColor" stroke-width="1.15" stroke-linecap="round" stroke-linejoin="round" />
    </template>

    <template v-else-if="name === 'expand-all'">
      <path d="M4.5 5.5L8 2L11.5 5.5" stroke="currentColor" stroke-width="1.15" stroke-linecap="round" stroke-linejoin="round" />
      <path d="M4.5 10.5L8 14L11.5 10.5" stroke="currentColor" stroke-width="1.15" stroke-linecap="round" stroke-linejoin="round" />
    </template>

    <template v-else-if="name === 'collapse-all'">
      <path d="M4.5 2.5L8 6L11.5 2.5" stroke="currentColor" stroke-width="1.15" stroke-linecap="round" stroke-linejoin="round" />
      <path d="M4.5 13.5L8 10L11.5 13.5" stroke="currentColor" stroke-width="1.15" stroke-linecap="round" stroke-linejoin="round" />
    </template>

    <template v-else-if="name === 'more-v'">
      <circle cx="8" cy="3" r="1.1" fill="currentColor" />
      <circle cx="8" cy="8" r="1.1" fill="currentColor" />
      <circle cx="8" cy="13" r="1.1" fill="currentColor" />
    </template>

    <template v-else-if="name === 'more-h'">
      <circle cx="3" cy="8" r="1.1" fill="currentColor" />
      <circle cx="8" cy="8" r="1.1" fill="currentColor" />
      <circle cx="13" cy="8" r="1.1" fill="currentColor" />
    </template>

    <template v-else-if="name === 'locate'">
      <path fill-rule="evenodd" clip-rule="evenodd" d="M8.5 5V2.02054C11.4149 2.26101 13.739 4.5851 13.9795 7.5H11C10.7239 7.5 10.5 7.72386 10.5 8C10.5 8.27614 10.7239 8.5 11 8.5H13.9795C13.739 11.4149 11.4149 13.739 8.5 13.9795V11C8.5 10.7239 8.27614 10.5 8 10.5C7.72386 10.5 7.5 10.7239 7.5 11V13.9795C4.5851 13.739 2.26101 11.4149 2.02054 8.5H5C5.27614 8.5 5.5 8.27614 5.5 8C5.5 7.72386 5.27614 7.5 5 7.5H2.02054C2.26101 4.5851 4.5851 2.26101 7.5 2.02054V5C7.5 5.27614 7.72386 5.5 8 5.5C8.27614 5.5 8.5 5.27614 8.5 5ZM1 8C1 4.13401 4.13401 1 8 1C11.866 1 15 4.13401 15 8C15 11.866 11.866 15 8 15C4.13401 15 1 11.866 1 8Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'eye'">
      <circle cx="8" cy="8" r="2.3" stroke="currentColor" stroke-width="1.1" />
      <path d="M3.34803 11.4645C2.03281 10.5496 1.01443 9.31863 0.529751 8C1.01443 6.68137 2.03281 5.45039 3.34803 4.53545C4.71396 3.58524 6.36604 3 8 3C9.63396 3 11.286 3.58524 12.652 4.53545C13.9672 5.45039 14.9856 6.68137 15.4702 8C14.9856 9.31863 13.9672 10.5496 12.652 11.4645C11.286 12.4148 9.63396 13 8 13C6.36604 13 4.71396 12.4148 3.34803 11.4645Z" stroke="currentColor" stroke-width="1.1" />
    </template>

    <template v-else-if="name === 'tree'">
      <path d="M11.9091 3.50552L12.0543 3.66053H14C14.2818 3.66053 14.5102 3.88895 14.5102 4.17073V6.90732C14.5102 7.31554 14.2421 7.5102 14.0667 7.5102H8.93333C8.75795 7.5102 8.4898 7.31554 8.4898 6.90732V3.09268C8.4898 2.68446 8.75795 2.4898 8.93333 2.4898H10.9226C10.9452 2.4898 10.9668 2.49915 10.9822 2.51563L11.9091 3.50552Z" stroke="currentColor" stroke-width="1" />
      <path d="M11.9091 11.5055L12.0543 11.6605H14C14.2818 11.6605 14.5102 11.889 14.5102 12.1707V14.9073C14.5102 15.3155 14.2421 15.5102 14.0667 15.5102H8.93333C8.75795 15.5102 8.4898 15.3155 8.4898 14.9073V11.0927C8.4898 10.6845 8.75795 10.4898 8.93333 10.4898H10.9226C10.9452 10.4898 10.9668 10.4991 10.9822 10.5156L11.9091 11.5055Z" stroke="currentColor" stroke-width="1" />
      <path d="M1.5 1.5V4.5M1.5 4.5H6.5M1.5 4.5V12C1.5 12.2761 1.72386 12.5 2 12.5H6.5" stroke="currentColor" stroke-width="1.1" stroke-linecap="round" />
    </template>

    <template v-else-if="name === 'filter'">
      <path d="M13.5 2.5H2.5L6.5 7.5V14L9.5 12V7.5L13.5 2.5Z" stroke="currentColor" stroke-width="1.1" stroke-linejoin="round" />
    </template>

    <template v-else-if="name === 'star'">
      <path fill-rule="evenodd" clip-rule="evenodd" d="M7.99982 2.073C8.20178 2.073 8.38392 2.1945 8.46148 2.38098L9.93122 5.91466L13.7461 6.2205C13.9474 6.23664 14.1193 6.37231 14.1817 6.56439C14.2441 6.75647 14.1848 6.96723 14.0314 7.09862L11.1249 9.58839L12.0129 13.3111C12.0597 13.5075 11.9838 13.7129 11.8204 13.8316C11.657 13.9503 11.4383 13.9591 11.2659 13.8538L7.99982 11.8589L4.73373 13.8538C4.56138 13.9591 4.34261 13.9503 4.17921 13.8316C4.01582 13.7129 3.93989 13.5075 3.98675 13.3111L4.87475 9.58839L1.9682 7.09862C1.81482 6.96723 1.75554 6.75647 1.81795 6.56439C1.88036 6.37231 2.0522 6.23664 2.25352 6.2205L6.06842 5.91466L7.53816 2.38098C7.61572 2.1945 7.79785 2.073 7.99982 2.073ZM7.99982 3.87498L6.87446 6.58067C6.80245 6.75379 6.63965 6.87207 6.45275 6.88705L3.53173 7.12123L5.75724 9.02762C5.89964 9.14959 5.96182 9.34098 5.91832 9.52336L5.23839 12.3738L7.73919 10.8463C7.8992 10.7486 8.10044 10.7486 8.26045 10.8463L10.7612 12.3738L10.0813 9.52336C10.0378 9.34098 10.1 9.14959 10.2424 9.02762L12.4679 7.12123L9.54688 6.88705C9.35999 6.87207 9.19718 6.75379 9.12518 6.58067L7.99982 3.87498Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'star-filled'">
      <path fill-rule="evenodd" clip-rule="evenodd" d="M8.46197 2.38123C8.38441 2.19475 8.20227 2.07324 8.00031 2.07324C7.79834 2.07324 7.61621 2.19475 7.53865 2.38123L6.06891 5.9149L2.25401 6.22074C2.05269 6.23688 1.88085 6.37255 1.81844 6.56463C1.75603 6.75671 1.8153 6.96748 1.96869 7.09887L4.87524 9.58864L3.98724 13.3113C3.94038 13.5078 4.01631 13.7131 4.1797 13.8319C4.3431 13.9506 4.56186 13.9593 4.73422 13.854L8.00031 11.8591L11.2664 13.854C11.4387 13.9593 11.6575 13.9506 11.8209 13.8319C11.9843 13.7131 12.0602 13.5078 12.0134 13.3113L11.1254 9.58864L14.0319 7.09887C14.1853 6.96748 14.2446 6.75671 14.1822 6.56463C14.1198 6.37255 13.9479 6.23688 13.7466 6.22074L9.9317 5.9149L8.46197 2.38123Z" fill="#F2C55C" />
    </template>

    <template v-else-if="name === 'sun'">
      <circle cx="8" cy="8" r="2.8" stroke="currentColor" stroke-width="1.2" />
      <path d="M8 1.8v1.4M8 12.8v1.4M1.8 8h1.4M12.8 8h1.4M3.6 3.6l1 1M11.4 11.4l1 1M12.4 3.6l-1 1M4.6 11.4l-1 1" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" />
    </template>

    <template v-else-if="name === 'moon'">
      <path d="M12.5 9.8A5 5 0 0 1 6.2 3.5a5.2 5.2 0 1 0 6.3 6.3z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" />
    </template>

    <template v-else-if="name === 'folder'">
      <path d="M8.10584 4.34613L8.25344 4.5H13C13.8284 4.5 14.5 5.17157 14.5 6V12.1333C14.5 12.9529 13.932 13.5 13.3667 13.5H2.63333C2.06804 13.5 1.5 12.9529 1.5 12.1333V3.86667C1.5 3.04707 2.06804 2.5 2.63333 2.5H6.1217C6.25792 2.5 6.38824 2.55557 6.48253 2.65387L8.10584 4.34613Z" fill="currentColor" fill-opacity="0.14" stroke="currentColor" stroke-width="1.05" />
    </template>

    <template v-else-if="name === 'file'">
      <path fill-rule="evenodd" clip-rule="evenodd" d="M11 1H7.91421C7.51639 1 7.13486 1.15803 6.85355 1.43934L3.43934 4.85355C3.15804 5.13486 3 5.51639 3 5.91421V13C3 14.1046 3.89543 15 5 15H11C12.1046 15 13 14.1046 13 13V3C13 1.89543 12.1046 1 11 1ZM4 13C4 13.5523 4.44772 14 5 14H11C11.5523 14 12 13.5523 12 13V3C12 2.44772 11.5523 2 11 2H8V4.5C8 5.32843 7.32843 6 6.5 6H4V13ZM4.70711 5L7 2.70711V4.5C7 4.77614 6.77614 5 6.5 5H4.70711Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'close'">
      <path fill-rule="evenodd" clip-rule="evenodd" d="M11.4939 4.48784C11.3002 4.28007 10.9724 4.27548 10.7729 4.47775L8.00074 7.28849L5.22871 4.47788C5.02922 4.27561 4.70143 4.2802 4.50768 4.48797C4.32506 4.68382 4.32933 4.98882 4.51736 5.17947L7.29908 7.99991L4.51756 10.8201C4.32953 11.0108 4.32526 11.3158 4.50788 11.5116C4.70163 11.7194 5.02942 11.724 5.22892 11.5217L8.00074 8.71133L10.7727 11.5219C10.9722 11.7241 11.3 11.7196 11.4937 11.5118C11.6764 11.3159 11.6721 11.0109 11.484 10.8203L8.7024 7.99991L11.4843 5.17934C11.6723 4.98869 11.6766 4.68368 11.4939 4.48784Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'add'">
      <path fill-rule="evenodd" clip-rule="evenodd" d="M7.5 1C7.77614 1 8 1.22386 8 1.5V7H13.5C13.7761 7 14 7.22386 14 7.5C14 7.77614 13.7761 8 13.5 8H8V13.5C8 13.7761 7.77614 14 7.5 14C7.22386 14 7 13.7761 7 13.5V8H1.5C1.22386 8 1 7.77614 1 7.5C1 7.22386 1.22386 7 1.5 7H7V1.5C7 1.22386 7.22386 1 7.5 1Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'check'">
      <path d="M2.5 8.25L6 11.75L13.5 4.25" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" />
    </template>

    <template v-else-if="name === 'alert'">
      <path fill-rule="evenodd" clip-rule="evenodd" d="M7.17283 2.48224L2.14605 11.3566C1.73052 12.0902 2.26023 12.9996 3.10308 12.9996H12.8956C13.7385 12.9996 14.2682 12.0902 13.8526 11.3566L8.82587 2.48224C8.46196 1.83979 7.53673 1.8398 7.17283 2.48224ZM1.27603 10.8634L6.3028 1.98903C7.04977 0.670323 8.94893 0.670326 9.69589 1.98903L14.7227 10.8634C15.516 12.2639 14.5047 14 12.8956 14H3.10308C1.494 14 0.482737 12.2639 1.27603 10.8634Z" fill="currentColor" />
      <path d="M9 5C9 4.44772 8.55228 4 8 4C7.44772 4 7 4.44772 7 5V8C7 8.55229 7.44772 9 8 9C8.55229 9 9 8.55228 9 8V5Z" fill="currentColor" />
      <circle cx="8" cy="11" r="1" fill="currentColor" />
    </template>

    <template v-else-if="name === 'chevron-right'">
      <path d="M6 11.5L9.5 8L6 4.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" />
    </template>

    <template v-else-if="name === 'chevron-down'">
      <path d="M11.5 6.25L8 9.75L4.5 6.25" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" />
    </template>

    <template v-else-if="name === 'console'">
      <rect x="2" y="2.5" width="12" height="11" rx="1.5" stroke="currentColor" stroke-width="1.15" />
      <path d="M4.5 6L6.8 8L4.5 10" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" />
      <path d="M8 10.5H11.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" />
    </template>

    <template v-else-if="name === 'notifications'">
      <path d="M6.95674 14.4579H9.04941C8.99287 14.5871 8.91235 14.7059 8.81068 14.8076C8.59649 15.0218 8.30599 15.1421 8.00308 15.1421C7.70016 15.1421 7.40966 15.0218 7.19547 14.8076C7.0938 14.7059 7.01329 14.5871 6.95674 14.4579Z" stroke="currentColor" stroke-width="0.95" />
      <path d="M3.9472 8.2236C3.98191 8.15418 3.99999 8.07762 3.99999 8V6C3.99999 4.29256 4.57108 3.18513 5.32407 2.50006C6.0881 1.80496 7.08663 1.50196 8.00113 1.50001H8.00892C8.92327 1.50196 9.91901 1.80486 10.6804 2.49958C11.431 3.1844 12 4.2919 12 6V8C12 8.07762 12.0181 8.15418 12.0528 8.2236L13.8492 11.8164C14.0062 12.1305 13.7779 12.5 13.4267 12.5H2.57326C2.22214 12.5 1.99376 12.1305 2.15079 11.8164L3.9472 8.2236Z" stroke="currentColor" stroke-width="1.05" stroke-linejoin="round" />
    </template>

    <template v-else-if="name === 'reformat'">
      <rect x="2" y="12" width="12" height="1" rx="0.5" fill="currentColor" />
      <rect x="6" y="6" width="8" height="1" rx="0.5" fill="currentColor" />
      <rect x="6" y="9" width="8" height="1" rx="0.5" fill="currentColor" />
      <rect x="2" y="3" width="12" height="1" rx="0.5" fill="currentColor" />
      <path d="M2.8 6.1C2.64849 5.98637 2.44579 5.96809 2.27639 6.05279C2.107 6.13749 2 6.31062 2 6.5V9.5C2 9.68939 2.107 9.86252 2.27639 9.94722C2.44579 10.0319 2.64849 10.0136 2.8 9.9L4.8 8.4C4.9259 8.30558 5 8.15738 5 8C5 7.84262 4.9259 7.69443 4.8 7.6L2.8 6.1Z" fill="var(--accent-text)" />
    </template>

    <template v-else-if="name === 'side-by-side'">
      <path fill-rule="evenodd" clip-rule="evenodd" d="M8.5 3H12C12.5523 3 13 3.44772 13 4V12C13 12.5523 12.5523 13 12 13H8.5V3ZM7.5 2H12C13.1046 2 14 2.89543 14 4V12C14 13.1046 13.1046 14 12 14H4C2.89543 14 2 13.1046 2 12V4C2 2.89543 2.89543 2 4 2H7.5ZM7.5 13H4C3.44772 13 3 12.5523 3 12V4C3 3.44772 3.44772 3 4 3H7.5V13Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'unified'">
      <path d="M12.204 2.011C13.213 2.113 14 2.964 14 4V12L13.989 12.204C13.894 13.146 13.146 13.894 12.204 13.989L12 14H4C2.964 14 2.113 13.213 2.011 12.204L2 12V4C2 2.895 2.895 2 4 2H12L12.204 2.011ZM4 3C3.448 3 3 3.448 3 4V12C3 12.552 3.448 13 4 13H12C12.552 13 13 12.552 13 12V4C13 3.448 12.552 3 12 3H4Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'swap'">
      <path d="M3 7C3 4.23858 5.23858 2 8 2C8.27614 2 8.5 1.77614 8.5 1.5C8.5 1.22386 8.27614 1 8 1C4.68629 1 2 3.68629 2 7V7.29289L0.85355 6.14645C0.65829 5.95118 0.34171 5.95118 0.14645 6.14645C-0.04882 6.34171 -0.04882 6.65829 0.14645 6.85355L2.14645 8.85355C2.34171 9.04882 2.65829 9.04882 2.85355 8.85355L4.85355 6.85355C5.04882 6.65829 5.04882 6.34171 4.85355 6.14645C4.65829 5.95118 4.34171 5.95118 4.14645 6.14645L3 7.29289V7Z" fill="currentColor" />
      <path d="M8 15C7.72386 15 7.5 14.7761 7.5 14.5C7.5 14.2239 7.72386 14 8 14C10.7614 14 13 11.7614 13 9V8.70711L11.8536 9.85355C11.6583 10.0488 11.3417 10.0488 11.1464 9.85355C10.9512 9.65829 10.9512 9.34171 11.1464 9.14645L13.1464 7.14645C13.3417 6.95118 13.6583 6.95118 13.8536 7.14645L15.8536 9.14645C16.0488 9.34171 16.0488 9.65829 15.8536 9.85355C15.6583 10.0488 15.3417 10.0488 15.1464 9.85355L14 8.70711V9C14 12.3137 11.3137 15 8 15Z" fill="currentColor" />
      <path fill-rule="evenodd" clip-rule="evenodd" d="M10 2C10 1.44772 10.4477 1 11 1H14C14.5523 1 15 1.44772 15 2V5C15 5.55228 14.5523 6 14 6H11C10.4477 6 10 5.55228 10 5V2ZM11 2H14V5H11V2Z" fill="currentColor" />
      <path fill-rule="evenodd" clip-rule="evenodd" d="M1 11C1 10.4477 1.44772 10 2 10H5C5.55228 10 6 10.4477 6 11V14C6 14.5523 5.55228 15 5 15H2C1.44772 15 1 14.5523 1 14V11ZM2 11H5V14H2V11Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'arrow-left'">
      <path fill-rule="evenodd" clip-rule="evenodd" d="M6.3464 3.64645C6.54166 3.45118 6.85824 3.45118 7.0535 3.64645C7.24877 3.84171 7.24877 4.15829 7.0535 4.35355L3.90352 7.50354H13.5035C13.7797 7.50354 14.0035 7.7274 14.0035 8.00354C14.0035 8.27968 13.7797 8.50354 13.5035 8.50354H3.91059L7.05351 11.6464C7.24877 11.8417 7.24877 12.1583 7.05351 12.3536C6.85824 12.5488 6.54166 12.5488 6.3464 12.3536L1.99284 8L2.3464 7.64645L6.3464 3.64645Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'arrow-right'">
      <path fill-rule="evenodd" clip-rule="evenodd" d="M9.65355 12.3536C9.45829 12.5488 9.14171 12.5488 8.94645 12.3536C8.75118 12.1583 8.75118 11.8417 8.94645 11.6464L12.0894 8.50354H2.49646C2.22032 8.50354 1.99646 8.27968 1.99646 8.00354C1.99646 7.7274 2.22032 7.50354 2.49646 7.50354H12.0964L8.94645 4.35355C8.75118 4.15829 8.75118 3.84171 8.94645 3.64645C9.14171 3.45118 9.45829 3.45118 9.65355 3.64645L14.0071 8L13.6536 8.35355L9.65355 12.3536Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'arrow-up'">
      <path fill-rule="evenodd" clip-rule="evenodd" d="M12.3536 6.34645C12.5488 6.54171 12.5488 6.85829 12.3536 7.05355C12.1583 7.24882 11.8417 7.24882 11.6464 7.05355L8.5 3.9071V13.5071C8.5 13.7832 8.27614 14.0071 8 14.0071C7.72386 14.0071 7.5 13.7832 7.5 13.5071V3.90711L4.35355 7.05355C4.15829 7.24882 3.84171 7.24882 3.64645 7.05355C3.45118 6.85829 3.45118 6.54171 3.64645 6.34645L8 1.99289L8.35355 2.34644L12.3536 6.34645Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'arrow-down'">
      <path fill-rule="evenodd" clip-rule="evenodd" d="M12.3536 9.65355C12.5488 9.45829 12.5488 9.14171 12.3536 8.94645C12.1583 8.75118 11.8417 8.75118 11.6464 8.94645L8.5 12.0929V2.5C8.5 2.22386 8.27614 2 8 2C7.72386 2 7.5 2.22386 7.5 2.5V12.0929L4.35355 8.94645C4.15829 8.75118 3.84171 8.75118 3.64645 8.94645C3.45118 9.14171 3.45118 9.45829 3.64645 9.65355L8 14.0071L8.35355 13.6536L12.3536 9.65355Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'panel-right'">
      <path fill-rule="evenodd" clip-rule="evenodd" d="M8.5 3H12C12.5523 3 13 3.44772 13 4V12C13 12.5523 12.5523 13 12 13H8.5V3ZM7.5 2H12C13.1046 2 14 2.89543 14 4V12C14 13.1046 13.1046 14 12 14H4C2.89543 14 2 13.1046 2 12V4C2 2.89543 2.89543 2 4 2H7.5ZM7.5 13H4C3.44772 13 3 12.5523 3 12V4C3 3.44772 3.44772 3 4 3H7.5V13Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'panel-bottom'">
      <path fill-rule="evenodd" clip-rule="evenodd" d="M4 3H12C12.5523 3 13 3.44772 13 4V7.5H3V4C3 3.44772 3.44772 3 4 3ZM2 8.5V4C2 2.89543 2.89543 2 4 2H12C13.1046 2 14 2.89543 14 4V12C14 13.1046 13.1046 14 12 14H4C2.89543 14 2 13.1046 2 12V8.5ZM13 8.5V12C13 12.5523 12.5523 13 12 13H4C3.44772 13 3 12.5523 3 12V8.5H13Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'tag'">
      <path d="M6.36812 4.9736C6.62969 4.77016 6.67681 4.39319 6.47337 4.13163C6.26992 3.87006 5.89296 3.82294 5.63139 4.02638L0.522461 7.99999L5.63139 11.9736C5.89296 12.177 6.26992 12.1299 6.47337 11.8684C6.67681 11.6068 6.62969 11.2298 6.36812 11.0264L2.47705 7.99999L6.36812 4.9736Z" fill="currentColor" />
      <path d="M9.63139 4.9736C9.36983 4.77016 9.3227 4.39319 9.52615 4.13163C9.72959 3.87006 10.1066 3.82294 10.3681 4.02638L15.4771 7.99999L10.3681 11.9736C10.1066 12.177 9.72959 12.1299 9.52615 11.8684C9.3227 11.6068 9.36983 11.2298 9.63139 11.0264L13.5225 7.99999L9.63139 4.9736Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'win-min'">
      <rect x="3" y="8" width="10" height="1" fill="currentColor" />
    </template>

    <template v-else-if="name === 'win-max'">
      <rect x="3.5" y="3.5" width="9" height="9" stroke="currentColor" stroke-width="1" />
    </template>

    <template v-else-if="name === 'win-restore'">
      <path fill-rule="evenodd" clip-rule="evenodd" d="M5 3H13V11H10V10H12V4H6V6H5V3Z" fill="currentColor" />
      <path fill-rule="evenodd" clip-rule="evenodd" d="M11 5H3V13H11V5ZM10 6H4V12H10V6Z" fill="currentColor" />
    </template>

    <template v-else-if="name === 'win-close'">
      <rect x="3.75781" y="3.05029" width="13" height="1" transform="rotate(45 3.75781 3.05029)" fill="currentColor" />
      <rect width="13" height="1" transform="matrix(-0.707107 0.707107 0.707107 0.707107 12.2432 3.05029)" fill="currentColor" />
    </template>

    <template v-else-if="name === 'edit'">
      <path d="M9.9 3.1a1.4 1.4 0 0 1 2 0l1 1a1.4 1.4 0 0 1 0 2L6 13l-3.2.7.7-3.2 6.4-7.4Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" />
      <path d="M9.2 3.9l2.9 2.9" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" />
    </template>

    <template v-else-if="name === 'trash'">
      <path d="M2.8 4.4h10.4M6.2 4.4V2.9h3.6v1.5M4.3 4.4l.5 8.1c.04.6.54 1.1 1.15 1.1h4.1c.61 0 1.11-.5 1.15-1.1l.5-8.1M6.6 6.8v4.1M9.4 6.8v4.1" stroke="currentColor" stroke-width="1.15" stroke-linecap="round" stroke-linejoin="round" />
    </template>

    <template v-else-if="name === 'merge'">
      <circle cx="4" cy="3.6" r="1.7" stroke="currentColor" stroke-width="1.15" />
      <circle cx="4" cy="12.4" r="1.7" stroke="currentColor" stroke-width="1.15" />
      <circle cx="12" cy="8" r="1.7" stroke="currentColor" stroke-width="1.15" />
      <path d="M4 5.3v5.4M4 5.3c0 2.4 2.3 2.7 4.3 2.7h2" stroke="currentColor" stroke-width="1.15" stroke-linecap="round" />
    </template>

    <template v-else-if="name === 'rebase'">
      <circle cx="3.6" cy="12.2" r="1.5" stroke="currentColor" stroke-width="1.15" />
      <circle cx="12.4" cy="3.8" r="1.5" stroke="currentColor" stroke-width="1.15" />
      <path d="M3.6 10.7V6.2c0-1.4 1-2.4 2.4-2.4h2.2M12.4 5.3v4.5c0 1.4-1 2.4-2.4 2.4H7.8" stroke="currentColor" stroke-width="1.15" stroke-linecap="round" />
      <path d="M8.2 2.4l1.6 1.4-1.6 1.4M7.8 13.6L6.2 12.2l1.6-1.4" stroke="currentColor" stroke-width="1.15" stroke-linecap="round" stroke-linejoin="round" />
    </template>

    <template v-else-if="name === 'info'">
      <circle cx="8" cy="8" r="6" stroke="currentColor" stroke-width="1.2" />
      <path d="M8 7.2v4" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" />
      <circle cx="8" cy="4.9" r="0.75" fill="currentColor" />
    </template>

    <template v-else-if="name === 'copy'">
      <rect x="5.2" y="5.2" width="8" height="8.2" rx="1.2" stroke="currentColor" stroke-width="1.15" />
      <path d="M10.4 3.2H3.9C3.3 3.2 2.8 3.7 2.8 4.3v6.5" stroke="currentColor" stroke-width="1.15" stroke-linecap="round" />
    </template>

    <template v-else-if="name === 'compare'">
      <rect x="2.2" y="2.6" width="5" height="10.8" rx="1" stroke="currentColor" stroke-width="1.15" />
      <rect x="8.8" y="2.6" width="5" height="10.8" rx="1" stroke="currentColor" stroke-width="1.15" />
      <path d="M5.8 8h4.4M8.6 6.4L10.2 8l-1.6 1.6" stroke="currentColor" stroke-width="1.15" stroke-linecap="round" stroke-linejoin="round" />
    </template>

    <template v-else-if="name === 'user'">
      <circle cx="8" cy="5.2" r="2.5" stroke="currentColor" stroke-width="1.2" />
      <path d="M3 13.4c.5-2.3 2.5-3.6 5-3.6s4.5 1.3 5 3.6" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" />
    </template>

    <template v-else-if="name === 'key'">
      <circle cx="5.5" cy="8" r="2.6" stroke="currentColor" stroke-width="1.2" />
      <path d="M8.1 8h5.4M11.6 8v2.1M13.5 8v1.6" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" />
    </template>

    <template v-else-if="name === 'feedback'">
      <path d="M3.5 2.25h9a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H7L3.5 14.5v-2.25a2 2 0 0 1-2-2v-6a2 2 0 0 1 2-2Z" stroke="currentColor" stroke-linejoin="round" stroke-width="1.3" />
      <path d="M8 4.8v2.7" stroke="currentColor" stroke-width="1.45" stroke-linecap="round" />
      <circle cx="8" cy="9.7" r=".8" fill="currentColor" />
    </template>

    <template v-else-if="name === 'shield'">
      <path d="M8 2.1l4.8 1.8v3.7c0 3-2 5.4-4.8 6.3-2.8-.9-4.8-3.3-4.8-6.3V3.9L8 2.1z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" />
      <path d="M6.1 8l1.3 1.4 2.6-2.7" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" />
    </template>

    <template v-else-if="name === 'pull-request'">
      <circle cx="4.4" cy="3.8" r="1.6" stroke="currentColor" stroke-width="1.2" />
      <circle cx="4.4" cy="12.2" r="1.6" stroke="currentColor" stroke-width="1.2" />
      <circle cx="11.8" cy="12.2" r="1.6" stroke="currentColor" stroke-width="1.2" />
      <path d="M4.4 5.4v5.2M11.8 10.6V6.2c0-1.4-1-2.4-2.4-2.4H7.6" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" />
      <path d="M8.8 2.4L7.2 3.8l1.6 1.4" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" />
    </template>
  </svg>
</template>
