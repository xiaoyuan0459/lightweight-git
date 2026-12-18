<script setup lang="ts">
import { computed } from "vue";
import {
  DialogClose, DialogContent, DialogDescription, DialogOverlay, DialogPortal, DialogRoot, DialogTitle,
} from "reka-ui";
import { markOverlayDismissed } from "../../utils/overlayGuard";
import Icons from "../Icons.vue";

const props = withDefaults(defineProps<{
  open?: boolean;
  title?: string;
  description?: string;
  width?: number | string;
  height?: number | string;
  preventEscape?: boolean;
  noBodyPadding?: boolean;
  zIndex?: number;
}>(), {
  open: true,
  title: "",
  description: undefined,
  width: 560,
  height: undefined,
  preventEscape: false,
  noBodyPadding: false,
  zIndex: undefined,
});

const emit = defineEmits<{
  close: [];
}>();

const dialogVars = computed(() => {
  const vars: Record<string, string> = {
    "--dialog-w": typeof props.width === "number" ? `${props.width}px` : props.width,
  };
  if (props.height !== undefined) {
    vars["--dialog-h"] = typeof props.height === "number" ? `min(${props.height}px, calc(100vh - 48px))` : props.height;
  }
  if (props.zIndex !== undefined) {
    vars["z-index"] = String(props.zIndex);
  }
  return vars;
});

const overlayStyle = computed(() => (props.zIndex !== undefined ? { zIndex: String(props.zIndex) } : undefined));

function onOpenChange(nextOpen: boolean) {
  if (!nextOpen) emit("close");
}

function onEscapeKeyDown(event: KeyboardEvent) {
  if (props.preventEscape) {
    event.preventDefault();
    return;
  }
  markOverlayDismissed();
}
</script>

<template>
  <DialogRoot :open="open" @update:open="onOpenChange">
    <DialogPortal>
      <DialogOverlay class="ui-dialog-overlay" :style="overlayStyle" />
      <DialogContent
        class="ui-dialog-content"
        :style="dialogVars"
        @escape-key-down="onEscapeKeyDown"
      >
        <div class="modal-head">
          <DialogTitle as="h3">
            <slot name="title">{{ title }}</slot>
          </DialogTitle>
          <DialogClose as-child>
            <button type="button" class="icon-btn" aria-label="关闭">
              <Icons name="close" :size="14" />
            </button>
          </DialogClose>
        </div>

        <DialogDescription class="sr-only">
          {{ description || title || "对话框" }}
        </DialogDescription>

        <slot name="subheader" />

        <div :class="noBodyPadding ? 'ui-dialog-body-raw' : 'modal-body'">
          <slot />
        </div>

        <div v-if="$slots.footer" class="modal-foot">
          <slot name="footer" />
        </div>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
