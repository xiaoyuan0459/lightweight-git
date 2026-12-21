import { reactive } from "vue";

export type ToastKind = "info" | "success" | "warning" | "error";

export interface ToastItem {
  id: number;
  kind: ToastKind;
  title: string;
  detail?: string;
  durationMs: number;
}

export interface PushToastOptions {
  kind?: ToastKind;
  title: string;
  detail?: string;
  durationMs?: number;
}

const MAX_TOASTS = 4;
const DEFAULT_DURATIONS: Record<ToastKind, number> = {
  info: 3500,
  success: 3500,
  warning: 5000,
  error: 6000,
};

let nextToastId = 1;
const timers = new Map<number, ReturnType<typeof setTimeout>>();

export const toastState = reactive({
  items: [] as ToastItem[],
});

function clearTimer(id: number) {
  const existing = timers.get(id);
  if (existing) {
    clearTimeout(existing);
    timers.delete(id);
  }
}

function scheduleDismiss(item: ToastItem) {
  clearTimer(item.id);
  if (item.durationMs <= 0) return;
  const handle = setTimeout(() => {
    dismissToast(item.id);
  }, item.durationMs);
  (handle as { unref?: () => void }).unref?.();
  timers.set(item.id, handle);
}

export function pushToast(options: PushToastOptions): number {
  const kind: ToastKind = options.kind ?? "info";
  const durationMs = options.durationMs ?? DEFAULT_DURATIONS[kind];
  const last = toastState.items[toastState.items.length - 1];
  if (last && last.kind === kind && last.title === options.title && last.detail === options.detail) {
    last.durationMs = durationMs;
    scheduleDismiss(last);
    return last.id;
  }

  const item: ToastItem = {
    id: nextToastId++,
    kind,
    title: options.title,
    detail: options.detail,
    durationMs,
  };
  toastState.items.push(item);
  while (toastState.items.length > MAX_TOASTS) {
    const dropped = toastState.items.shift();
    if (dropped) clearTimer(dropped.id);
  }
  scheduleDismiss(item);
  return item.id;
}

export function pauseToastTimer(id: number): void {
  clearTimer(id);
}

export function resumeToastTimer(id: number): void {
  const item = toastState.items.find((t) => t.id === id);
  if (item) scheduleDismiss(item);
}

export function dismissToast(id: number): void {
  clearTimer(id);
  const idx = toastState.items.findIndex((t) => t.id === id);
  if (idx !== -1) toastState.items.splice(idx, 1);
}

export function clearToasts(): void {
  for (const id of timers.keys()) {
    clearTimeout(timers.get(id));
  }
  timers.clear();
  toastState.items.splice(0, toastState.items.length);
}
