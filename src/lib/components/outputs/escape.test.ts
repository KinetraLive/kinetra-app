// Hold Esc 5 s: what each window reports to the core (`output_escape`).
import { afterEach, describe, expect, it, vi } from "vitest";
import { installEscapeHold } from "./escape";

const key = (type: "keydown" | "keyup", init: KeyboardEventInit) => window.dispatchEvent(new KeyboardEvent(type, { key: "Escape", ...init }));

let stop = () => {};
afterEach(() => stop());

describe("holding Esc", () => {
  it("reports the press once (repeats ignored) and the release", () => {
    const report = vi.fn(async () => {});
    stop = installEscapeHold(report);
    key("keydown", {});
    key("keydown", { repeat: true });
    key("keydown", { repeat: true });
    expect(report.mock.calls).toEqual([[true]]);
    key("keyup", {});
    expect(report.mock.calls).toEqual([[true], [false]]);
    key("keyup", {});
    expect(report).toHaveBeenCalledTimes(2);
    // A new press after the release counts again.
    key("keydown", {});
    expect(report.mock.calls.at(-1)).toEqual([true]);
  });

  it("ignores Esc with a modifier (Shift+Esc is Clear all) and other keys", () => {
    const report = vi.fn(async () => {});
    stop = installEscapeHold(report);
    key("keydown", { shiftKey: true });
    key("keydown", { ctrlKey: true });
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "k", ctrlKey: true }));
    expect(report).not.toHaveBeenCalled();
    // Holding Esc, then Shift: released (a modifier changes what the key means).
    key("keydown", {});
    key("keydown", { shiftKey: true, repeat: true });
    expect(report.mock.calls).toEqual([[true], [false]]);
  });

  it("releases when the window loses focus or on uninstall, and never blocks the key", () => {
    const report = vi.fn(async () => {});
    stop = installEscapeHold(report);
    const e = new KeyboardEvent("keydown", { key: "Escape", cancelable: true });
    window.dispatchEvent(e);
    expect(e.defaultPrevented).toBe(false);
    window.dispatchEvent(new Event("blur"));
    expect(report.mock.calls).toEqual([[true], [false]]);
    key("keydown", {});
    stop();
    stop = () => {};
    expect(report.mock.calls.at(-1)).toEqual([false]);
    key("keydown", {});
    expect(report).toHaveBeenCalledTimes(4);
  });

  it("a failed report is ignored", async () => {
    const report = vi.fn(async () => {
      throw new Error("no window");
    });
    stop = installEscapeHold(report);
    key("keydown", {});
    key("keyup", {});
    await Promise.resolve();
    expect(report).toHaveBeenCalledTimes(2);
  });
});
