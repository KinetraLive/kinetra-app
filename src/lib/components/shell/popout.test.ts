// Pop-out windows in the shell: which pages can pop out, the top bar's Pop out, a pop-out's
// frame (no sidebar or top bar, PopHeader with Pop in), and the main window following Pop in.
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import type { UiState } from "$lib/types";

type Handler = (payload: unknown) => void;
const events = vi.hoisted(() => ({ handlers: new Map<string, Handler>() }));
const api = vi.hoisted(() => ({
  on: vi.fn((event: string, h: Handler) => {
    events.handlers.set(event, h);
    return () => events.handlers.delete(event);
  }),
  serverStatus: vi.fn(async () => ({ state: "stopped" })),
  getUiState: vi.fn(),
  setUiState: vi.fn(async (v: unknown) => v),
  listRecents: vi.fn(async () => []),
  listScreens: vi.fn(async () => []),
  openPreferences: vi.fn(),
  openPopout: vi.fn(async () => "pop-1"),
  popIn: vi.fn(async () => {}),
}));
vi.mock("$lib/api", () => ({
  ...api,
  toAppError: (e: unknown) => ({ code: "internal", message: String(e) }),
}));
vi.mock("$lib/api/popouts", () => api);
vi.mock("$lib/api/live", () => api);
const nav = vi.hoisted(() => ({
  goto: vi.fn(async (_url: string) => {}),
  afterNavigate: vi.fn(),
  beforeNavigate: vi.fn(),
}));
vi.mock("$app/navigation", () => nav);
const pageState = vi.hoisted(() => ({ page: { url: new URL("http://localhost/control") } }));
vi.mock("$app/state", () => pageState);

import AppShell from "./AppShell.svelte";
import TopBar from "./TopBar.svelte";
import { canPopOut, pageTitle } from "./popout";
import { project } from "$lib/stores/project.svelte";
import { uiState } from "$lib/stores/uiState.svelte";

const g = globalThis as { __TAURI_INTERNALS__?: unknown };
const asWindow = (label: string) => (g.__TAURI_INTERNALS__ = { metadata: { currentWindow: { label } } });

beforeAll(async () => {
  await import("./PopHeader.svelte");
  await import("./StatusCard.svelte");
  await import("./OnAirChip.svelte"); // the top bar's lazy on-air chip
});
beforeEach(() => {
  vi.clearAllMocks();
  events.handlers.clear();
  pageState.page.url = new URL("http://localhost/control");
  project.current = { path: "C:\\shows\\a", name: "A", createdAt: "", settings: { port: 7770, lanAccess: false, defaultResolution: { width: 1920, height: 1080 } } };
  uiState.set({ sidebarPinned: false, control: { view: "grid", gridColumns: 2, selectedScreenId: null, hiddenScreenIds: [], liveEdit: "immediate", hotkeys: {}, automationOff: false } } as UiState);
});
afterEach(() => {
  cleanup();
  delete g.__TAURI_INTERNALS__;
});

describe("which pages pop out", () => {
  it("the app's pages and their items, nothing else", () => {
    for (const ok of ["/control", "/dashboard", "/screens/abc", "/templates/t-1", "/flows/f_2"]) expect(canPopOut(ok), ok).toBe(true);
    for (const bad of ["/", "/settings", "/preferences", "/sources/x", "/screens/", "/screens/a/b", "/control/x"]) expect(canPopOut(bad), bad).toBe(false);
    expect(pageTitle("/screens/abc")).toBe("Screens");
    expect(pageTitle("/control")).toBe("Control");
  });
});

describe("Pop out", () => {
  it("the top bar's button opens this page in its own window", async () => {
    render(TopBar);
    await fireEvent.click(screen.getByRole("button", { name: "Pop out this page" }));
    await vi.waitFor(() => expect(api.openPopout).toHaveBeenCalledWith({ kind: "page", route: "/control" }, "Control"));
  });

  it("no button on a page that can't pop out", () => {
    pageState.page.url = new URL("http://localhost/settings");
    render(TopBar);
    expect(screen.queryByRole("button", { name: "Pop out this page" })).toBeNull();
  });
});

describe("a pop-out window", () => {
  it("shows the page without the sidebar or top bar, with the page's name and Pop in", async () => {
    asWindow("pop-abc");
    render(AppShell);
    expect(await screen.findByRole("heading", { name: "Control" })).toBeTruthy();
    expect(screen.queryByRole("navigation")).toBeNull();
    expect(screen.queryByRole("button", { name: "Pop out this page" })).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Pop in" }));
    expect(api.popIn).toHaveBeenCalledWith("/control");
  });

  it("an item page of the previous project goes to its section when the project changes", async () => {
    asWindow("pop-abc");
    pageState.page.url = new URL("http://localhost/screens/s1");
    render(AppShell);
    await vi.waitFor(() => expect(screen.getByRole("heading", { name: "Screens" })).toBeTruthy());
    project.current = { ...project.current!, path: "C:\\shows\\b" };
    await vi.waitFor(() => expect(nav.goto).toHaveBeenCalledWith("/screens"));
  });

  it("the main window follows a pop-out's Pop in; a pop-out doesn't listen", () => {
    render(AppShell);
    events.handlers.get("navigate")?.({ route: "/sources" });
    expect(nav.goto).toHaveBeenCalledWith("/sources");
    cleanup();
    events.handlers.clear();
    asWindow("pop-abc");
    render(AppShell);
    expect(events.handlers.has("navigate")).toBe(false);
  });
});
