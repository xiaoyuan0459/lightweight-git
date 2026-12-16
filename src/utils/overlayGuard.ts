let lastDismissedAt = 0;

export function markOverlayDismissed(now = Date.now()): void {
  lastDismissedAt = now;
}

export function wasOverlayJustDismissed(now = Date.now(), windowMs = 60): boolean {
  return lastDismissedAt > 0 && now >= lastDismissedAt && now - lastDismissedAt <= windowMs;
}
