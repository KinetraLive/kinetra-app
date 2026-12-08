// Control's parts in their own windows (/pop/<part>/<screen>) and Control's Pop out buttons.
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import type { LiveLayerView, LiveScreenView, ServerStatus, SourceSummary, UiState } from "$lib/types";

beforeAll(async () => {
  await Promise.all([
    import("$lib/components/control/SourcesStrip.svelte"),
    import("$lib/components/control/LayerBody.svelte"),
    import("$lib/components/control/commands.svelte"),
  ]);
});

const api = vi.hoisted(() => ({
  remoteView: vi.fn(async () => ({ state: "off", on: false, takeLocked: false, crew: [], showId: null, crewUrl: null, controllerUrl: null, serverVersion: null, rttMs: null, licenseWarning: null, lastError: null, hasShowId: false, available: true, screensHidden: 0 })),
  cuePosition: vi.fn(async () => ({ current: null, next: null })),
  remoteDiagWatch: vi.fn(async () => null),
  licenseView: vi.fn(async () => null),
  serverStatus: vi.fn(),
  listScreens: vi.fn(),
  liveShow: vi.fn(),
  liveHide: vi.fn(),
  setLayerFields: vi.fn(),
  liveClear: vi.fn(),
  liveClearAll: vi.fn(),
  livePanic: vi.fn(),
  getScreen: vi.fn(async () => {
    throw new Error("no doc");
  }),
  getTemplateMeta: vi.fn(),
  setLayerVariant: vi.fn(),
  listSources: vi.fn(),
  stepSource: vi.fn(),
  listTemplates: vi.fn(async () => []),
  getUiState: vi.fn(),
  setUiState: vi.fn(async (v: unknown) => v),
  on: vi.fn(() => () => {}),
  setTimer: vi.fn(),
  setAutoAdvance: vi.fn(),
  listFlows: vi.fn(async () => []),
  getFlow: vi.fn(),
  runFlow: vi.fn(),
  stopFlow: vi.fn(),
  setFlowArmed: vi.fn(),
  listRecipeInstances: vi.fn(async () => []),
  openPopout: vi.fn(async () => "pop-1"),
  closePopout: vi.fn(async () => {}),
  popIn: vi.fn(),
}));
vi.mock("$lib/api/remote", () => api);
vi.mock("$lib/api/license", () => api);
vi.mock("$lib/api", () => ({
  ...api,
  toAppError: (e: unknown) => ({ code: "internal", message: e instanceof Error ? e.message : String(e) }),
}));
vi.mock("$lib/api/live", () => api);
vi.mock("$lib/api/screens", () => api);
vi.mock("$lib/api/control-calls", () => api);
vi.mock("$lib/api/sources", () => api);
vi.mock("$lib/api/templates", () => api);
vi.mock("$lib/api/automation", () => api);
vi.mock("$lib/api/recipes", () => api);
vi.mock("$lib/api/flows", () => api);
vi.mock("$lib/api/popouts", () => api);
vi.mock("$app/navigation", () => ({ goto: vi.fn(), afterNavigate: vi.fn(), beforeNavigate: vi.fn() }));
const pageState = vi.hoisted(() => ({ page: { url: new URL("http://localhost/pop/monitor/s1"), params: { kind: "monitor", screen: "s1" } as Record<string, string> } }));
vi.mock("$app/state", () => pageState);

class FakeIO {
  #cb: IntersectionObserverCallback;
  constructor(cb: IntersectionObserverCallback) {
    this.#cb = cb;
  }
  observe(el: Element) {
    this.#cb([{ target: el, isIntersecting: true }] as unknown as IntersectionObserverEntry[], this as unknown as IntersectionObserver);
  }
  unobserve() {}
  disconnect() {}
  takeRecords() {
    return [];
  }
}
class FakeRO {
  observe() {}
  unobserve() {}
  disconnect() {}
}
vi.stubGlobal("IntersectionObserver", FakeIO);
vi.stubGlobal("ResizeObserver", FakeRO);

import Panel from "./[kind]/[screen]/+page.svelte";
import ControlLayers from "$lib/components/control/ControlLayers.svelte";
import ControlTile from "$lib/components/control/ControlTile.svelte";
import CuesStrip from "$lib/components/control/CuesStrip.svelte";
import { ControlCtl } from "$lib/components/control/control.svelte";
import { popTitle } from "$lib/components/shell/pop-title.svelte";
import { uiState } from "$lib/stores/uiState.svelte";

const running = { state: "running", port: 7770, url: "http://127.0.0.1:7770", lanUrl: null } satisfies ServerStatus;
const layer = (id: string, onAir = false): LiveLayerView =>
  ({ id, name: id === "lower" ? "Lower third" : id, onAir, fields: {}, fieldDefs: [], pending: false }) as LiveLayerView;
const view = (id: string, layers: LiveLayerView[]): LiveScreenView => ({
  screen: { id, name: `Screen ${id}`, width: 1920, height: 1080, background: "transparent" },
  layers,
});
const guests = {
  id: "guests",
  name: "Guests",
  kind: "text",
  rowCount: 3,
  index: 1,
  current: { name: "Ada" },
  columns: [{ key: "name", label: "Name" }],
  usedBy: ["s1"],
  auto: null,
  nextAt: null,
  nowId: null,
  nextId: null,
  updatedAt: "2026-01-01T00:00:00Z",
} as unknown as SourceSummary;
const ui: UiState = {
  sidebarPinned: false,
  control: { view: "grid", gridColumns: 2, selectedScreenId: "s2", hiddenScreenIds: ["s1"], liveEdit: "onTake", hotkeys: {}, automationOff: false },
};
const flush = () => new Promise((r) => setTimeout(r, 0));
const g = globalThis as { __TAURI_INTERNALS__?: unknown };

async function open(kind: string, screenId = "s1", screens = [view("s1", [layer("logo"), layer("lower", true)]), view("s2", [])]) {
  pageState.page.params = { kind, screen: screenId };
  pageState.page.url = new URL(`http://localhost/pop/${kind}/${screenId}`);
  api.listScreens.mockResolvedValue(screens);
  const r = render(Panel);
  await flush();
  await flush();
  await tick();
  return r;
}

beforeEach(() => {
  vi.clearAllMocks();
  g.__TAURI_INTERNALS__ = { metadata: { currentWindow: { label: "pop-abc" } } };
  api.serverStatus.mockResolvedValue(running);
  api.listSources.mockResolvedValue([guests]);
  uiState.set(ui);
});
afterEach(() => {
  cleanup();
  delete g.__TAURI_INTERNALS__;
});

describe("a Control part in its own window", () => {
  it("Monitor: the screen's Program alone, on air, named in the header", async () => {
    await open("monitor");
    const frames = [...document.querySelectorAll("iframe")];
    expect(frames.map((f) => f.getAttribute("src"))).toEqual(["http://127.0.0.1:7770/screen/s1?mute=1"]);
    expect(screen.getByText("On air")).toBeTruthy();
    expect(popTitle.text).toBe("Screen s1 · Monitor");
  });

  it("Layers: the pinned screen's layers, even when the project hides that screen", async () => {
    await open("layers");
    expect(screen.getByRole("list", { name: "Layers of Screen s1, front to back" })).toBeTruthy();
    expect(screen.getByRole("heading", { name: "Screen s1" })).toBeTruthy();
    // No Pop out inside a pop-out.
    expect(screen.queryByRole("button", { name: /Pop out/ })).toBeNull();
    // Nothing about the window's pin reaches the project's layout.
    expect(api.setUiState).not.toHaveBeenCalled();
  });

  it("Cues and Sources", async () => {
    await open("cues");
    expect(screen.getByRole("heading", { name: "Cues" })).toBeTruthy();
    cleanup();
    await open("sources");
    await vi.waitFor(() => expect(screen.getByRole("heading", { name: "Sources" })).toBeTruthy());
    expect(screen.getByText("Guests")).toBeTruthy();
    expect(popTitle.text).toBe("Screen s1 · Sources");
  });

  it("a screen the project doesn't have says so, with Close", async () => {
    await open("layers", "gone");
    expect(screen.getByText("This screen isn't in this project.")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(api.closePopout).toHaveBeenCalledWith("pop-abc");
  });
});

describe("Control's Pop out buttons", () => {
  let ctl: ControlCtl;
  let stop = () => {};
  const v = () => view("s1", [layer("lower")]);
  beforeEach(async () => {
    delete g.__TAURI_INTERNALS__;
    uiState.set({ ...ui, control: { ...ui.control, selectedScreenId: "s1", hiddenScreenIds: [] } });
    api.listScreens.mockResolvedValue([v()]);
    ctl = new ControlCtl();
    stop = ctl.connect();
    await flush();
    await flush();
  });
  afterEach(() => stop());

  // One render per test: a second render() in the same test doesn't get delegated clicks.
  it("the layers panel's", async () => {
    render(ControlLayers, { ctl, view: v() });
    await fireEvent.click(screen.getByRole("button", { name: "Pop out layers of Screen s1" }));
    await vi.waitFor(() => expect(api.openPopout).toHaveBeenCalledWith({ kind: "layers", screen: "s1" }, "Screen s1 · Layers"));
  });

  it("the cue strip's, for the selected screen", async () => {
    render(CuesStrip, { ctl });
    await fireEvent.click(screen.getByRole("button", { name: "Pop out cues of Screen s1" }));
    await vi.waitFor(() => expect(api.openPopout).toHaveBeenCalledWith({ kind: "cues", screen: "s1" }, "Screen s1 · Cues"));
  });

  it("a screen tile's monitor", async () => {
    render(ControlTile, { view: v(), url: null, live: false, note: null, width: 300, selected: true, track: () => {}, onselect: () => {}, onclear: () => {} });
    await fireEvent.click(screen.getByRole("button", { name: "Pop out monitor of Screen s1" }));
    await vi.waitFor(() => expect(api.openPopout).toHaveBeenCalledWith({ kind: "monitor", screen: "s1" }, "Screen s1 · Monitor"));
  });
});
