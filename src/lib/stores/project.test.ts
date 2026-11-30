import { beforeEach, describe, expect, it, vi } from "vitest";

const listRecents = vi.hoisted(() => vi.fn());
vi.mock("$lib/api", () => ({ listRecents }));

import { project } from "./project.svelte";
import type { Project } from "$lib/types";

describe("recents", () => {
  beforeEach(() => {
    listRecents.mockReset();
    listRecents.mockResolvedValue([]);
    project.current = null;
    project.forgetRecents();
  });

  it("loads once per open project, sharing a load in flight", async () => {
    await Promise.all([project.loadRecentsIfStale(), project.loadRecentsIfStale()]);
    expect(listRecents).toHaveBeenCalledTimes(1);
    await project.loadRecentsIfStale();
    expect(listRecents).toHaveBeenCalledTimes(1);
    // Opening a project reorders them: loaded again.
    project.current = { path: "C:/show", name: "Show", createdAt: "" } as Project;
    await project.loadRecentsIfStale();
    expect(listRecents).toHaveBeenCalledTimes(2);
    // An explicit load always asks.
    await project.loadRecents();
    expect(listRecents).toHaveBeenCalledTimes(3);
  });

  it("asks again after a failed load", async () => {
    listRecents.mockRejectedValueOnce(new Error("no"));
    await expect(project.loadRecentsIfStale()).rejects.toThrow("no");
    await project.loadRecentsIfStale();
    expect(listRecents).toHaveBeenCalledTimes(2);
  });
});
