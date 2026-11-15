import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/svelte";
import Pending from "./Pending.svelte";

describe("Pending", () => {
  afterEach(() => {
    cleanup();
    vi.useRealTimers();
  });

  it("holds its place at once and shows itself only after 200 ms", async () => {
    vi.useFakeTimers();
    render(Pending, { height: "240px", label: "Loading screens" });
    const slot = screen.getByRole("status", { name: "Loading screens" });
    expect(slot.style.height).toBe("240px");
    expect(slot.classList.contains("shown")).toBe(false);
    await vi.advanceTimersByTimeAsync(199);
    expect(slot.classList.contains("shown")).toBe(false);
    await vi.advanceTimersByTimeAsync(1);
    expect(slot.classList.contains("shown")).toBe(true);
    expect(slot.textContent).toBe("");
  });

  it("leaves no timer behind when its content arrives first", () => {
    vi.useFakeTimers();
    const { unmount } = render(Pending);
    expect(vi.getTimerCount()).toBe(1);
    unmount();
    expect(vi.getTimerCount()).toBe(0);
  });
});
