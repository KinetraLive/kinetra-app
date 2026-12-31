// Preferences › Outputs: watching displays while shown, the map, Add output, status from
// `outputs-changed`, test patterns, and the screen choice without a project.
import { cleanup, fireEvent, render, screen, within } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DeckLinkDevice, DeckLinkInfo, DisplayInfo, NdiInfo, OutputConfig, OutputLimitView, OutputStatus, Prefs } from "$lib/types";

const out = vi.hoisted(() => ({
  listOutputs: vi.fn(async () => [] as OutputStatus[]),
  watchDisplays: vi.fn(async (_on: boolean) => [] as DisplayInfo[]),
  outputTestPattern: vi.fn(async (_id: string, _p: string | null) => {}),
  identifyDisplays: vi.fn(async () => {}),
  ndiInfo: vi.fn(async (): Promise<NdiInfo> => ({ available: true, note: null, screenRecording: null, installed: true, downloadUrl: "https://ndi.link/NDIRedistV6", defaultRate: "50" })),
  decklinkInfo: vi.fn(async () => NO_DECKLINK as DeckLinkInfo),
  openScreenRecordingSettings: vi.fn(async () => {}),
  outputLimit: vi.fn(async (): Promise<OutputLimitView> => ({ used: 0, limit: 1, free: true, upgradeTo: 8, running: [], refused: [] })),
  outputWouldCover: vi.fn(async (_id: string) => false),
  outputCoverAccept: vi.fn(async (_id: string) => {}),
}));
const dialog = vi.hoisted(() => ({ ask: vi.fn(async (_m: string, _o: unknown) => true) }));
vi.mock("@tauri-apps/plugin-dialog", () => dialog);
const lic = vi.hoisted(() => ({
  cloudLinks: vi.fn(async () => ({ account: "", pricing: "", download: "", billing: "https://account.example/billing" })),
  openInBrowser: vi.fn(async (_url: string) => {}),
}));
vi.mock("$lib/api/license", () => ({ cloudLinks: lic.cloudLinks }));
vi.mock("$lib/components/license/open", () => ({ openInBrowser: lic.openInBrowser }));
const BM = "https://www.blackmagicdesign.com/support/family/capture-and-playback";
const NO_DECKLINK = vi.hoisted(() => ({
  offered: true,
  available: true,
  installed: false,
  apiVersion: null,
  devices: [],
  downloadUrl: "https://www.blackmagicdesign.com/support/family/capture-and-playback",
  defaultMode: "1080i50",
  message: null,
}));
vi.mock("$lib/api/outputs", () => out);
vi.mock("$lib/api/screens", () => ({
  listScreenDocs: vi.fn(async () => [{ id: "s1", name: "Main program", width: 1920, height: 1080, background: "transparent", layerCount: 2, updatedAt: "" }]),
}));
const api = vi.hoisted(() => ({
  handlers: new Map<string, (p: unknown) => void>(),
  getPrefs: vi.fn(),
  setPrefs: vi.fn(async (p: unknown) => p),
}));
vi.mock("$lib/api", () => ({
  getPrefs: api.getPrefs,
  setPrefs: api.setPrefs,
  toAppError: (e: unknown) => ({ code: "internal", message: String(e) }),
  on: (event: string, h: (p: unknown) => void) => {
    api.handlers.set(event, h);
    return () => api.handlers.delete(event);
  },
}));

import { prefs } from "$lib/stores/prefs.svelte";
import { project } from "$lib/stores/project.svelte";
import OutputsPane from "../panes/OutputsPane.svelte";

const disp = (id: string, x: number, patch: Partial<DisplayInfo> = {}): DisplayInfo => ({
  id,
  name: `Display ${id}`,
  edidKey: "",
  x,
  y: 0,
  width: 1920,
  height: 1080,
  refreshHz: 60,
  primary: false,
  hasMainWindow: false,
  ...patch,
});
const DISPLAYS = [disp("main", 0, { name: "DELL U2720Q", hasMainWindow: true, primary: true }), disp("side", 1920, { name: "ASUS PA248QV" })];
const base: Prefs = { theme: "dark", backup: { enabled: true, intervalMinutes: 15, retention: 10 } };
const fill: OutputConfig = {
  id: "o1",
  kind: "display",
  name: "Output 1",
  enabled: true,
  display: { id: "side", name: "ASUS PA248QV", edidKey: "", width: 1920, height: 1080 },
  screenId: "s1",
  mode: "fill",
  background: { kind: "black" },
  keyOf: null,
  alwaysOnTop: true,
};
const flush = async () => {
  for (let i = 0; i < 4; i++) await tick();
  await new Promise((r) => setTimeout(r, 0));
  await tick();
};

beforeEach(() => {
  vi.clearAllMocks();
  out.watchDisplays.mockResolvedValue(DISPLAYS);
  out.outputLimit.mockResolvedValue({ used: 0, limit: 1, free: true, upgradeTo: 8, running: [], refused: [] });
  out.decklinkInfo.mockResolvedValue(NO_DECKLINK as DeckLinkInfo);
  out.ndiInfo.mockResolvedValue({ available: true, note: null, screenRecording: null, installed: true, downloadUrl: "https://ndi.link/NDIRedistV6", defaultRate: "50" });
  prefs.set(base);
  project.current = null;
});
afterEach(() => cleanup());

describe("Preferences › Outputs", () => {
  it("on macOS: display outputs as on Windows, no NDI® (the core says it isn't available)", async () => {
    const ua = vi.spyOn(navigator, "userAgent", "get").mockReturnValue("Mozilla/5.0 (Macintosh; Intel Mac OS X 14_6) AppleWebKit/605.1.15 (KHTML, like Gecko)");
    out.ndiInfo.mockResolvedValue({ available: false, note: null, screenRecording: null, installed: false, downloadUrl: "https://ndi.link/NDIRedistV6", defaultRate: "50" });
    try {
      render(OutputsPane);
      await flush();
      expect(out.watchDisplays).toHaveBeenCalledWith(true);
      expect(within(screen.getByRole("list", { name: "Displays" })).getByText("DELL U2720Q")).toBeTruthy();
      expect(screen.getByRole("button", { name: "Add output" })).toBeTruthy();
      expect(screen.queryByRole("button", { name: /NDI/ })).toBeNull();
    } finally {
      ua.mockRestore();
    }
  });

  it("watches displays while shown and draws the map", async () => {
    const { unmount } = render(OutputsPane);
    await flush();
    expect(out.watchDisplays).toHaveBeenCalledWith(true);
    const map = screen.getByRole("list", { name: "Displays" });
    expect(within(map).getByText("DELL U2720Q")).toBeTruthy();
    expect(within(map).getByText("Main window")).toBeTruthy();
    expect(within(map).getAllByText("1920×1080 · 60 Hz")).toHaveLength(2);
    // Plugged in: the map follows.
    api.handlers.get("displays-changed")?.([...DISPLAYS, disp("third", 3840, { name: "LG 24MB35" })]);
    await flush();
    expect(within(map).getByText("LG 24MB35")).toBeTruthy();
    unmount();
    expect(out.watchDisplays).toHaveBeenLastCalledWith(false);
    expect(api.handlers.has("displays-changed")).toBe(false);
  });

  it("adds an output on a free display, off; no project: the screen select says so", async () => {
    render(OutputsPane);
    await flush();
    await fireEvent.click(screen.getByRole("button", { name: "Add output" }));
    await flush();
    const saved = api.setPrefs.mock.calls.at(-1)?.[0] as Prefs;
    expect(saved.outputs).toEqual([expect.objectContaining({ name: "Output 1", enabled: false, display: expect.objectContaining({ id: "side" }), screenId: null })]);
    const select = screen.getByRole("combobox", { name: "Screen" }) as HTMLSelectElement;
    expect(select.disabled).toBe(true);
    expect(select.selectedOptions[0].textContent).toBe("Open a project to choose a screen");
  });

  it("adds an NDI® output with the region's rate; its row, status and the trademark line", async () => {
    project.current = { path: "p", name: "P", createdAt: "", settings: {} } as unknown as typeof project.current;
    out.ndiInfo.mockResolvedValue({ available: true, note: null, screenRecording: null, installed: false, downloadUrl: "https://ndi.link/NDIRedistV6", defaultRate: "59.94" });
    render(OutputsPane);
    await flush();
    expect(screen.getByText("NDI® is a registered trademark of Vizrt NDI AB.")).toBeTruthy();
    expect(screen.getByText(/need the free NDI® Runtime/)).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Add NDI® output" }));
    await flush();
    const saved = (api.setPrefs.mock.calls.at(-1)?.[0] as Prefs).outputs![0];
    expect(saved).toMatchObject({ kind: "ndi", name: "Kinetra Main program", enabled: false, screenId: "s1", ndi: { rate: "59.94", alpha: true } });
    prefs.set({ ...base, uiMode: "simple", outputs: [saved] });
    api.handlers.get("outputs-changed")?.([
      { id: saved.id, state: "showing", displayId: null, frameLocked: null, pattern: null, message: null, ndi: { receivers: 1, program: true, preview: false, dropping: false } },
    ]);
    await flush();
    const row = document.querySelector<HTMLElement>(`li[data-output="${saved.id}"]`)!;
    expect(within(row).getByRole("status").textContent).toContain("On program");
    expect(within(row).getByText("Beta")).toBeTruthy();
    expect(within(row).getByRole("link", { name: /About NDI®/ }).getAttribute("href")).toBe("https://ndi.video");
    expect((within(row).getByRole("combobox", { name: "Frame rate" }) as HTMLSelectElement).value).toBe("59.94");
    // Simple mode hides the Advanced settings and says so.
    expect(within(row).queryByRole("textbox", { name: "NDI® groups" })).toBeNull();
    expect(screen.getByText(/More NDI® settings/)).toBeTruthy();
    // The runtime missing: amber, with the download link.
    api.handlers.get("outputs-changed")?.([{ id: saved.id, state: "ndiMissing", displayId: null, frameLocked: null, pattern: null, message: null, ndi: { receivers: 0, program: false, preview: false, dropping: false } }]);
    await flush();
    expect(within(row).getByRole("status").textContent).toContain("NDI® Runtime not installed");
    expect(within(row).getByRole("link", { name: /Download/ }).getAttribute("href")).toBe("https://ndi.link/NDIRedistV6");
    // Back from installing it: the window's focus asks again (which starts waiting outputs), once installed no more.
    const asked = out.ndiInfo.mock.calls.length;
    out.ndiInfo.mockResolvedValue({ available: true, note: null, screenRecording: null, installed: true, downloadUrl: "https://ndi.link/NDIRedistV6", defaultRate: "59.94" });
    window.dispatchEvent(new Event("focus"));
    await flush();
    expect(out.ndiInfo.mock.calls.length).toBe(asked + 1);
    expect(screen.queryByText(/need the free NDI® Runtime/)).toBeNull();
    window.dispatchEvent(new Event("focus"));
    await flush();
    expect(out.ndiInfo.mock.calls.length).toBe(asked + 1);
  });

  it("on a Canary Mac: the permission note, Screen Recording off with System Settings, and the row's link", async () => {
    project.current = { path: "p", name: "P", createdAt: "", settings: {} } as unknown as typeof project.current;
    const note = "On a Mac, NDI® outputs need Screen Recording permission for Kinetra. macOS asks again after each Kinetra update.";
    out.ndiInfo.mockResolvedValue({ available: true, note, screenRecording: false, installed: true, downloadUrl: "https://ndi.link/NDIRedistV6", defaultRate: "50" });
    const ndiOut: OutputConfig = { ...fill, id: "n1", kind: "ndi", name: "Kinetra Main", ndi: { rate: "50", alpha: true, premultiplied: false, groups: null, bus: "program" } };
    prefs.set({ ...base, outputs: [ndiOut] });
    render(OutputsPane);
    await flush();
    expect(screen.getByText(note)).toBeTruthy();
    expect(screen.getByText(/Screen Recording is off for Kinetra\./)).toBeTruthy();
    expect(screen.getAllByRole("link", { name: /Open System Settings/ })).toHaveLength(1);
    api.handlers.get("outputs-changed")?.([
      { id: "n1", state: "failed", displayId: null, frameLocked: null, pattern: null, message: "Screen Recording is off for Kinetra", ndi: { receivers: 0, program: false, preview: false, dropping: false } },
    ]);
    await flush();
    const row = document.querySelector<HTMLElement>('li[data-output="n1"]')!;
    expect(within(row).getByRole("status").textContent).toContain("Screen Recording is off for Kinetra");
    expect(within(row).getByRole("link", { name: /Open System Settings/ })).toBeTruthy();
    // Back from System Settings with it on: asked again; the note goes.
    out.ndiInfo.mockResolvedValue({ available: true, note, screenRecording: true, installed: true, downloadUrl: "https://ndi.link/NDIRedistV6", defaultRate: "50" });
    window.dispatchEvent(new Event("focus"));
    await flush();
    expect(screen.queryByText(/Screen Recording is off for Kinetra\./)).toBeNull();
  });

  it("on a Mac that can't run NDI®: the reason, no Add button", async () => {
    out.ndiInfo.mockResolvedValue({ available: false, note: "NDI® output on a Mac needs macOS 14 or later.", screenRecording: null, installed: true, downloadUrl: "https://ndi.link/NDIRedistV6", defaultRate: "50" });
    render(OutputsPane);
    await flush();
    expect(screen.getByText("NDI® output on a Mac needs macOS 14 or later.")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Add NDI® output" })).toBeNull();
  });

  it("shows status, switches, and test patterns pressed while showing", async () => {
    prefs.set({ ...base, outputs: [fill] });
    project.current = { path: "p", name: "P", createdAt: "", settings: {} } as unknown as typeof project.current;
    out.listOutputs.mockResolvedValue([{ id: "o1", state: "showing", displayId: "side", frameLocked: null, pattern: null, message: null }]);
    render(OutputsPane);
    await flush();
    const row = document.querySelector<HTMLElement>('li[data-output="o1"]')!;
    expect(within(row).getByRole("status").textContent).toContain("Showing");
    expect((screen.getByRole("combobox", { name: "Screen" }) as HTMLSelectElement).value).toBe("s1");

    await fireEvent.click(screen.getByRole("button", { name: "Bars" }));
    expect(out.outputTestPattern).toHaveBeenCalledWith("o1", "bars");
    await flush();
    expect(screen.getByRole("button", { name: "Bars" }).getAttribute("aria-pressed")).toBe("true");
    await fireEvent.click(screen.getByRole("button", { name: "Back to screen" }));
    expect(out.outputTestPattern).toHaveBeenLastCalledWith("o1", null);

    // The core reports the display gone: amber text, no tally.
    api.handlers.get("outputs-changed")?.([{ id: "o1", state: "displayMissing", displayId: null, frameLocked: null, pattern: null, message: null }]);
    await flush();
    expect(screen.getByRole("status").textContent).toContain("Display disconnected");

    await fireEvent.click(screen.getByRole("switch", { name: "Show Output 1" }));
    await flush();
    expect((api.setPrefs.mock.calls.at(-1)?.[0] as Prefs).outputs?.[0].enabled).toBe(false);
  });

  it("a stable build offers no DeckLink: no Add button, no DeckLink section", async () => {
    project.current = { path: "p", name: "P", createdAt: "", settings: {} } as unknown as typeof project.current;
    out.decklinkInfo.mockResolvedValue({ ...NO_DECKLINK, offered: false, available: false, installed: false } as DeckLinkInfo);
    render(OutputsPane);
    await flush();
    expect(screen.queryByRole("button", { name: "Add DeckLink output" })).toBeNull();
    expect(document.querySelector("[data-decklink]")).toBeNull();
    expect(screen.queryByText(/Send feedback/)).toBeNull();
    // NDI® keeps its Add button.
    expect(screen.getByRole("button", { name: "Add NDI® output" })).toBeTruthy();
  });

  it("a canary build offers DeckLink: the Add button with Desktop Video and a card", async () => {
    project.current = { path: "p", name: "P", createdAt: "", settings: {} } as unknown as typeof project.current;
    out.decklinkInfo.mockResolvedValue({ ...NO_DECKLINK, installed: true, apiVersion: "12.0", devices: [DEV] } as DeckLinkInfo);
    render(OutputsPane);
    await flush();
    expect(screen.getByRole("button", { name: "Add DeckLink output" })).toBeTruthy();
    expect(document.querySelector("[data-decklink]")).toBeTruthy();
  });

  it("DeckLink without Desktop Video: no Add button, the reason with Blackmagic's link", async () => {
    render(OutputsPane);
    await flush();
    expect(screen.queryByRole("button", { name: "Add DeckLink output" })).toBeNull();
    const note = document.querySelector<HTMLElement>("[data-decklink-missing]")!;
    expect(note.textContent).toContain("Blackmagic Desktop Video is not installed.");
    expect(within(note).getByRole("link", { name: "Download" }).getAttribute("href")).toBe(BM);
  });

  it("on a Mac that can't run DeckLink: only the reason, no Add button, even without Desktop Video", async () => {
    for (const installed of [true, false]) {
      out.decklinkInfo.mockResolvedValue({ ...NO_DECKLINK, available: false, installed, devices: installed ? [DEV] : [], message: "DeckLink output on a Mac needs Apple silicon." } as DeckLinkInfo);
      const { unmount } = render(OutputsPane);
      await flush();
      const note = document.querySelector<HTMLElement>("[data-decklink-unsupported]")!;
      expect(note.textContent).toBe("DeckLink output on a Mac needs Apple silicon.");
      expect(document.querySelector("[data-decklink-missing]")).toBeNull();
      expect(screen.queryByRole("list", { name: "DeckLink devices" })).toBeNull();
      expect(screen.queryByRole("button", { name: "Add DeckLink output" })).toBeNull();
      expect(screen.queryByRole("button", { name: "Refresh" })).toBeNull();
      unmount();
    }
  });

  it("on a Mac that can run DeckLink: the Add button; Screen Recording off links to System Settings", async () => {
    project.current = { path: "p", name: "P", createdAt: "", settings: {} } as unknown as typeof project.current;
    out.decklinkInfo.mockResolvedValue({ ...NO_DECKLINK, installed: true, apiVersion: "12.0", devices: [DEV] } as DeckLinkInfo);
    render(OutputsPane);
    await flush();
    await fireEvent.click(screen.getByRole("button", { name: "Add DeckLink output" }));
    await flush();
    const saved = (api.setPrefs.mock.calls.at(-1)?.[0] as Prefs).outputs![0];
    prefs.set({ ...base, outputs: [saved] });
    await flush();
    api.handlers.get("outputs-changed")?.([{ id: saved.id, state: "failed", displayId: null, frameLocked: null, pattern: null, message: "Screen Recording is off for Kinetra" }]);
    await flush();
    const row = document.querySelector<HTMLElement>(`li[data-output="${saved.id}"]`)!;
    expect(within(row).getByRole("status").textContent).toContain("Screen Recording is off for Kinetra");
    await fireEvent.click(within(row).getByRole("link", { name: /Open System Settings/ }));
    await flush();
    expect(out.openScreenRecordingSettings).toHaveBeenCalled();
  });

  it("adds a DeckLink output; keying, key level, fill alpha and the live status", async () => {
    project.current = { path: "p", name: "P", createdAt: "", settings: {} } as unknown as typeof project.current;
    out.decklinkInfo.mockResolvedValue({ ...NO_DECKLINK, installed: true, apiVersion: "12.0", devices: [DEV] } as DeckLinkInfo);
    render(OutputsPane);
    await flush();
    await fireEvent.click(screen.getByRole("button", { name: "Add DeckLink output" }));
    await flush();
    const saved = (api.setPrefs.mock.calls.at(-1)?.[0] as Prefs).outputs![0];
    expect(saved).toMatchObject({ kind: "decklink", name: "DeckLink 4K Extreme", enabled: false, screenId: "s1", decklink: { device: "p2-0", mode: "1080i50", keying: "none", autoStart: false } });
    prefs.set({ ...base, outputs: [saved] });
    await flush();
    const row = document.querySelector<HTMLElement>(`li[data-output="${saved.id}"]`)!;
    // Experimental (canary builds only) until it has been tested with real cards; feedback goes to the public board.
    expect(within(row).getByText("Experimental")).toBeTruthy();
    // The section says only "Experimental", shown even with hints off, not behind a "?".
    const warning = screen.getAllByText("Experimental").find((e) => e.matches("p.desc"));
    expect(warning).toBeTruthy();
    expect(screen.queryByText(/haven't tested this with every card/)).toBeNull();
    expect(screen.getByRole("link", { name: /Send feedback/ }).getAttribute("href")).toBe("https://feedback.kinetra.live/suggestions/new");
    // Fill only: no key level or fill alpha.
    expect(within(row).queryByText("Fill alpha")).toBeNull();
    await fireEvent.click(within(row).getByRole("radio", { name: "Internal key" }));
    await flush();
    const keyed = (api.setPrefs.mock.calls.at(-1)?.[0] as Prefs).outputs![0];
    expect(keyed.decklink).toMatchObject({ keying: "internal", mode: "1080i50" });
    prefs.set({ ...base, outputs: [keyed] });
    await flush();
    const level = within(row).getByRole("spinbutton", { name: "Key level" }) as HTMLInputElement;
    await fireEvent.input(level, { target: { value: "300" } });
    await fireEvent.change(level);
    await flush();
    expect((api.setPrefs.mock.calls.at(-1)?.[0] as Prefs).outputs![0].decklink!.keyLevel).toBe(255);
    expect(within(row).getByText("Fill alpha")).toBeTruthy();
    // Playing: red tally, mode, reference and the counters.
    api.handlers.get("outputs-changed")?.([
      { id: saved.id, state: "showing", displayId: null, frameLocked: null, pattern: null, message: null, decklink: { running: true, reference: "notLocked", late: 2, dropped: 0, letterboxed: true } },
    ]);
    await flush();
    expect(within(row).getByRole("status").textContent).toContain("Playing");
    const info = row.querySelector<HTMLElement>("[data-live]")!;
    expect(info.textContent).toContain("Reference: not locked");
    expect(info.textContent).toContain("2 late");
    expect(info.textContent).toContain("0 dropped");
    expect(within(row).getByText(/plays letterboxed/)).toBeTruthy();
  });
});

const DEV: DeckLinkDevice = {
  id: "p2-0",
  name: "DeckLink 4K Extreme",
  model: "DeckLink 4K Extreme",
  internalKeying: true,
  externalKeying: true,
  modes: ["1080i50", "1080p50", "2160p50"],
  keyModes: ["1080i50", "1080p50"],
};

describe("Preferences › Outputs: the plan's output limit", () => {
  const second: OutputConfig = { ...fill, id: "o2", name: "Stage", enabled: false, display: { ...fill.display, id: "main" } };
  const limited = (refused: OutputLimitView["refused"]): OutputLimitView => ({ used: 1, limit: 1, free: true, upgradeTo: 8, running: ["Program"], refused });

  it("shows how many outputs are in use, and follows output-limit", async () => {
    prefs.set({ ...base, outputs: [fill, second] });
    out.outputLimit.mockResolvedValue({ used: 0, limit: 1, free: true, upgradeTo: 8, running: [], refused: [] });
    render(OutputsPane);
    await flush();
    expect(screen.getByText("0 of 1 in use")).toBeTruthy();
    api.handlers.get("output-limit")?.(limited([]));
    await flush();
    expect(screen.getByText("1 of 1 in use")).toBeTruthy();
  });

  it("no count without outputs", async () => {
    render(OutputsPane);
    await flush();
    expect(screen.queryByText(/in use/)).toBeNull();
  });

  it("a turn-on above the limit: the message under that output names what runs, with the upgrade link", async () => {
    prefs.set({ ...base, outputs: [fill, second] });
    out.outputLimit.mockResolvedValue(limited([{ id: "o2", name: "Stage", reason: "turnOn" }]));
    render(OutputsPane);
    await flush();
    const msg = document.querySelector("[data-output-limit='turnOn']") as HTMLElement;
    expect(msg).toBeTruthy();
    expect(msg.textContent?.replace(/\s+/g, " ").trim()).toBe(
      "Kinetra Free runs 1 output at a time. Turn off Program first, or upgrade to Pro for up to 8.",
    );
    // It sits right after Stage's row.
    const names = [...(msg.previousElementSibling?.querySelectorAll("input") ?? [])].map((i) => (i as HTMLInputElement).value);
    expect(names).toContain("Stage");
    await fireEvent.click(within(msg).getByRole("link", { name: "upgrade to Pro" }));
    await flush();
    expect(lic.openInBrowser).toHaveBeenCalledWith("https://account.example/billing");
  });

  it("an output that didn't start at launch says so", async () => {
    prefs.set({ ...base, outputs: [fill, second] });
    out.outputLimit.mockResolvedValue(limited([{ id: "o2", name: "Stage", reason: "start" }]));
    render(OutputsPane);
    await flush();
    const msg = document.querySelector("[data-output-limit='start']") as HTMLElement;
    expect(msg.textContent?.replace(/\s+/g, " ").trim()).toBe(
      "Didn't start. Kinetra Free runs 1 output at a time. Turn off Program first, or upgrade to Pro for up to 8.",
    );
  });

  it("after an upgrade, an output that didn't start says how to start it, with no upgrade offer", async () => {
    prefs.set({ ...base, outputs: [fill, second] });
    out.outputLimit.mockResolvedValue({ used: 1, limit: 8, free: false, upgradeTo: null, running: ["Program"], refused: [{ id: "o2", name: "Stage", reason: "start" }] });
    render(OutputsPane);
    await flush();
    const msg = document.querySelector("[data-output-limit='start']") as HTMLElement;
    expect(msg.textContent?.replace(/\s+/g, " ").trim()).toBe("Didn't start when Kinetra opened. Turn it on to start it.");
    expect(within(msg).queryByRole("link")).toBeNull();
  });

  it("paid plans get no upgrade offer", async () => {
    prefs.set({ ...base, outputs: [fill, second] });
    out.outputLimit.mockResolvedValue({ used: 8, limit: 8, free: false, upgradeTo: null, running: ["A", "B", "C", "D", "E", "F", "G", "H"], refused: [{ id: "o2", name: "Stage", reason: "turnOn" }] });
    render(OutputsPane);
    await flush();
    const msg = document.querySelector("[data-output-limit='turnOn']") as HTMLElement;
    expect(msg.textContent?.replace(/\s+/g, " ").trim()).toBe("Your plan runs 8 outputs at a time. Turn one off first.");
    expect(within(msg).queryByRole("link")).toBeNull();
  });
});

describe("Preferences › Outputs: an output over Kinetra's own display", () => {
  const stage: OutputConfig = { ...fill, id: "o2", name: "Stage", enabled: false, display: { ...fill.display, id: "main" } };
  const setTo = () => api.setPrefs.mock.calls.map((c) => (c[0] as Prefs).outputs?.find((o) => o.id === "o2")?.enabled);

  it("turning it on asks first; Cancel leaves it off and the switch back off", async () => {
    prefs.set({ ...base, outputs: [stage] });
    out.outputWouldCover.mockResolvedValue(true);
    dialog.ask.mockResolvedValueOnce(false);
    render(OutputsPane);
    await flush();
    await fireEvent.click(screen.getByRole("switch", { name: "Show Stage" }));
    await flush();
    expect(out.outputWouldCover).toHaveBeenCalledWith("o2");
    expect(dialog.ask.mock.calls[0][0]).toContain("hold Esc for 5 seconds");
    expect(setTo()).not.toContain(true);
    expect(out.outputCoverAccept).not.toHaveBeenCalled();
    expect(screen.getByRole("switch", { name: "Show Stage" }).getAttribute("aria-checked")).toBe("false");

    // Turn on: recorded, then saved on.
    dialog.ask.mockResolvedValueOnce(true);
    await fireEvent.click(screen.getByRole("switch", { name: "Show Stage" }));
    await flush();
    expect(out.outputCoverAccept).toHaveBeenCalledWith("o2");
    expect(setTo().at(-1)).toBe(true);
    out.outputWouldCover.mockResolvedValue(false);
  });

  it("held back at launch: says why, and Turn on goes through the same warning", async () => {
    prefs.set({ ...base, outputs: [stage] });
    out.outputLimit.mockResolvedValue({ used: 0, limit: 8, free: false, upgradeTo: null, running: [], refused: [{ id: "o2", name: "Stage", reason: "cover" }] });
    out.outputWouldCover.mockResolvedValue(true);
    render(OutputsPane);
    await flush();
    const msg = document.querySelector("[data-output-limit='cover']") as HTMLElement;
    expect(msg.textContent?.replace(/\s+/g, " ").trim()).toBe("Didn't start, so it doesn't cover Kinetra. Turn on");
    await fireEvent.click(within(msg).getByRole("link", { name: "Turn on" }));
    await flush();
    expect(dialog.ask).toHaveBeenCalledTimes(1);
    expect(out.outputCoverAccept).toHaveBeenCalledWith("o2");
    expect(setTo().at(-1)).toBe(true);
    out.outputWouldCover.mockResolvedValue(false);
  });
});
