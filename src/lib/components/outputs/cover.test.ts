// The warning before an output covers Kinetra's own display (one place for every way the UI turns
// an output on).
import { beforeEach, describe, expect, it, vi } from "vitest";

const out = vi.hoisted(() => ({
  outputWouldCover: vi.fn(async (_id: string) => false),
  outputCoverAccept: vi.fn(async (_id: string) => {}),
}));
const dialog = vi.hoisted(() => ({ ask: vi.fn(async (_m: string, _o: unknown) => true) }));
vi.mock("$lib/api/outputs", () => out);
vi.mock("@tauri-apps/plugin-dialog", () => dialog);

import { confirmCover, coverMessage, COVER_TITLE } from "./cover";

beforeEach(() => vi.clearAllMocks());

describe("confirmCover", () => {
  it("an output elsewhere turns on without a question", async () => {
    expect(await confirmCover("o1", "Program")).toBe(true);
    expect(out.outputWouldCover).toHaveBeenCalledWith("o1");
    expect(dialog.ask).not.toHaveBeenCalled();
    expect(out.outputCoverAccept).not.toHaveBeenCalled();
  });

  it("over Kinetra: asks, says how to get out, and records Turn on", async () => {
    out.outputWouldCover.mockResolvedValueOnce(true);
    expect(await confirmCover("o1", "Program")).toBe(true);
    expect(dialog.ask).toHaveBeenCalledWith("Program fills the display Kinetra is on. To turn it off, hold Esc for 5 seconds.", {
      title: COVER_TITLE,
      kind: "warning",
      okLabel: "Turn on",
      cancelLabel: "Cancel",
    });
    expect(out.outputCoverAccept).toHaveBeenCalledWith("o1");
    expect(coverMessage("Stage")).toContain("hold Esc for 5 seconds");
  });

  it("Cancel leaves it off", async () => {
    out.outputWouldCover.mockResolvedValueOnce(true);
    dialog.ask.mockResolvedValueOnce(false);
    expect(await confirmCover("o1", "Program")).toBe(false);
    expect(out.outputCoverAccept).not.toHaveBeenCalled();
  });

  it("when the check fails it lets the core decide (it holds a covering output back)", async () => {
    out.outputWouldCover.mockRejectedValueOnce(new Error("offline"));
    expect(await confirmCover("o1", "Program")).toBe(true);
    expect(dialog.ask).not.toHaveBeenCalled();
  });
});
