import { describe, expect, it } from "vitest";
import { outdatedOf, outdatedText } from "./outdated";

describe("outdated browser sources", () => {
  it("are listed only while the server runs", () => {
    const list = [{ screen: "main", chromium: 103 }];
    expect(outdatedOf(null)).toEqual([]);
    expect(outdatedOf({ state: "starting", port: 7770 })).toEqual([]);
    expect(outdatedOf({ state: "running", port: 7770, url: "http://127.0.0.1:7770", lanUrl: null })).toEqual([]);
    expect(
      outdatedOf({ state: "running", port: 7770, url: "http://127.0.0.1:7770", lanUrl: null, outdatedRenderers: list }),
    ).toEqual(list);
  });

  it("name the screen, the version and what to do", () => {
    expect(outdatedText({ screen: "main", chromium: 103 }, "Main")).toBe(
      "The browser source for “Main” uses an old browser (Chromium 103): graphics may look wrong. Use OBS 31 or newer, or the newest browser engine in vMix.",
    );
    expect(outdatedText({ screen: "gone", chromium: 86 }, null)).toMatch(/^A browser source uses an old browser \(Chromium 86\)/);
  });
});
