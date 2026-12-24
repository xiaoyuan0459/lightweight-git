<script setup lang="ts">
import { computed } from "vue";
import type { Icon } from "@icon-park/vue-next/es/runtime";
import Aiming from "@icon-park/vue-next/es/icons/Aiming";
import ArrowDown from "@icon-park/vue-next/es/icons/ArrowDown";
import ArrowLeft from "@icon-park/vue-next/es/icons/ArrowLeft";
import ArrowLeftDown from "@icon-park/vue-next/es/icons/ArrowLeftDown";
import ArrowRight from "@icon-park/vue-next/es/icons/ArrowRight";
import ArrowRightUp from "@icon-park/vue-next/es/icons/ArrowRightUp";
import ArrowUp from "@icon-park/vue-next/es/icons/ArrowUp";
import Attention from "@icon-park/vue-next/es/icons/Attention";
import BottomBar from "@icon-park/vue-next/es/icons/BottomBar";
import BranchTwo from "@icon-park/vue-next/es/icons/BranchTwo";
import Check from "@icon-park/vue-next/es/icons/Check";
import ConnectionPointTwo from "@icon-park/vue-next/es/icons/ConnectionPointTwo";
import ContrastView from "@icon-park/vue-next/es/icons/ContrastView";
import Copy from "@icon-park/vue-next/es/icons/Copy";
import Close from "@icon-park/vue-next/es/icons/Close";
import Delete from "@icon-park/vue-next/es/icons/Delete";
import DoubleDown from "@icon-park/vue-next/es/icons/DoubleDown";
import DoubleUp from "@icon-park/vue-next/es/icons/DoubleUp";
import Down from "@icon-park/vue-next/es/icons/Down";
import Download from "@icon-park/vue-next/es/icons/Download";
import Edit from "@icon-park/vue-next/es/icons/Edit";
import EndpointRound from "@icon-park/vue-next/es/icons/EndpointRound";
import FileText from "@icon-park/vue-next/es/icons/FileText";
import Filter from "@icon-park/vue-next/es/icons/Filter";
import FolderClose from "@icon-park/vue-next/es/icons/FolderClose";
import FolderCode from "@icon-park/vue-next/es/icons/FolderCode";
import Fork from "@icon-park/vue-next/es/icons/Fork";
import HamburgerButton from "@icon-park/vue-next/es/icons/HamburgerButton";
import History from "@icon-park/vue-next/es/icons/History";
import InboxIn from "@icon-park/vue-next/es/icons/InboxIn";
import InboxOut from "@icon-park/vue-next/es/icons/InboxOut";
import IndentRight from "@icon-park/vue-next/es/icons/IndentRight";
import Info from "@icon-park/vue-next/es/icons/Info";
import Key from "@icon-park/vue-next/es/icons/Key";
import ListCheckbox from "@icon-park/vue-next/es/icons/ListCheckbox";
import Lock from "@icon-park/vue-next/es/icons/Lock";
import MessageOne from "@icon-park/vue-next/es/icons/MessageOne";
import Moon from "@icon-park/vue-next/es/icons/Moon";
import More from "@icon-park/vue-next/es/icons/More";
import MoreOne from "@icon-park/vue-next/es/icons/MoreOne";
import Plus from "@icon-park/vue-next/es/icons/Plus";
import PreviewOpen from "@icon-park/vue-next/es/icons/PreviewOpen";
import Protect from "@icon-park/vue-next/es/icons/Protect";
import PullRequests from "@icon-park/vue-next/es/icons/PullRequests";
import Refresh from "@icon-park/vue-next/es/icons/Refresh";
import Remind from "@icon-park/vue-next/es/icons/Remind";
import Right from "@icon-park/vue-next/es/icons/Right";
import RightBar from "@icon-park/vue-next/es/icons/RightBar";
import Search from "@icon-park/vue-next/es/icons/Search";
import SettingTwo from "@icon-park/vue-next/es/icons/SettingTwo";
import SplitCells from "@icon-park/vue-next/es/icons/SplitCells";
import Star from "@icon-park/vue-next/es/icons/Star";
import SunOne from "@icon-park/vue-next/es/icons/SunOne";
import Switch from "@icon-park/vue-next/es/icons/Switch";
import TagOne from "@icon-park/vue-next/es/icons/TagOne";
import Terminal from "@icon-park/vue-next/es/icons/Terminal";
import TransferData from "@icon-park/vue-next/es/icons/TransferData";
import TreeDiagram from "@icon-park/vue-next/es/icons/TreeDiagram";
import Undo from "@icon-park/vue-next/es/icons/Undo";
import Unlock from "@icon-park/vue-next/es/icons/Unlock";
import Upload from "@icon-park/vue-next/es/icons/Upload";
import User from "@icon-park/vue-next/es/icons/User";
import ViewList from "@icon-park/vue-next/es/icons/ViewList";

export type IconName =
  | "brand"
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
  | "lock"
  | "unlock"
  | "upload"
  | "shield"
  | "feedback"
  | "pull-request";

const props = defineProps<{
  name: IconName;
  size?: number;
}>();

type CustomIconName = "brand" | "win-min" | "win-max" | "win-restore" | "win-close";
type IconParkName = Exclude<IconName, CustomIconName>;

const ICON_PARK_MAP: Record<IconParkName, Icon> = {
  menu: HamburgerButton,
  branch: BranchTwo,
  commit: EndpointRound,
  repo: FolderCode,
  fetch: Download,
  update: ArrowLeftDown,
  push: ArrowRightUp,
  refresh: Refresh,
  revert: Undo,
  shelve: InboxIn,
  stash: InboxOut,
  diff: ContrastView,
  changelist: ListCheckbox,
  "ref-tag": TagOne,
  tag: TagOne,
  search: Search,
  settings: SettingTwo,
  history: History,
  "expand-all": DoubleDown,
  "collapse-all": DoubleUp,
  "more-v": MoreOne,
  "more-h": More,
  locate: Aiming,
  eye: PreviewOpen,
  tree: TreeDiagram,
  filter: Filter,
  star: Star,
  "star-filled": Star,
  sun: SunOne,
  moon: Moon,
  folder: FolderClose,
  file: FileText,
  close: Close,
  add: Plus,
  check: Check,
  alert: Attention,
  "chevron-right": Right,
  "chevron-down": Down,
  console: Terminal,
  notifications: Remind,
  reformat: IndentRight,
  "side-by-side": SplitCells,
  unified: ViewList,
  swap: Switch,
  "arrow-left": ArrowLeft,
  "arrow-right": ArrowRight,
  "arrow-up": ArrowUp,
  "arrow-down": ArrowDown,
  "panel-right": RightBar,
  "panel-bottom": BottomBar,
  edit: Edit,
  trash: Delete,
  merge: Fork,
  rebase: ConnectionPointTwo,
  compare: TransferData,
  info: Info,
  copy: Copy,
  user: User,
  key: Key,
  lock: Lock,
  unlock: Unlock,
  upload: Upload,
  shield: Protect,
  feedback: MessageOne,
  "pull-request": PullRequests,
};

const iconSize = computed(() => props.size ?? 16);
const strokeWidth = computed(() => (iconSize.value <= 12 ? 4.2 : 3.8));
const iconParkComponent = computed(() =>
  props.name in ICON_PARK_MAP ? ICON_PARK_MAP[props.name as IconParkName] : null,
);
</script>

<template>
  <!-- Brand Mark: Lightweight Git dark rounded square + blue/green branch glyph -->
  <svg
    v-if="name === 'brand'"
    :width="iconSize"
    :height="iconSize"
    viewBox="0 0 16 16"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
    aria-hidden="true"
  >
    <defs>
      <linearGradient id="brand-mark-bg" x1="0" y1="0" x2="1" y2="1">
        <stop offset="0" stop-color="#262E40" />
        <stop offset="1" stop-color="#1F2534" />
      </linearGradient>
    </defs>
    <rect x="0.5" y="0.5" width="15" height="15" rx="3.2" fill="url(#brand-mark-bg)" stroke="#4C80E0" stroke-width="1" />
    <path d="M5.75 3.9V11.9" stroke="#5B9BF9" stroke-width="1.15" stroke-linecap="round" />
    <path d="M5.75 10.2L10.35 6.75" stroke="#6AAB73" stroke-width="1.15" stroke-linecap="round" />
    <circle cx="5.75" cy="3.85" r="1.45" fill="#F0F4FA" />
    <circle cx="5.75" cy="11.85" r="1.45" fill="#F0F4FA" />
    <circle cx="10.35" cy="6.4" r="1.45" fill="#7CD486" />
  </svg>

  <!-- Native Windows 11 crisp caption glyphs -->
  <svg
    v-else-if="name === 'win-min' || name === 'win-max' || name === 'win-restore' || name === 'win-close'"
    :width="iconSize"
    :height="iconSize"
    viewBox="0 0 16 16"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
    aria-hidden="true"
  >
    <rect v-if="name === 'win-min'" x="3" y="8" width="10" height="1" shape-rendering="crispEdges" fill="currentColor" />
    <rect
      v-else-if="name === 'win-max'"
      x="3.5"
      y="3.5"
      width="9"
      height="9"
      shape-rendering="crispEdges"
      stroke="currentColor"
      stroke-width="1"
    />
    <template v-else-if="name === 'win-restore'">
      <path fill-rule="evenodd" clip-rule="evenodd" shape-rendering="crispEdges" d="M5 3H13V11H10V10H12V4H6V6H5V3Z" fill="currentColor" />
      <path fill-rule="evenodd" clip-rule="evenodd" shape-rendering="crispEdges" d="M11 5H3V13H11V5ZM10 6H4V12H10V6Z" fill="currentColor" />
    </template>
    <template v-else-if="name === 'win-close'">
      <path d="M3.5 3.5L12.5 12.5M12.5 3.5L3.5 12.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" />
    </template>
  </svg>

  <component
    :is="iconParkComponent"
    v-else-if="iconParkComponent"
    :size="iconSize"
    :theme="name === 'star-filled' ? 'filled' : 'outline'"
    :fill="name === 'star-filled' ? '#F2C55C' : 'currentColor'"
    :stroke-width="strokeWidth"
    stroke-linecap="round"
    stroke-linejoin="round"
    class="ip-icon"
    aria-hidden="true"
  />
</template>

<style scoped>
.ip-icon,
:deep(.i-icon) {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  line-height: 0;
  vertical-align: middle;
  flex-shrink: 0;
}

.ip-icon :deep(svg),
:deep(.i-icon svg) {
  display: block;
}
</style>
