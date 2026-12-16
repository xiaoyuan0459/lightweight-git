<script setup lang="ts">
import { computed, ref } from "vue";
import {
  DropdownMenuContent, DropdownMenuPortal, DropdownMenuRoot, DropdownMenuTrigger,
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

const closeMenu = () => { isOpen.value = false; };
</script>

<template>
  <DropdownMenuRoot :open="isOpen" @update:open="isOpen = $event">
    <TooltipRoot v-if="tooltip" :disabled="isOpen">
      <TooltipTrigger as-child>
        <DropdownMenuTrigger as-child>
          <slot name="trigger" :open="isOpen" />
        </DropdownMenuTrigger>
      </TooltipTrigger>
      <TooltipPortal>
        <TooltipContent class="ui-tooltip" :side="tooltipSide" :side-offset="6" :collision-padding="8">
          <span>{{ tooltip }}</span>
          <kbd v-if="tooltipShortcut" class="ui-tooltip-kbd">{{ tooltipShortcut }}</kbd>
        </TooltipContent>
      </TooltipPortal>
    </TooltipRoot>

    <DropdownMenuTrigger v-else as-child>
      <slot name="trigger" :open="isOpen" />
    </DropdownMenuTrigger>

    <DropdownMenuPortal>
      <DropdownMenuContent
        :class="['ui-menu', contentClass]"
        :style="widthCss ? { '--ui-menu-width': widthCss } : undefined"
        :side="side"
        :align="align"
        :side-offset="sideOffset"
        :collision-padding="8"
        loop
        @escape-key-down="markOverlayDismissed()"
      >
        <slot :open="isOpen" :close="closeMenu" />
      </DropdownMenuContent>
    </DropdownMenuPortal>
  </DropdownMenuRoot>
</template>
