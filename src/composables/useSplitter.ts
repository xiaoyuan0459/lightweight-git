import { onUnmounted, ref } from "vue";

export interface SplitterCallbacks {
  onCommit?: (leftPct: number, rightPct: number, bottomPx: number) => void;
}

export function useSplitter(
  initialLeftPct = 20,
  initialRightPct = 23,
  initialBottomPx = 250,
  callbacks?: SplitterCallbacks,
) {
  const leftPct = ref(initialLeftPct);
  const rightPct = ref(initialRightPct);
  const bottomPx = ref(initialBottomPx);

  let activeDrag: "left" | "right" | "bottom" | null = null;
  let containerSpan = 1200;
  let startPointer = 0;
  let startVal = 0;

  const clamp = (val: number, min: number, max: number) => Math.max(min, Math.min(max, val));

  const startDrag = (side: "left" | "right" | "bottom", spanPx: number, event: PointerEvent) => {
    event.preventDefault();
    activeDrag = side;
    containerSpan = Math.max(spanPx, side === "bottom" ? 360 : 600);
    startPointer = side === "bottom" ? event.clientY : event.clientX;
    startVal = side === "left" ? leftPct.value : side === "right" ? rightPct.value : bottomPx.value;
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", stopDrag);
  };

  const onMove = (event: PointerEvent) => {
    if (!activeDrag) return;
    if (activeDrag === "left") {
      const minLeft = Math.max(14, Math.min(34, Math.ceil((256 / containerSpan) * 100)));
      const deltaPct = ((event.clientX - startPointer) / containerSpan) * 100;
      leftPct.value = clamp(Number((startVal + deltaPct).toFixed(2)), minLeft, 40);
    } else if (activeDrag === "right") {
      const minRight = Math.max(16, Math.min(38, Math.ceil((240 / containerSpan) * 100)));
      const deltaPct = ((event.clientX - startPointer) / containerSpan) * 100;
      rightPct.value = clamp(Number((startVal - deltaPct).toFixed(2)), minRight, 44);
    } else {
      const deltaPx = event.clientY - startPointer;
      const maxBottom = Math.max(220, containerSpan - 180);
      bottomPx.value = Math.round(clamp(startVal - deltaPx, 150, maxBottom));
    }
  };

  const stopDrag = () => {
    if (activeDrag) {
      activeDrag = null;
      callbacks?.onCommit?.(leftPct.value, rightPct.value, bottomPx.value);
    }
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", stopDrag);
  };

  const resetPane = (side: "left" | "right" | "bottom") => {
    if (side === "left") leftPct.value = initialLeftPct;
    else if (side === "right") rightPct.value = initialRightPct;
    else bottomPx.value = initialBottomPx;
    callbacks?.onCommit?.(leftPct.value, rightPct.value, bottomPx.value);
  };

  onUnmounted(stopDrag);

  return { leftPct, rightPct, bottomPx, startDrag, resetPane };
}
