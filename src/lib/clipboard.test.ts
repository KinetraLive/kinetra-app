import { afterEach, describe, expect, it, vi } from "vitest";
import { copyWhenReady } from "./clipboard";

class Item {
  constructor(public data: Record<string, Promise<Blob>>) {}
}

function clipboard(c: { write?: (i: Item[]) => Promise<void>; writeText?: (t: string) => Promise<void> }) {
  Object.defineProperty(navigator, "clipboard", { value: c, configurable: true });
}

describe("copyWhenReady", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("starts the write at once and gives it the value when it resolves", async () => {
    vi.stubGlobal("ClipboardItem", Item);
    let got: Blob | null = null;
    const write = vi.fn(async (i: Item[]) => void (got = await i[0].data["image/png"]));
    clipboard({ write });
    let give!: (b: Blob) => void;
    const done = copyWhenReady("image/png", new Promise<Blob>((r) => (give = r)));
    expect(write).toHaveBeenCalledTimes(1);
    const png = new Blob(["png"], { type: "image/png" });
    give(png);
    await done;
    expect(got).toBe(png);
  });

  it("falls back to a plain text write where a ClipboardItem is refused or missing", async () => {
    vi.stubGlobal("ClipboardItem", Item);
    const writeText = vi.fn(async (_: string) => {});
    clipboard({ write: async () => Promise.reject(new DOMException("no", "NotAllowedError")), writeText });
    await copyWhenReady("text/plain", Promise.resolve("abc"));
    expect(writeText).toHaveBeenCalledWith("abc");

    vi.unstubAllGlobals();
    writeText.mockClear();
    clipboard({ writeText });
    await copyWhenReady("text/plain", Promise.resolve("def"));
    expect(writeText).toHaveBeenCalledWith("def");
  });

  it("rejects with the data's own error, and an image's refusal isn't retried as text", async () => {
    vi.stubGlobal("ClipboardItem", Item);
    const writeText = vi.fn(async (_: string) => {});
    const write = vi.fn(async (i: Item[]) => void (await i[0].data["text/plain"]));
    clipboard({ write, writeText });
    const err = { code: "io", message: "Keychain unavailable" };
    await expect(copyWhenReady("text/plain", Promise.reject(err))).rejects.toBe(err);
    expect(writeText).not.toHaveBeenCalled();

    const refused = new DOMException("no", "NotAllowedError");
    write.mockRejectedValueOnce(refused);
    await expect(copyWhenReady("image/png", Promise.resolve(new Blob(["x"])))).rejects.toBe(refused);
    expect(writeText).not.toHaveBeenCalled();
  });
});
