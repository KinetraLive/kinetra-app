import { describe, expect, it } from "vitest";
import { fakeFeed } from "./fake-release.mjs";

describe("fake release", () => {
  it("has the update feed's shape, history newest first", () => {
    const f = fakeFeed("0.4.0", ["0.3.1", "0.3.0"], new Date("2026-12-08T10:00:00Z"));
    expect(f.version).toBe("0.4.0");
    expect(f.notes.split("\n")).toHaveLength(3);
    expect(f.pub_date).toBe("2026-12-08T10:00:00Z");
    expect(f.history.map((h) => h.version)).toEqual(["0.3.1", "0.3.0"]);
    expect(f.history[0].pub_date).toBe("2026-12-01T10:00:00Z");
  });
});
