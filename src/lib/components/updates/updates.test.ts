// "New update available": the host (./load.ts) mounts the dialog when the core offers an update
// (the event, or the offer at start), closes it when the core withdraws it (on air), and the
// dialog shows every newer version's notes, Update now through the existing updater, and Stay on
// this version. The old post-update What's new popup is gone.
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import type { UpdateCheck } from "$lib/types";
import { noteItems, releaseDate } from "./notes";
import UpdateDialog from "./UpdateDialog.svelte";

type Handler = (payload: unknown) => void;
const events = vi.hoisted(() => ({ handlers: new Map<string, Set<Handler>>() }));
const api = vi.hoisted(() => ({
  on: vi.fn((event: string, h: Handler) => {
    const set = events.handlers.get(event) ?? new Set<Handler>();
    set.add(h);
    events.handlers.set(event, set);
    return () => set.delete(h);
  }),
  updateOffer: vi.fn(),
  dismissUpdate: vi.fn(async (_v: string) => {}),
  installUpdate: vi.fn(),
  checkForUpdate: vi.fn(),
}));
vi.mock("$lib/api", () => ({
  ...api,
  toAppError: (e: unknown) =>
    e && typeof e === "object" && "code" in e ? e : { code: "internal", message: String(e) },
}));
vi.mock("$lib/api/app", () => api);

const emit = (event: string, payload: unknown) => {
  for (const h of [...(events.handlers.get(event) ?? [])]) h(payload);
};
const offer = (patch: Partial<UpdateCheck> = {}): UpdateCheck => ({
  available: true,
  version: "0.4.0",
  notes: "Timelines.",
  date: "2026-12-08T10:00:00Z",
  blocked: null,
  currentVersion: "0.2.0",
  releases: [
    { version: "0.4.0", notes: "- Timelines.\n\n- Better previews.", date: "2026-12-08T10:00:00Z" },
    { version: "0.3.0", notes: "Polls.", date: "2026-11-02T10:00:00Z" },
  ],
  ...patch,
});
const dialog = () => screen.queryByRole("dialog", { name: "New update available" });

// The lazily loaded dialog the host mounts (docs/TESTING.md: preload, never raise a timeout).
beforeAll(async () => {
  await import("./UpdateDialog.svelte");
  await import("./ReleaseList.svelte");
});
beforeEach(() => {
  vi.clearAllMocks();
  events.handlers.clear();
  api.updateOffer.mockResolvedValue(null);
});
afterEach(async () => {
  cleanup();
  document.body.innerHTML = "";
  (await import("./load")).resetUpdateDialogForTests();
});

describe("release notes", () => {
  it("are one item per line, bullets dropped", () => {
    expect(noteItems("- One\r\n\n* Two\n• Three\nFour  ")).toEqual(["One", "Two", "Three", "Four"]);
    expect(noteItems(null)).toEqual([]);
    expect(releaseDate("2026-12-08T10:00:00Z")).toBe("Dec 8, 2026");
    expect(releaseDate("nope")).toBe("");
  });
});

describe("update dialog", () => {
  it("shows the new and the current version and every newer version's notes, newest first", async () => {
    render(UpdateDialog, { offer: offer(), onclose: () => {} });
    const d = dialog()!;
    expect(d).toBeTruthy();
    expect(d.textContent).toMatch(/Kinetra\s*0\.4\.0.*you have\s*0\.2\.0/s);
    const heads = screen.getAllByRole("heading", { level: 3 }).map((h) => h.textContent);
    expect(heads).toEqual(["0.4.0Dec 8, 2026", "0.3.0Nov 2, 2026"]);
    expect(screen.getAllByRole("listitem").map((li) => li.textContent)).toEqual(["Timelines.", "Better previews.", "Polls."]);
    // Focus on the dialog itself: a stray Enter can't choose.
    expect(document.activeElement).toBe(d);
    expect(d.textContent).toContain("0.4.0 · you have");
  });

  it("Update now runs the existing install, with progress", async () => {
    api.installUpdate.mockImplementation(() => new Promise(() => {}));
    render(UpdateDialog, { offer: offer(), onclose: () => {} });
    await fireEvent.click(screen.getByRole("button", { name: "Update now" }));
    expect(api.installUpdate).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(events.handlers.get("update-progress")?.size).toBe(1));
    emit("update-progress", { downloaded: 5 * 1024 * 1024, total: 20 * 1024 * 1024, phase: "download" });
    await screen.findByRole("progressbar", { name: "Installing the update" });
    expect((screen.getByRole("button", { name: "Stay on this version" }) as HTMLButtonElement).disabled).toBe(true);
    // Something goes on air mid-download: the dialog stays (the install refuses with the reason).
    emit("update-withdrawn", null);
    expect(dialog()).toBeTruthy();
  });

  it("an on-air refusal disables Update now with the reason", async () => {
    api.installUpdate.mockRejectedValue({ code: "onAir", message: "Take everything off air before installing." });
    render(UpdateDialog, { offer: offer(), onclose: () => {} });
    await fireEvent.click(screen.getByRole("button", { name: "Update now" }));
    await screen.findByText("Take everything off air before installing.");
    expect((screen.getByRole("button", { name: "Update now" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("Stay on this version skips that version and closes", async () => {
    const onclose = vi.fn();
    render(UpdateDialog, { offer: offer(), onclose });
    await fireEvent.click(screen.getByRole("button", { name: "Stay on this version" }));
    expect(api.dismissUpdate).toHaveBeenCalledWith("0.4.0");
    expect(onclose).toHaveBeenCalledTimes(1);
    expect(api.installUpdate).not.toHaveBeenCalled();
  });

  it("Esc does nothing", async () => {
    const onclose = vi.fn();
    render(UpdateDialog, { offer: offer(), onclose });
    const cancel = new Event("cancel", { cancelable: true });
    dialog()!.dispatchEvent(cancel);
    expect(cancel.defaultPrevented).toBe(true);
    expect(onclose).not.toHaveBeenCalled();
    expect(api.dismissUpdate).not.toHaveBeenCalled();
  });

  it("a newer offer while it shows replaces the one shown", async () => {
    render(UpdateDialog, { offer: offer(), onclose: () => {} });
    emit("update-available", offer({ version: "0.5.0", releases: [{ version: "0.5.0", notes: "Newer.", date: null }] }));
    await waitFor(() => expect(dialog()!.textContent).toMatch(/Kinetra\s*0\.5\.0/));
    await fireEvent.click(screen.getByRole("button", { name: "Stay on this version" }));
    expect(api.dismissUpdate).toHaveBeenCalledWith("0.5.0");
  });
});

describe("update dialog host", () => {
  async function start() {
    const { loadUpdateDialog } = await import("./load");
    await loadUpdateDialog();
  }

  it("shows nothing on the latest version", async () => {
    await start();
    await waitFor(() => expect(api.updateOffer).toHaveBeenCalled());
    await new Promise((r) => setTimeout(r, 0));
    expect(dialog()).toBeNull();
  });

  it("shows an offer made at launch, before the window started", async () => {
    api.updateOffer.mockResolvedValue(offer());
    await start();
    await waitFor(() => expect(dialog()).toBeTruthy());
  });

  it("shows an update that appears while running, and closes when it is withdrawn", async () => {
    await start();
    expect(dialog()).toBeNull();
    emit("update-available", offer());
    await waitFor(() => expect(dialog()).toBeTruthy());
    // Something went on air: closed without an answer; offered again once calm.
    emit("update-withdrawn", null);
    await waitFor(() => expect(dialog()).toBeNull());
    expect(api.dismissUpdate).not.toHaveBeenCalled();
    emit("update-available", offer());
    await waitFor(() => expect(dialog()).toBeTruthy());
  });

  it("an offer withdrawn while its dialog loads never shows", async () => {
    await start();
    emit("update-available", offer());
    emit("update-withdrawn", null);
    await waitFor(() => expect(api.updateOffer).toHaveBeenCalledTimes(2));
    expect(dialog()).toBeNull();
  });

  it("an update without a version shows nothing", async () => {
    await start();
    emit("update-available", offer({ available: false, version: null }));
    await new Promise((r) => setTimeout(r, 20));
    expect(dialog()).toBeNull();
  });

  it("the old post-update What's new popup is gone", async () => {
    await start();
    expect(events.handlers.has("whats-new")).toBe(false);
    const files = import.meta.glob("./*");
    expect(Object.keys(files).some((f) => /whats-new|WhatsNew|UpdatePopup/.test(f))).toBe(false);
  });
});
