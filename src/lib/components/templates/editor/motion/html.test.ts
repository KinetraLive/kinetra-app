import { describe, expect, it } from "vitest";
import { animElements, atPath, parseHtml, rootOf, setAnimName, suggestName } from "./html";

const HTML = `<!-- the strap -->
<div class="lt" data-state="in">
  <div class="plate accent"><span class="name" data-fit>{{name}}</span></div>
  <img src="{{logo}}" alt="">
  <ul class="rows"><li data-each="rows" data-anim="row">{{.title}}</li></ul>
  <br/><p title="a > b">{{title}}</p>
</div>`;

describe("html", () => {
  it("parses the element tree with attributes and own text", () => {
    const root = rootOf(HTML)!;
    expect(root.tag).toBe("div");
    expect(root.children.map((c) => c.tag)).toEqual(["div", "img", "ul", "br", "p"]);
    expect(atPath(root, [0, 0])!.text).toBe("{{name}}");
    expect(atPath(root, [4])!.attrs.get("title")!.value).toBe("a > b");
    expect(atPath(root, [9])).toBeNull();
    expect(parseHtml("<style>.a>.b{}</style><div></div>").map((e) => e.tag)).toEqual(["style", "div"]);
  });

  it("names an element without touching anything else", () => {
    const root = rootOf(HTML)!;
    const named = setAnimName(HTML, atPath(root, [0])!, "plate");
    expect(named).toContain(`<div class="plate accent" data-anim="plate">`);
    expect(named.replace(` data-anim="plate"`, "")).toBe(HTML);
    // Renaming changes only the value; void and self-closing tags work too.
    const again = setAnimName(named, atPath(rootOf(named)!, [0])!, "box");
    expect(again).toContain(`<div class="plate accent" data-anim="box">`);
    expect(setAnimName(HTML, atPath(root, [1])!, "logo")).toContain(`<img src="{{logo}}" alt="" data-anim="logo">`);
    expect(setAnimName(HTML, atPath(root, [3])!, "rule")).toContain(`<br data-anim="rule" />`);
  });

  it("lists data-anim elements: rows and bound text default to %", () => {
    const named = setAnimName(HTML, atPath(rootOf(HTML)!, [0, 0])!, "name");
    const withLogo = setAnimName(named, atPath(rootOf(named)!, [1])!, "logo");
    expect(animElements(withLogo, new Set(["name", "title"]))).toEqual([
      { name: "name", list: false, pct: true },
      { name: "logo", list: false, pct: false },
      { name: "row", list: true, pct: true },
    ]);
  });

  it("suggests unique names from the class, the bound field or the tag", () => {
    const root = rootOf(HTML)!;
    expect(suggestName(atPath(root, [0])!, new Set())).toBe("plate");
    expect(suggestName(atPath(root, [0])!, new Set(["plate"]))).toBe("plate-2");
    expect(suggestName(atPath(root, [4])!, new Set())).toBe("title");
    expect(suggestName(atPath(root, [3])!, new Set())).toBe("br");
  });
});
