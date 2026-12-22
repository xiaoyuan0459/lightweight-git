<script setup lang="ts">
import { computed, ref } from "vue";
import {
  PopoverContent, PopoverPortal, PopoverRoot, PopoverTrigger,
  TooltipContent, TooltipPortal, TooltipRoot, TooltipTrigger,
} from "reka-ui";
import { markOverlayDismissed } from "../../utils/overlayGuard";

const props = withDefaults(defineProps<{
  open?: boolean;
  side?: "top" | "right" | "bottom" | "left";
  align?: "start" | "center" | "end";
  sideOffset?: number;
  width?: number | string;
  contentClass?: string;
  tooltip?: string;
  tooltipShortcut?: string;
  tooltipSide?: "top" | "right" | "bottom" | "left";
}>(), {
  open: undefined,
  side: "bottom",
  align: "start",
  sideOffset: 5,
  width: undefined,
  contentClass: undefined,
  tooltip: undefined,
  tooltipShortcut: undefined,
  tooltipSide: "top",
});

const emit = defineEmits<{
  "update:open": [value: boolean];
  "open-auto-focus": [event: Event];
}>();

const internalOpen = ref(false);
const isOpen = computed({
  get: () => (props.open !== undefined ? props.open : internalOpen.value),
  set: (val: boolean) => {
    internalOpen.value = val;
    emit("update:open", val);
  },
});

const widthCss = computed(() =>
  props.width === undefined ? undefined : typeof props.width === "number" ? `${props.width}px` : props.width,
);

const closePopover = () => { isOpen.value = false; };

function guardBranchContextMenu(event: Event) {
  const target = event.target as HTMLElement | null;
  if (target?.closest?.("[data-branch-ctx-menu]")) {
    event.preventDefault();
  }
}
</script>

<template>
  <PopoverRoot :open="isOpen" @update:open="isOpen = $event">
    <TooltipRoot v-if="tooltip" :disabled="isOpen">
      <TooltipTrigger as-child>
        <PopoverTrigger as-child>
          <slot name="trigger" :open="isOpen" />
        </PopoverTrigger>
      </TooltipTrigger>
      <TooltipPortal>
        <TooltipContent class="ui-tooltip" :side="tooltipSide" :side-offset="6" :collision-padding="8">
          <span>{{ tooltip }}</span>
          <kbd v-if="tooltipShortcut" class="ui-tooltip-kbd">{{ tooltipShortcut }}</kbd>
        </TooltipContent>
      </TooltipPortal>
    </TooltipRoot>

    <PopoverTrigger v-else as-child>
      <slot name="trigger" :open="isOpen" />
    </PopoverTrigger>

    <PopoverPortal>
      <PopoverContent
        :class="['ui-popover', contentClass]"
        :style="widthCss ? { '--ui-popover-width': widthCss } : undefined"
        :side="side"
        :align="align"
        :side-offset="sideOffset"
        :collision-padding="8"
        @open-auto-focus="emit('open-auto-focus', $event)"
        @pointer-down-outside="guardBranchContextMenu"
        @focus-outside="guardBranchContextMenu"
        @escape-key-down="markOverlayDismissed()"
      >
        <slot :open="isOpen" :close="closePopover" />
      </PopoverContent>
    </PopoverPortal>
  </PopoverRoot>
</template>
