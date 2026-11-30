import { beforeEach, describe, expect, it, vi } from "vitest";

const call = vi.hoisted(() => vi.fn());
vi.mock("./index", () => ({ call }));

import { getTemplateMeta } from "./templates";

const info = (id: string) => ({ id, name: id, variants: [{ id: "default", name: "Default", vars: {} }] });

describe("getTemplateMeta", () => {
  beforeEach(() => {
    call.mockReset();
  });

  it("sends the calls of one tick as one request and answers each in order", async () => {
    call.mockImplementation(async (_cmd: string, a: { ids: string[] }) => a.ids.map((id) => (id === "gone" ? null : info(id))));
    const a = getTemplateMeta("a");
    const b = getTemplateMeta("b");
    const a2 = getTemplateMeta("a");
    const gone = getTemplateMeta("gone");
    await expect(a).resolves.toEqual(info("a"));
    await expect(b).resolves.toEqual(info("b"));
    await expect(a2).resolves.toEqual(info("a"));
    await expect(gone).rejects.toMatchObject({ code: "notFound" });
    expect(call.mock.calls.length).toBe(1);
    expect(call).toHaveBeenCalledWith("get_template_metas", { ids: ["a", "b", "gone"] });

    await getTemplateMeta("c");
    expect(call.mock.calls.length).toBe(2);
  });

  it("splits a big batch at the core's limit and passes a failure to every caller", async () => {
    call.mockImplementation(async (_cmd: string, a: { ids: string[] }) => a.ids.map(info));
    const ids = Array.from({ length: 300 }, (_, i) => `t${i}`);
    const got = await Promise.all(ids.map(getTemplateMeta));
    expect(got.map((t) => t.id)).toEqual(ids);
    expect(call.mock.calls.map((c) => c[1].ids.length)).toEqual([256, 44]);

    call.mockRejectedValue({ code: "noProject", message: "No project" });
    const failed = [getTemplateMeta("x"), getTemplateMeta("y")];
    for (const p of failed) await expect(p).rejects.toMatchObject({ code: "noProject" });
  });
});
