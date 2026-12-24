import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import test from "node:test";
import ts from "typescript";
import { parse } from "vue/compiler-sfc";

const read = (file: string) => readFileSync(new URL("../" + file, import.meta.url), "utf8");

test("only the local main window receives desktop capabilities", () => {
  const { app } = JSON.parse(read("src-tauri/tauri.conf.json"));
  const cap = JSON.parse(read("src-tauri/capabilities/default.json"));
  assert.deepEqual(app.windows, []); // The single WebView is created by Rust.
  assert.deepEqual(app.security.capabilities, [cap.identifier]);
  assert.deepEqual(cap.windows, ["main"]);
  assert.equal(cap.remote, undefined);
  assert.equal(cap.webviews, undefined);
  for (const permission of cap.permissions) {
    assert.match(permission, /^(core:default|core:window:allow-(set-title|start-dragging|minimize|toggle-maximize|close|is-maximized|set-theme|set-background-color)|dialog:allow-(open|save))$/);
  }
});

type TemplateRoot = NonNullable<ReturnType<typeof parse>["descriptor"]["template"]>["ast"];

function checkTemplate(children: NonNullable<TemplateRoot>["children"], file: string) {
  for (const child of children) {
    if (!("props" in child)) continue;
    for (const prop of child.props) {
      if (!("arg" in prop)) continue;
      const arg = prop.arg && "content" in prop.arg ? prop.arg.content : "";
      assert.ok(prop.name !== "html" && !/^(inner|outer)-?html$/i.test(arg), file + ": " + prop.loc.source);
    }
    checkTemplate(child.children, file);
  }
}

test("Vue renders text and delegates registered IPC commands to src/api", () => {
  const handler = read("src-tauri/src/lib.rs").match(/tauri::generate_handler!\s*\[([^\]]+)\]/);
  assert.ok(handler);
  const registration = handler[1].replace(/\/\/[^\n]*|\/\*[\s\S]*?\*\//g, "");
  const commands = new Set(Array.from(registration.matchAll(/\b\w+::(\w+)/g), m => m[1]));
  const files = readdirSync(new URL("../src/", import.meta.url), { recursive: true });
  for (const name of files) {
    const file = name.replaceAll("\\", "/");
    if (!/\.(ts|vue)$/.test(file)) continue;
    let code = read("src/" + file);
    if (file.endsWith(".vue")) {
      const { descriptor, errors } = parse(code, { filename: file });
      assert.deepEqual(errors, [], file);
      checkTemplate(descriptor.template?.ast?.children ?? [], file);
      code = [descriptor.script?.content, descriptor.scriptSetup?.content].join("\n");
    }
    const source = ts.createSourceFile(file, code, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
    function visit(node: ts.Node) {
      if (ts.isStringLiteralLike(node) &&
          (ts.isImportDeclaration(node.parent) || ts.isExportDeclaration(node.parent) || ts.isCallExpression(node.parent)) &&
          /^(?:@tauri-apps\/(api\/core|plugin-shell)|(?:node:)?child_process)$/.test(node.text)) {
        assert.ok(file.startsWith("api/") && node.text === "@tauri-apps/api/core", file + ": " + node.text);
      }
      if (ts.isPropertyAccessExpression(node)) {
        assert.ok(!["innerHTML", "outerHTML", "insertAdjacentHTML"].includes(node.name.text), file + ": " + node.name.text);
      }
      if (ts.isCallExpression(node) && ts.isIdentifier(node.expression) && ["invoke", "cmd"].includes(node.expression.text)) {
        const arg = node.arguments[0];
        const owner = ts.findAncestor(node, ts.isVariableDeclaration);
        const delegate = file === "api/tauri.ts" && node.expression.text === "invoke" &&
          owner?.name.getText() === "cmd" && arg && ts.isIdentifier(arg) && arg.text === "name";
        if (!delegate) {
          assert.ok(arg && ts.isStringLiteralLike(arg) && commands.has(arg.text), file + ": " + node.getText());
        }
      }
      ts.forEachChild(node, visit);
    }
    visit(source);
  }
});
