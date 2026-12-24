type CommitKey = Pick<KeyboardEvent, "key" | "keyCode" | "ctrlKey" | "metaKey" | "isComposing" | "repeat">;

export function isCommitPreviewShortcut(event: CommitKey, composing: boolean): boolean {
  return event.key === "Enter" && (event.ctrlKey || event.metaKey) &&
    !event.repeat && !composing && !event.isComposing && event.keyCode !== 229;
}
