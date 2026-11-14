import { describe, expect, it } from "vitest";
import { revealOnLoad } from "./reveal";

describe("revealOnLoad", () => {
  it("keeps a preview iframe hidden until its page has loaded (no white frame)", () => {
    const f = document.createElement("iframe");
    const stop = revealOnLoad(f);
    expect(f.style.visibility).toBe("hidden");
    f.dispatchEvent(new Event("load"));
    expect(f.style.visibility).toBe("");
    stop();
  });
});
