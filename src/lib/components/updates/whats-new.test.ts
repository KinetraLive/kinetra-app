// What's new: the notes of an update installed from Kinetra, centered, once per session; Dismiss
// (or Esc) clears it for good; nothing without notes.
import { cleanup, fireEvent, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import type { InstalledUpdate } from "$lib/types";

type Handler = (payload: unknown) => void;
const events = vi.hoisted(() => ({ handlers: new Map<string, Handler>() }));
const api = vi.hoisted(() => ({
  on: vi.fn((event: string, h: Handler) => {
    events.handlers.set(event, h);
    return () => events.handlers.delete(event);
  }),
  whatsNew: vi.fn(),
  dismissWhatsNew: vi.fn(async () => {}),
}));
vi.mock("$lib/api", () => api);
vi.mock("$lib/api/app", () => api);

import { resetWhatsNewForTests, startWhatsNew } from "./whats-new";

const NEWS: InstalledUpdate = {
  version: "0.2.0",
  notes: "Animate your templates on a timeline.\n\nKinetra tells you when an update is out.\n",
};
const emit = (event: string, payload: unknown) => events.handlers.get(event)?.(payload);

// The dialog is a lazy chunk: load it before the tests (docs/TESTING.md).
beforeAll(async () => {
  await import("./WhatsNew.svelte");
});
let stop: () => void = () => {};
beforeEach(() => {
  vi.clearAllMocks();
  events.handlers.clear();
  resetWhatsNewForTests();
  api.whatsNew.mockResolvedValue(null);
});
afterEach(() => {
  stop();
  document.querySelectorAll("dialog").forEach((d) => d.remove());
  cleanup();
});

describe("What's new", () => {
  it("shows the installed version's notes as paragraphs, focused on Dismiss", async () => {
    api.whatsNew.mockResolvedValue(NEWS);
    stop = startWhatsNew();
    const dialog = await screen.findByRole("dialog", { name: "What's new" });
    expect(dialog.textContent).toMatch(/Kinetra\s*0\.2\.0/);
    expect([...dialog.querySelectorAll(".notes p")].map((p) => p.textContent)).toEqual([
      "Animate your templates on a timeline.",
      "Kinetra tells you when an update is out.",
    ]);
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Dismiss" }));
  });

  it("Dismiss clears it for good and closes it", async () => {
    api.whatsNew.mockResolvedValue(NEWS);
    stop = startWhatsNew();
    await fireEvent.click(await screen.findByRole("button", { name: "Dismiss" }));
    expect(api.dismissWhatsNew).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("Esc dismisses too", async () => {
    api.whatsNew.mockResolvedValue(NEWS);
    stop = startWhatsNew();
    const dialog = await screen.findByRole("dialog");
    await fireEvent(dialog, new Event("cancel", { cancelable: true }));
    expect(api.dismissWhatsNew).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("waits for the event when nothing is due at start, and shows once per session", async () => {
    stop = startWhatsNew();
    await waitFor(() => expect(api.whatsNew).toHaveBeenCalled());
    expect(screen.queryByRole("dialog")).toBeNull();
    // Once the show ends, the core sends it.
    emit("whats-new", NEWS);
    await screen.findByRole("dialog");
    emit("whats-new", NEWS);
    await Promise.resolve();
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
  });

  it("shows nothing without notes", async () => {
    api.whatsNew.mockResolvedValue({ version: "0.2.0", notes: "  \n " });
    stop = startWhatsNew();
    await waitFor(() => expect(api.whatsNew).toHaveBeenCalled());
    await Promise.resolve();
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});
