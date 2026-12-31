// The right-click guard release builds inject into every Kinetra window (src-tauri/src/lockdown.js,
// via lockdown.rs): no browser menu outside text fields and selected text, while Kinetra's own
// menus still get the event.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { beforeAll, describe, expect, it } from "vitest";

function rightClick(el: Element): MouseEvent {
  const e = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
  el.dispatchEvent(e);
  return e;
}

function add<K extends keyof HTMLElementTagNameMap>(tag: K, setup?: (el: HTMLElementTagNameMap[K]) => void) {
  const el = document.createElement(tag);
  setup?.(el);
  document.body.append(el);
  return el;
}

describe("the injected right-click guard", () => {
  beforeAll(() => {
    const js = readFileSync(resolve(__dirname, "../../src-tauri/src/lockdown.js"), "utf8");
    new Function(js)();
  });

  it("shows no browser menu on the page, buttons or checkboxes", () => {
    expect(rightClick(add("div")).defaultPrevented).toBe(true);
    expect(rightClick(add("button")).defaultPrevented).toBe(true);
    expect(rightClick(add("input", (i) => (i.type = "checkbox"))).defaultPrevented).toBe(true);
  });

  it("keeps the edit menu in text fields and editable text", () => {
    expect(rightClick(add("input")).defaultPrevented).toBe(false);
    expect(rightClick(add("input", (i) => (i.type = "number"))).defaultPrevented).toBe(false);
    expect(rightClick(add("textarea")).defaultPrevented).toBe(false);
    const editor = add("div", (d) => d.setAttribute("contenteditable", "true"));
    const line = document.createElement("span");
    editor.append(line);
    expect(rightClick(line).defaultPrevented).toBe(false);
    const off = add("div", (d) => d.setAttribute("contenteditable", "false"));
    expect(rightClick(off).defaultPrevented).toBe(true);
  });

  it("keeps the menu on selected text", () => {
    const p = add("p", (el) => (el.textContent = "http://127.0.0.1:7770/screen/main"));
    getSelection()?.selectAllChildren(p);
    expect(rightClick(p).defaultPrevented).toBe(false);
    getSelection()?.removeAllRanges();
    expect(rightClick(p).defaultPrevented).toBe(true);
  });

  it("still lets Kinetra's own menus handle the right-click", () => {
    const row = add("li");
    let opened = 0;
    row.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      opened++;
    });
    expect(rightClick(row).defaultPrevented).toBe(true);
    expect(opened).toBe(1);
  });
});
