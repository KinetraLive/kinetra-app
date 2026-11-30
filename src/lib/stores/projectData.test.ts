import { beforeEach, describe, expect, it, vi } from "vitest";

const state = vi.hoisted(() => ({ path: "C:/a" as string | null }));
vi.mock("./project.svelte", () => ({
  project: {
    get current() {
      return state.path ? { path: state.path } : null;
    },
  },
}));

import { fetchKept, forget, keep, kept } from "./projectData";

describe("projectData", () => {
  beforeEach(() => {
    state.path = "C:/a";
    forget("templates");
    forget("app:presets");
  });

  it("keeps a reply per project and drops it when another project opens", async () => {
    expect(kept("templates")).toBeNull();
    await fetchKept("templates", async () => [1, 2]);
    expect(kept("templates")).toEqual([1, 2]);
    state.path = "C:/b";
    expect(kept("templates")).toBeNull();
    state.path = "C:/a";
    expect(kept("templates")).toBeNull();
  });

  it("keeps app-wide data across projects", async () => {
    await fetchKept("app:presets", async () => ["p"]);
    state.path = "C:/b";
    expect(kept("app:presets")).toEqual(["p"]);
  });

  it("shares one request between concurrent calls", async () => {
    const load = vi.fn(async () => "x");
    const [a, b] = await Promise.all([fetchKept("templates", load), fetchKept("templates", load)]);
    expect(a).toBe("x");
    expect(b).toBe("x");
    expect(load).toHaveBeenCalledTimes(1);
  });

  it("doesn't keep a reply that arrives after the project changed, or with no project", async () => {
    let resolve!: (v: string) => void;
    const p = fetchKept("templates", () => new Promise<string>((r) => (resolve = r)));
    state.path = "C:/b";
    resolve("old");
    await expect(p).resolves.toBe("old");
    expect(kept("templates")).toBeNull();
    state.path = null;
    keep("templates", "none");
    expect(kept("templates")).toBeNull();
  });

  it("doesn't keep a failed request", async () => {
    await expect(fetchKept("templates", async () => Promise.reject(new Error("no")))).rejects.toThrow("no");
    expect(kept("templates")).toBeNull();
  });
});
