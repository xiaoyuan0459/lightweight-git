import assert from "node:assert/strict";
import test from "node:test";
import {
  canContinueOrAbortOngoingOp,
  canSkipOngoingOp,
  formatOngoingOpLabel,
  formatOngoingOpShort,
  normalizeOngoingOp,
} from "../src/utils/gitStates.ts";
import { shouldAllowNativeContextMenu } from "../src/utils/overlayGuard.ts";

test("gitStates handles camelCase and kebab-case OngoingGitOp variants uniformly", () => {
  assert.equal(normalizeOngoingOp("none"), "none");
  assert.equal(normalizeOngoingOp("cherryPick"), "cherryPick");
  assert.equal(normalizeOngoingOp("cherry-pick"), "cherryPick");
  assert.equal(normalizeOngoingOp("rebaseInteractive"), "rebaseInteractive");
  assert.equal(normalizeOngoingOp("rebase-interactive"), "rebaseInteractive");

  assert.equal(formatOngoingOpLabel("cherryPick"), "Cherry-Pick");
  assert.equal(formatOngoingOpLabel("rebaseInteractive"), "交互式变基 (Interactive Rebase)");
  assert.equal(formatOngoingOpShort("cherryPick"), "Cherry-Pick 中");
  assert.equal(formatOngoingOpShort("merge"), "合并中");

  assert.equal(canSkipOngoingOp("cherryPick"), true);
  assert.equal(canSkipOngoingOp("cherry-pick"), true);
  assert.equal(canSkipOngoingOp("rebaseInteractive"), true);
  assert.equal(canSkipOngoingOp("rebase"), true);
  assert.equal(canSkipOngoingOp("merge"), false);
  assert.equal(canSkipOngoingOp("revert"), false);

  assert.equal(canContinueOrAbortOngoingOp("cherryPick"), true);
  assert.equal(canContinueOrAbortOngoingOp("merge"), true);
  assert.equal(canContinueOrAbortOngoingOp("bisect"), false);
  assert.equal(canContinueOrAbortOngoingOp("none"), false);
});

function fakeElement(tagName: string, attrs: Record<string, string> = {}) {
  const self = {
    tagName: tagName.toUpperCase(),
    type: attrs.type ?? "",
    getAttribute(name: string) {
      return Object.prototype.hasOwnProperty.call(attrs, name) ? attrs[name] : null;
    },
    closest(selector: string) {
      const parts = selector.split(",").map((s) => s.trim());
      for (const p of parts) {
        if (p === "input" && self.tagName === "INPUT") return self;
        if (p === "textarea" && self.tagName === "TEXTAREA") return self;
        if (p === "[contenteditable]" && self.getAttribute("contenteditable") !== null) return self;
      }
      return null;
    },
  };
  return self as unknown as HTMLElement;
}

test("shouldAllowNativeContextMenu keeps text editing and selections, blocks chrome", () => {
  const prevWindow = (globalThis as { window?: unknown }).window;
  try {
    (globalThis as { window?: unknown }).window = {
      getSelection: () => ({ toString: () => "" }),
    };

    assert.equal(shouldAllowNativeContextMenu({ target: fakeElement("input", { type: "text" }) }), true);
    assert.equal(shouldAllowNativeContextMenu({ target: fakeElement("textarea") }), true);
    assert.equal(
      shouldAllowNativeContextMenu({ target: fakeElement("div", { contenteditable: "true" }) }),
      true,
    );
    assert.equal(shouldAllowNativeContextMenu({ target: fakeElement("input", { type: "checkbox" }) }), false);
    assert.equal(shouldAllowNativeContextMenu({ target: fakeElement("button") }), false);
    assert.equal(
      shouldAllowNativeContextMenu({ defaultPrevented: true, target: fakeElement("input", { type: "text" }) }),
      false,
    );

    (globalThis as { window?: unknown }).window = {
      getSelection: () => ({ toString: () => "selected text" }),
    };
    assert.equal(shouldAllowNativeContextMenu({ target: fakeElement("div") }), true);
  } finally {
    if (prevWindow === undefined) delete (globalThis as { window?: unknown }).window;
    else (globalThis as { window?: unknown }).window = prevWindow;
  }
});
