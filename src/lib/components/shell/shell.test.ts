import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { tick } from "svelte";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import type { LiveLayerView, LiveScreenView, Project, RecentProject, ServerStatus, UiState } from "$lib/types";

const api = vi.hoisted(() => ({
  listRecents: vi.fn(),
  openProject: vi.fn(),
  closeProject: vi.fn(),
  currentProject: vi.fn(),
  getUiState: vi.fn(),
  setUiState: vi.fn(),
  getPrefs: vi.fn(),
  setPrefs: vi.fn(),
  serverStatus: vi.fn(),
  listScreens: vi.fn(async (): Promise<LiveScreenView[]> => []),
  on: vi.fn(),
  openPreferences: vi.fn(async (_section?: string) => {}),
}));
vi.mock("$lib/api", () => ({
  ...api,
  toAppError: (e: unknown) => ({ code: "internal", message: String(e) }),
}));
// Domain modules share the same mock functions (the split only changes where they are imported from).
vi.mock("$lib/api/live", () => api);


const nav = vi.hoisted(() => ({
  goto: vi.fn(async (_url: string) => {}),
  afterNavigate: vi.fn(),
  beforeNavigate: vi.fn(),
}));
vi.mock("$app/navigation", () => nav);

const pageState = vi.hoisted(() => ({ page: { url: new URL("http://localhost/templates") } }));
vi.mock("$app/state", () => pageState);

vi.mock("$lib/projectFlow", () => ({
  pickFolder: vi.fn(),
  openFolder: vi.fn(),
  revealInExplorer: vi.fn(),
  describeEntries: (n: number) => `${n} items`,
}));

import AppShell from "./AppShell.svelte";
import ProjectSwitcher from "./ProjectSwitcher.svelte";
import Sidebar from "./Sidebar.svelte";
import { sidebarWindow } from "./sidebar-state.svelte";
import TopBar from "./TopBar.svelte";
import { server } from "$lib/stores/output-server.svelte";
import { project } from "$lib/stores/project.svelte";
import { toasts } from "$lib/stores/toasts.svelte";
import { uiState } from "$lib/stores/uiState.svelte";
import { live } from "$lib/stores/live.svelte";

const current: Project = {
  path: "C:\\shows\\current",
  name: "Current Show",
  createdAt: "2026-01-02T10:00:00Z",
  settings: { port: 7770, lanAccess: false, defaultResolution: { width: 1920, height: 1080 } },
};

const recents: RecentProject[] = [
  { path: current.path, name: current.name, lastOpenedAt: "2026-10-01T00:00:00Z", missing: false },
  { path: "C:\\shows\\other", name: "Other Show", lastOpenedAt: "2026-09-01T00:00:00Z", missing: false },
  { path: "C:\\shows\\gone", name: "Gone Show", lastOpenedAt: "2026-08-01T00:00:00Z", missing: true },
];

const baseUi: UiState = {
  sidebarPinned: false,
  control: {
    view: "grid",
    gridColumns: 2,
    selectedScreenId: null,
    hiddenScreenIds: [],
    liveEdit: "immediate",
    hotkeys: {},
    automationOff: false,
  },
};

let unsubscribe = vi.fn();

beforeEach(() => {
  vi.clearAllMocks();
  unsubscribe = vi.fn();
  api.on.mockImplementation(() => unsubscribe);
  api.serverStatus.mockResolvedValue({ state: "stopped" });
  api.listRecents.mockResolvedValue(recents);
  api.closeProject.mockResolvedValue(undefined);
  api.setUiState.mockImplementation(async (v: UiState) => v);
  pageState.page.url = new URL("http://localhost/templates");
  project.current = current;
  project.recents = [];
  uiState.set(baseUi);
});

afterEach(() => {
  cleanup();
  toasts.clear();
  vi.restoreAllMocks();
});

// The sidebar's status card is a lazy chunk: loaded once here, so no test waits on it.
await import("./StatusCard.svelte");

describe("Logo", () => {
  it("links to the dashboard as Kinetra, with the brand logo for each theme", () => {
    render(TopBar);
    const logo = screen.getByRole("link", { name: "Kinetra" });
    expect(logo.getAttribute("href")).toBe("/dashboard");
    const imgs = [...logo.querySelectorAll("img")];
    expect(imgs.map((i) => i.className.split(" ")[0])).toEqual(["for-dark", "for-light"]);
    expect(imgs.every((i) => i.getAttribute("height") === "32")).toBe(true);
    // A stable build: no channel badge.
    expect(logo.textContent?.toLowerCase()).not.toContain("canary");
  });
});

describe("Sidebar", () => {
  const mode = () => document.querySelector(".sidebar")?.getAttribute("data-mode");
  const tip = () => document.querySelector<HTMLElement>(".sidebar .tip");
  /** A matchMedia stub for the 1600 px rule, with its change listener. */
  function stubWidth(wide: boolean) {
    let listener: ((e: MediaQueryListEvent) => void) | undefined;
    const mq = {
      matches: wide,
      addEventListener: (_: string, l: (e: MediaQueryListEvent) => void) => (listener = l),
      removeEventListener: vi.fn(),
    };
    const matchMedia = vi.fn(() => mq);
    vi.stubGlobal("matchMedia", matchMedia);
    return { mq, matchMedia, resize: (w: boolean) => listener?.({ matches: w } as MediaQueryListEvent) };
  }
  /** The top bar and the sidebar: labelled, the fold button sits in the top bar by the logo. */
  function renderNav() {
    render(TopBar);
    render(Sidebar);
  }
  afterEach(() => {
    vi.unstubAllGlobals();
    sidebarWindow.wide = false;
  });

  it("marks the active route with aria-current, neutral: no accent dot, no brackets", () => {
    render(Sidebar);
    expect(screen.getByRole("navigation", { name: "Main" })).toBeTruthy();
    const templates = screen.getByRole("link", { name: "Templates" });
    expect(templates.getAttribute("aria-current")).toBe("page");
    // Design B: the active item is a raised surface (CSS), never an accent dot; brackets (vf) are
    // only drawn on keyboard focus.
    expect(document.querySelector(".current-dot")).toBeNull();
    expect(templates.classList.contains("vf")).toBe(true);
    expect(templates.hasAttribute("data-selected")).toBe(false);
    const dashboard = screen.getByRole("link", { name: "Dashboard" });
    expect(dashboard.getAttribute("aria-current")).toBeNull();
    const prefs = screen.getByRole("link", { name: "Preferences" });
    expect(prefs.getAttribute("href")).toBe("/settings");
    expect(prefs.getAttribute("aria-current")).toBeNull();
  });

  it("with no choice it follows the window: labelled from 1600 px, icons below", async () => {
    const w = stubWidth(true);
    renderNav();
    await tick();
    expect(w.matchMedia).toHaveBeenCalledWith("(min-width: 1600px)");
    expect(mode()).toBe("labelled");
    expect(screen.getByRole("link", { name: "Control" }).textContent).toContain("Control");
    // The fold button is there at this width too.
    expect(screen.getByRole("button", { name: "Fold sidebar" }).getAttribute("aria-expanded")).toBe("true");
    // Narrower: folded, the names become tooltips.
    w.resize(false);
    await tick();
    expect(mode()).toBe("folded");
    expect(screen.getByRole("link", { name: "Control" }).textContent).not.toContain("Control");
    expect(screen.getByRole("button", { name: "Unfold sidebar" }).getAttribute("aria-expanded")).toBe("false");
    cleanup();
    expect(w.mq.removeEventListener).toHaveBeenCalled();
  });

  it("folds in a wide window and stays folded (sidebarFolded); unfolding pins it at any width", async () => {
    const w = stubWidth(true);
    const update = vi.spyOn(uiState, "update");
    renderNav();
    await tick();
    const fold = screen.getByRole("button", { name: "Fold sidebar" });
    // Neutral icon button: no accent fill.
    expect(fold.classList.contains("fill")).toBe(false);
    await fireEvent.click(fold);
    expect(update).toHaveBeenCalledWith({ ...baseUi, sidebarPinned: false, sidebarFolded: true });
    expect(api.setUiState).toHaveBeenCalledWith({ ...baseUi, sidebarPinned: false, sidebarFolded: true });
    await tick();
    expect(mode()).toBe("folded");
    // The choice holds whatever the width.
    w.resize(false);
    await tick();
    w.resize(true);
    await tick();
    expect(mode()).toBe("folded");
    await fireEvent.click(screen.getByRole("button", { name: "Unfold sidebar" }));
    expect(update).toHaveBeenLastCalledWith({ ...baseUi, sidebarPinned: true, sidebarFolded: false });
    await tick();
    w.resize(false);
    await tick();
    expect(mode()).toBe("labelled");
  });

  it("an old pinned sidebar stays labelled in a narrow window (the pin carries over)", async () => {
    stubWidth(false);
    uiState.set({ ...baseUi, sidebarPinned: true });
    renderNav();
    await tick();
    expect(mode()).toBe("labelled");
    expect(screen.getByRole("button", { name: "Fold sidebar" })).toBeTruthy();
  });

  it("Ctrl+B's command folds and unfolds the same way", async () => {
    stubWidth(false);
    const { toggleSidebar } = await import("./nav");
    render(Sidebar);
    await tick();
    expect(mode()).toBe("folded");
    await toggleSidebar();
    await tick();
    expect(uiState.value?.sidebarPinned).toBe(true);
    expect(mode()).toBe("labelled");
    await toggleSidebar();
    await tick();
    expect(uiState.value).toMatchObject({ sidebarPinned: false, sidebarFolded: true });
    expect(mode()).toBe("folded");
  });

  it("Preferences opens the Preferences window instead of navigating", async () => {
    render(Sidebar);
    const prefs = screen.getByRole("link", { name: "Preferences" });
    const click = new MouseEvent("click", { bubbles: true, cancelable: true });
    prefs.dispatchEvent(click);
    expect(click.defaultPrevented).toBe(true);
    expect(api.openPreferences).toHaveBeenCalledWith(undefined);
  });

  it("marks nested routes as inside their section", () => {
    pageState.page.url = new URL("http://localhost/settings");
    render(Sidebar);
    expect(screen.getByRole("link", { name: "Preferences" }).getAttribute("aria-current")).toBe(
      "page",
    );
  });

  it("rolls back and toasts when saving the fold fails", async () => {
    stubWidth(true);
    api.setUiState.mockRejectedValue("disk full");
    renderNav();
    await tick();
    await fireEvent.click(screen.getByRole("button", { name: "Fold sidebar" }));
    await vi.waitFor(() => expect(toasts.list.length).toBe(1));
    expect(uiState.value?.sidebarFolded).toBeFalsy();
    expect(toasts.list[0].kind).toBe("error");
    expect(toasts.list[0].message).toBe("Couldn't fold the sidebar: disk full");
    await tick();
    expect(mode()).toBe("labelled");
  });

  it("moves focus between items with the arrow keys", async () => {
    uiState.set({ ...baseUi, sidebarPinned: true });
    render(Sidebar);
    const dash = screen.getByRole("link", { name: "Dashboard" });
    dash.focus();
    await fireEvent.keyDown(dash, { key: "ArrowDown" });
    expect(document.activeElement).toBe(screen.getByRole("link", { name: "Control" }));
    await fireEvent.keyDown(document.activeElement as HTMLElement, { key: "End" });
    expect(document.activeElement).toBe(screen.getByRole("link", { name: "Preferences" }));
  });

  it("folded: hover or keyboard focus shows the name in a tooltip beside the rail; no overlay", async () => {
    render(Sidebar);
    await tick();
    expect(mode()).toBe("folded");
    expect(document.querySelector(".overlay")).toBeNull();
    const control = screen.getByRole("link", { name: "Control" });
    await fireEvent.pointerEnter(control);
    expect(tip()?.textContent?.trim()).toBe("Control");
    // The link's aria-label carries the name; the tooltip is only visual.
    expect(tip()?.getAttribute("aria-hidden")).toBe("true");
    await fireEvent.pointerLeave(control);
    expect(tip()).toBeNull();
    // Keyboard focus shows it too (jsdom has no :focus-visible, so stub the match).
    const dash = screen.getByRole("link", { name: "Dashboard" });
    const matches = vi.spyOn(dash, "matches").mockReturnValue(true);
    dash.focus();
    await tick();
    expect(tip()?.textContent?.trim()).toBe("Dashboard");
    expect(tip()?.classList.contains("focus")).toBe(true);
    await fireEvent.keyDown(dash, { key: "Escape" });
    expect(tip()).toBeNull();
    matches.mockRestore();
    dash.blur();
  });

  it("labelled: links show no tooltip; the fold button sits in the top bar by the logo", async () => {
    stubWidth(true);
    renderNav();
    await tick();
    await fireEvent.pointerEnter(screen.getByRole("link", { name: "Control" }));
    expect(tip()).toBeNull();
    const fold = screen.getByRole("button", { name: "Fold sidebar" });
    // In the logo's slot (the sidebar's width), after the logo; none at the bottom of the rail.
    const brand = fold.closest(".brand");
    expect(brand?.closest("header.topbar")).toBeTruthy();
    expect(brand?.firstElementChild?.getAttribute("aria-label")).toBe("Kinetra");
    expect(document.querySelector(".sidebar [data-idx='fold']")).toBeNull();
    // IconButton's own tooltip names it, with Ctrl+B for assistive tech.
    expect(fold.getAttribute("data-tip")).toBe("Fold sidebar");
    expect(fold.getAttribute("aria-expanded")).toBe("true");
  });

  it("folded: the fold button is at the top of the rail, above Dashboard, with the rail's tooltip", async () => {
    stubWidth(false);
    renderNav();
    await tick();
    expect(mode()).toBe("folded");
    expect(document.querySelector(".topbar [data-idx='fold']")).toBeNull();
    const fold = screen.getByRole("button", { name: "Unfold sidebar" });
    const rail = document.querySelector(".rail") as HTMLElement;
    expect(rail.firstElementChild?.contains(fold)).toBe(true);
    const dash = screen.getByRole("link", { name: "Dashboard" });
    expect(fold.compareDocumentPosition(dash) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    // Preferences stays at the bottom, with nothing after it in the foot.
    expect(screen.getByRole("link", { name: "Preferences" }).parentElement?.lastElementChild?.getAttribute("aria-label")).toBe("Preferences");
    await fireEvent.pointerEnter(fold);
    expect(tip()?.textContent?.trim()).toBe("Unfold sidebar");
    await fireEvent.pointerLeave(fold);
    expect(tip()).toBeNull();
    await fireEvent.click(fold);
    expect(api.setUiState).toHaveBeenCalledWith({ ...baseUi, sidebarPinned: true, sidebarFolded: false });
  });

  it("the rail clips horizontally and has no pseudo-element labels", () => {
    // Component CSS isn't applied under jsdom, so check the rail's own rule in the source.
    const src = readFileSync(join(process.cwd(), "src/lib/components/shell/Sidebar.svelte"), "utf8");
    const rule = /\n {2}\.rail \{([^}]*)\}/.exec(src)?.[1] ?? "";
    expect(rule).toMatch(/overflow-x:\s*(hidden|clip)/);
    expect(src).not.toMatch(/attr\(data-tip\)/);
    render(Sidebar);
    const rail = document.querySelector(".rail") as HTMLElement;
    expect(rail.scrollWidth).toBeLessThanOrEqual(rail.clientWidth);
    // No tooltip-bearing elements (IconButton's data-tip) inside the rail: its tooltip sits
    // outside it, so the clip never cuts it off.
    expect(rail.querySelector("[data-tip]")).toBeNull();
    expect(rail.querySelector(".tip")).toBeNull();
  });
});

describe("AppShell page switches", () => {
  it("nothing animates: no page entry, and every CSS transition / animation is off while the switch settles", () => {
    // The page slid and faded in on every switch (owner: an animation that shouldn't be there).
    const src = readFileSync(join(process.cwd(), "src/lib/components/shell/AppShell.svelte"), "utf8");
    expect(src).not.toMatch(/\.animate\(/);
    const css = readFileSync(join(process.cwd(), "src/app.css"), "utf8");
    expect(css).toMatch(/:root\[data-switching\][^{]*\{\s*transition: none !important;\s*animation: none !important;/);

    vi.useFakeTimers();
    try {
      render(AppShell);
      const before = vi.mocked(nav.beforeNavigate).mock.calls.at(-1)?.[0] as (n: unknown) => void;
      const after = vi.mocked(nav.afterNavigate).mock.calls.at(-1)?.[0] as (n: unknown) => void;
      const at = (p: string) => ({ url: new URL(`http://localhost${p}`) });
      const html = document.documentElement;
      // Same page (a query change): nothing.
      before({ from: at("/control"), to: at("/control") });
      expect(html.hasAttribute("data-switching")).toBe(false);
      before({ from: at("/control"), to: at("/polls") });
      expect(html.hasAttribute("data-switching")).toBe(true);
      after({ from: at("/control"), to: at("/polls") });
      vi.advanceTimersByTime(599);
      expect(html.hasAttribute("data-switching")).toBe(true);
      vi.advanceTimersByTime(1);
      expect(html.hasAttribute("data-switching")).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });

  it("can't change the scroll area or the content width", () => {
    const src = readFileSync(join(process.cwd(), "src/lib/components/shell/AppShell.svelte"), "utf8");
    const rule = (sel: string) => new RegExp(`\\n {2}${sel} \\{([^}]*)\\}`).exec(src)?.[1] ?? "";
    expect(rule("\\.content")).toMatch(/scrollbar-gutter:\s*stable/);
    expect(rule("\\.page")).toMatch(/overflow-y:\s*clip/);
  });
});

describe("ProjectSwitcher", () => {
  async function openMenu() {
    render(ProjectSwitcher);
    const trigger = screen.getByRole("button", { name: /Current Show/ });
    await fireEvent.click(trigger);
    await vi.waitFor(() => expect(screen.getByRole("menuitem", { name: /Other Show/ })).toBeTruthy());
    return trigger;
  }

  it("lists recents except the current project, missing ones disabled", async () => {
    const trigger = await openMenu();
    expect(trigger.getAttribute("aria-expanded")).toBe("true");
    expect(trigger.getAttribute("aria-haspopup")).toBe("menu");
    expect(screen.queryByRole("menuitem", { name: /Current Show/ })).toBeNull();
    const gone = screen.getByRole("menuitem", { name: /Gone Show/ });
    expect(gone.getAttribute("aria-disabled")).toBe("true");
    expect(gone.textContent).toContain("Missing");
    expect(screen.getByRole("menuitem", { name: /New project/ })).toBeTruthy();
    expect(screen.getByRole("menuitem", { name: /Open/ })).toBeTruthy();
  });

  it("marks the current project with a selected tally dot; items get brackets", async () => {
    await openMenu();
    const currentRow = document.querySelector(".menu .current") as HTMLElement;
    expect(currentRow.textContent).toContain("Current Show");
    expect(currentRow.querySelector(".tally.selected")).toBeTruthy();
    for (const item of screen.getAllByRole("menuitem")) {
      expect(item.classList.contains("vf")).toBe(true);
    }
  });

  it("Esc closes the menu and returns focus to the trigger", async () => {
    const trigger = await openMenu();
    const first = screen.getAllByRole("menuitem")[0];
    first.focus();
    await fireEvent.keyDown(first, { key: "Escape" });
    expect(screen.queryByRole("menu")).toBeNull();
    expect(trigger.getAttribute("aria-expanded")).toBe("false");
    expect(document.activeElement).toBe(trigger);
  });

  it("Close project closes and navigates to /", async () => {
    await openMenu();
    await fireEvent.click(screen.getByRole("menuitem", { name: /Close project/ }));
    await vi.waitFor(() => expect(nav.goto).toHaveBeenCalledWith("/"));
    expect(api.closeProject).toHaveBeenCalledTimes(1);
    expect(project.current).toBeNull();
  });

  it("subscribes to recents-checked only while open", async () => {
    render(ProjectSwitcher);
    expect(api.on).not.toHaveBeenCalled();
    const trigger = screen.getByRole("button", { name: /Current Show/ });
    await fireEvent.click(trigger);
    await tick();
    expect(api.on).toHaveBeenCalledTimes(1);
    expect(api.on.mock.calls[0][0]).toBe("recents-checked");
    expect(unsubscribe).not.toHaveBeenCalled();

    await fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    await tick();
    expect(unsubscribe).toHaveBeenCalledTimes(1);
  });

  it("closes on a click outside", async () => {
    await openMenu();
    await fireEvent.pointerDown(document.body);
    await tick();
    expect(screen.queryByRole("menu")).toBeNull();
    expect(unsubscribe).toHaveBeenCalledTimes(1);
  });
});

describe("AppShell keyboard shortcuts", () => {
  it("Ctrl+, opens the Preferences window and Ctrl+3 goes to /templates", async () => {
    render(AppShell);
    await fireEvent.keyDown(window, { key: ",", code: "Comma", ctrlKey: true });
    expect(api.openPreferences).toHaveBeenCalledTimes(1);
    expect(nav.goto).not.toHaveBeenCalled();
    await fireEvent.keyDown(window, { key: "3", code: "Digit3", ctrlKey: true });
    expect(nav.goto).toHaveBeenCalledWith("/templates");
  });

  it("ignores Ctrl+2 while typing in an input, but not Ctrl+,", async () => {
    render(AppShell);
    const input = document.createElement("input");
    document.body.appendChild(input);
    try {
      input.focus();
      await fireEvent.keyDown(input, { key: "2", code: "Digit2", ctrlKey: true });
      expect(nav.goto).not.toHaveBeenCalled();
      await fireEvent.keyDown(input, { key: ",", code: "Comma", ctrlKey: true });
      expect(api.openPreferences).toHaveBeenCalledTimes(1);
    } finally {
      input.remove();
    }
  });

  it("Ctrl+B unfolds and folds the sidebar", async () => {
    render(AppShell);
    expect(document.querySelector(".shell")?.getAttribute("data-sidebar")).toBe("auto");
    await fireEvent.keyDown(window, { key: "b", code: "KeyB", ctrlKey: true });
    expect(api.setUiState).toHaveBeenCalledWith({ ...baseUi, sidebarPinned: true, sidebarFolded: false });
    await tick();
    expect(document.querySelector(".shell")?.getAttribute("data-sidebar")).toBe("open");
    // The same button and keys wherever it sits: the top bar while unfolded, the rail while folded.
    expect(screen.getByRole("button", { name: "Fold sidebar" }).getAttribute("aria-keyshortcuts")).toBe("Control+B");
    await fireEvent.keyDown(window, { key: "b", code: "KeyB", ctrlKey: true });
    expect(api.setUiState).toHaveBeenLastCalledWith({ ...baseUi, sidebarPinned: false, sidebarFolded: true });
    await tick();
    expect(document.querySelector(".shell")?.getAttribute("data-sidebar")).toBe("folded");
    expect(screen.getByRole("button", { name: "Unfold sidebar" }).getAttribute("aria-keyshortcuts")).toBe("Control+B");
  });

  it("Ctrl+B rolls back and toasts when saving fails", async () => {
    api.setUiState.mockRejectedValue("disk full");
    render(AppShell);
    await fireEvent.keyDown(window, { key: "b", code: "KeyB", ctrlKey: true });
    await vi.waitFor(() => expect(toasts.list.length).toBe(1));
    expect(uiState.value?.sidebarPinned).toBe(false);
    expect(toasts.list[0].message).toBe("Couldn't unfold the sidebar: disk full");
    await tick();
    expect(document.querySelector(".shell")?.getAttribute("data-sidebar")).toBe("auto");
  });

  it("wraps the page in the animated content area", () => {
    render(AppShell);
    expect(document.querySelector("main.content > .page")).toBeTruthy();
  });
});

describe("command palette", () => {
  const palette = () => screen.queryByRole("dialog", { name: "Command palette" });
  const options = () => screen.getAllByRole("option");

  // The palette is a lazy chunk. Its first import compiles Palette.svelte and its modules in
  // this worker (~250 ms idle, 1.3–2.7 s with the machine busy), longer than `open()`'s
  // `waitFor` allows: load it once up front, as the editor tests do with their chunks. The
  // shell still opens it through its own dynamic import.
  beforeAll(async () => {
    await import("$lib/commands/palette/Palette.svelte");
  });

  async function open(init: KeyboardEventInit = { key: "k", code: "KeyK", ctrlKey: true }) {
    await fireEvent.keyDown(window, init);
    await vi.waitFor(() => expect(palette()).toBeTruthy());
    await tick();
  }

  it("Ctrl+K loads and opens it: the shell's commands with their shortcuts in mono", async () => {
    render(AppShell);
    expect(palette()).toBeNull();
    await open();
    const titles = options().map((o) => o.querySelector(".title")?.textContent);
    expect(titles).toEqual(expect.arrayContaining(["Go to Dashboard", "Go to Templates", "Toggle light / dark theme"]));
    const templates = options().find((o) => o.textContent?.includes("Go to Templates"))!;
    const kbd = templates.querySelector("kbd")!;
    expect(kbd.textContent).toBe("Ctrl+3");
    expect(kbd.classList.contains("mono")).toBe(true);
    // The search field has focus and the first option is active.
    expect(document.activeElement).toBe(screen.getByRole("combobox", { name: "Search commands" }));
    expect(options()[0].getAttribute("aria-selected")).toBe("true");
  });

  it("filters fuzzily; arrows move; Enter runs the command and closes", async () => {
    render(AppShell);
    await open();
    const input = screen.getByRole("combobox", { name: "Search commands" });
    await fireEvent.input(input, { target: { value: "prefer" } });
    expect(options().some((o) => o.textContent?.includes("Preferences…"))).toBe(true);
    await fireEvent.input(input, { target: { value: "gotmp" } });
    expect(options()[0].textContent).toContain("Go to Templates");
    await fireEvent.input(input, { target: { value: "go to" } });
    await fireEvent.keyDown(input, { key: "ArrowDown" });
    expect(options()[1].getAttribute("aria-selected")).toBe("true");
    expect(input.getAttribute("aria-activedescendant")).toBe(options()[1].id);
    await fireEvent.input(input, { target: { value: "go dash" } });
    expect(options()[0].getAttribute("aria-selected")).toBe("true");
    await fireEvent.keyDown(input, { key: "Enter" });
    await vi.waitFor(() => expect(nav.goto).toHaveBeenCalledWith("/dashboard"));
    await tick();
    expect(palette()).toBeNull();
  });

  it("Esc closes; Ctrl+Shift+P opens it too, even while typing; nothing matches says so", async () => {
    render(AppShell);
    await open();
    await fireEvent.keyDown(screen.getByRole("combobox", { name: "Search commands" }), { key: "Escape" });
    await tick();
    expect(palette()).toBeNull();
    const field = document.createElement("input");
    document.body.appendChild(field);
    try {
      field.focus();
      await fireEvent.keyDown(field, { key: "P", code: "KeyP", ctrlKey: true, shiftKey: true });
      await vi.waitFor(() => expect(palette()).toBeTruthy());
    } finally {
      field.remove();
    }
    await tick();
    await fireEvent.input(screen.getByRole("combobox", { name: "Search commands" }), { target: { value: "zzqx" } });
    expect(screen.getByText("No matches")).toBeTruthy();
  });

  it("lists commands registered elsewhere; disabled ones are shown but don't run", async () => {
    const { registerCommands } = await import("$lib/commands/registry.svelte");
    const run = vi.fn();
    const off = registerCommands([
      { id: "test.on", title: "Toggle grid", section: "settings", defaultKeys: ["Ctrl+G"], run },
      { id: "test.off", title: "Distribute horizontally", section: "settings", run, disabled: () => "Select three or more layers" },
    ]);
    try {
      render(AppShell);
      // A registered shortcut runs from the shell's key handler.
      await fireEvent.keyDown(window, { key: "g", code: "KeyG", ctrlKey: true });
      expect(run).toHaveBeenCalledTimes(1);
      await open();
      const input = screen.getByRole("combobox", { name: "Search commands" });
      await fireEvent.input(input, { target: { value: "distribute" } });
      expect(options()[0].getAttribute("aria-disabled")).toBe("true");
      await fireEvent.keyDown(input, { key: "Enter" });
      expect(run).toHaveBeenCalledTimes(1);
      expect(palette()).toBeTruthy();
      await fireEvent.input(input, { target: { value: "grid" } });
      await fireEvent.click(options()[0]);
      expect(run).toHaveBeenCalledTimes(2);
    } finally {
      off();
    }
  });
});

describe("sectionRoot", () => {
  it("keeps section roots and drops project-specific ids", async () => {
    const { sectionRoot } = await import("./nav");
    // Preferences is a window now: /settings only redirects.
    expect(sectionRoot("/settings")).toBe("/dashboard");
    expect(sectionRoot("/templates/abc123")).toBe("/templates");
    expect(sectionRoot("/templatesx")).toBe("/dashboard");
    expect(sectionRoot("/")).toBe("/dashboard");
    expect(sectionRoot("/flows/abc123")).toBe("/flows");
  });
});

describe("navigation order", () => {
  const key = (code: string, extra: Partial<KeyboardEventInit> = {}) =>
    new KeyboardEvent("keydown", { key: code.slice(-1), code, ctrlKey: true, ...extra });

  it("Control sits under Dashboard: Ctrl+2; the others follow (Flows Ctrl+6, Polls Ctrl+7)", async () => {
    const { NAV_ITEMS, navCommands } = await import("./nav");
    const { registerCommands, runShortcut } = await import("$lib/commands/registry.svelte");
    expect(NAV_ITEMS.map((i) => [i.label, i.shortcut])).toEqual([
      ["Dashboard", "Ctrl+1"],
      ["Control", "Ctrl+2"],
      ["Templates", "Ctrl+3"],
      ["Sources", "Ctrl+4"],
      ["Screens", "Ctrl+5"],
      ["Flows", "Ctrl+6"],
      ["Polls", "Ctrl+7"],
    ]);
    const go = vi.fn();
    const off = registerCommands(navCommands(go));
    try {
      expect(runShortcut(key("Digit2"))).toBe(true);
      expect(go).toHaveBeenLastCalledWith("/control");
      runShortcut(key("Digit6"));
      expect(go).toHaveBeenLastCalledWith("/flows");
      runShortcut(key("Digit7"));
      expect(go).toHaveBeenLastCalledWith("/polls");
      expect(runShortcut(key("Digit8"))).toBe(false);
    } finally {
      off();
    }
  });

  it("palette: Go to Flows (Ctrl+6) and New flow (opens /flows?new)", async () => {
    const { navCommands } = await import("./nav");
    const { currentContext, titleOf } = await import("$lib/commands/registry.svelte");
    const go = vi.fn();
    const cmds = navCommands(go);
    const flows = cmds.find((c) => titleOf(c) === "Go to Flows");
    expect(flows?.id).toBe("nav.flows");
    expect(flows?.defaultKeys).toEqual(["Ctrl+6"]);
    expect(flows?.section).toBe("goto");
    const create = cmds.find((c) => titleOf(c) === "New flow");
    expect(create?.defaultKeys).toBeUndefined();
    expect(create?.section).toBe("create");
    await create?.run?.(currentContext());
    expect(go).toHaveBeenCalledWith("/flows?new");
  });
});

describe("TopBar server status", () => {
  const running: ServerStatus = {
    state: "running",
    port: 7770,
    url: "http://127.0.0.1:7770",
    lanUrl: null,
  };

  async function renderWith(status: ServerStatus) {
    server.status = null;
    api.serverStatus.mockResolvedValue(status);
    render(TopBar);
    await tick();
    await tick();
  }

  const statusRegion = () => screen.getByRole("status");

  it("shows a preview tally dot and the local address in mono while running", async () => {
    await renderWith(running);
    const url = screen.getByText("127.0.0.1:7770");
    expect(url.classList.contains("mono")).toBe(true);
    expect(statusRegion().querySelector(".tally.preview")).toBeTruthy();
    expect(statusRegion().querySelector(".tally.program")).toBeNull();
    expect(screen.getByRole("button", { name: "Copy output URL" })).toBeTruthy();
    expect(api.on).toHaveBeenCalledWith("server-status", expect.any(Function));
  });

  it("shows the LAN address when LAN access is on", async () => {
    await renderWith({ ...running, lanUrl: "http://192.168.1.20:7770" });
    const url = screen.getByText("LAN 192.168.1.20:7770");
    expect(url.classList.contains("mono")).toBe(true);
  });

  it("shows an idle dot while starting", async () => {
    await renderWith({ state: "starting", port: 7770 } as ServerStatus);
    expect(statusRegion().textContent).toContain("Starting…");
    expect(statusRegion().querySelector(".tally.idle")).toBeTruthy();
  });

  it("links a port conflict to Preferences > Server with a warning dot", async () => {
    await renderWith({ state: "error", code: "portInUse", port: 7770, message: "in use" });
    const link = screen.getByRole("link", { name: /Port 7770 is in use/ });
    expect(link.getAttribute("href")).toBe("/settings#server");
    expect(link.querySelector(".tally.warning")).toBeTruthy();
    await fireEvent.click(link);
    expect(api.openPreferences).toHaveBeenCalledWith("server");
  });

  it("explains other bind failures in a tooltip", async () => {
    await renderWith({ state: "error", code: "bindFailed", port: 7770, message: "access denied" });
    expect(statusRegion().textContent).toContain("Server couldn't start");
    expect(statusRegion().querySelector(".tally.warning")).toBeTruthy();
    expect(screen.getByRole("tooltip").textContent).toBe("access denied");
  });

  it("shows nothing when the server is stopped", async () => {
    await renderWith({ state: "stopped" });
    expect(statusRegion().textContent?.trim()).toBe("");
    expect(statusRegion().querySelector(".tally")).toBeNull();
    expect(screen.queryByRole("button", { name: "Copy output URL" })).toBeNull();
  });

  it("copies the base URL (LAN when present)", async () => {
    const writeText = vi.fn(async (_t: string) => {});
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    await renderWith({ ...running, lanUrl: "http://192.168.1.20:7770" });
    await fireEvent.click(screen.getByRole("button", { name: "Copy output URL" }));
    await tick();
    expect(writeText).toHaveBeenCalledWith("http://192.168.1.20:7770");
    expect(toasts.list.map((t) => t.message)).toContain("Copied http://192.168.1.20:7770");
  });

  it("releases the server-status listener on unmount", async () => {
    await renderWith(running);
    cleanup();
    expect(unsubscribe).toHaveBeenCalled();
  });
});

describe("TopBar on-air chip", () => {
  const layer = (id: string, onAir: boolean): LiveLayerView => ({
    id,
    name: id,
    onAir,
    fields: {},
    fieldDefs: [],
    pending: false,
  });
  const view = (id: string, layers: LiveLayerView[]): LiveScreenView => ({
    screen: { id, name: id, width: 1920, height: 1080, background: "transparent" },
    layers,
  });
  const text = (el: Element) => el.textContent?.replace(/\s+/g, " ").trim();

  // The chip is a lazy chunk of the top bar: loaded once here, so no test waits on the import.
  beforeAll(async () => {
    await import("./OnAirChip.svelte");
  });

  beforeEach(() => {
    live.reset();
  });

  async function renderWith(screens: LiveScreenView[]) {
    api.listScreens.mockResolvedValue(screens);
    render(TopBar);
    return await screen.findByRole("link", { name: /Open Control/ });
  }

  it("says Nothing on air, neutral, when no layer is on air", async () => {
    const chip = await renderWith([view("s1", [layer("a", false)])]);
    expect(text(chip)).toBe("Nothing on air");
    expect(chip.classList.contains("live")).toBe(false);
    expect(chip.getAttribute("href")).toBe("/control");
  });

  it("counts layers on air across screens in red, leaving the hidden test screen out", async () => {
    const chip = await renderWith([
      view("s1", [layer("a", true), layer("b", false)]),
      view("s2", [layer("c", true)]),
      view("test", [layer("t", true)]),
    ]);
    expect(text(chip)).toBe("ON AIR · 2 layers");
    expect(chip.classList.contains("live")).toBe(true);
    expect(chip.getAttribute("aria-label")).toBe("On air: 2 layers on 2 screens. Open Control");
  });

  it("follows live changes and adds no second status region", async () => {
    const chip = await renderWith([view("s1", [layer("a", false)])]);
    live.put(view("s1", [layer("a", true)]));
    await tick();
    expect(text(chip)).toBe("ON AIR · 1 layer");
    expect(screen.getAllByRole("status")).toHaveLength(1);
  });
});

describe("Automation in the shell", () => {
  it("the sidebar's status card says Automation on / off (amber); a palette command toggles it", async () => {
    const { currentContext, registry } = await import("$lib/commands/registry.svelte");
    const command = () => registry.list.find((c) => c.id === "shell.automation")!;
    render(AppShell);
    const card = await screen.findByRole("list", { name: "Status" });
    await vi.waitFor(() => expect(card.textContent).toContain("Automation on"));
    expect(command().title).toBe("Turn automation off");

    await command().run?.(currentContext());
    await tick();
    expect((api.setUiState.mock.calls.at(-1)![0] as UiState).control.automationOff).toBe(true);
    await vi.waitFor(() => expect(card.textContent).toContain("Automation off"));
    expect(card.querySelector(".tally.warning")).toBeTruthy();
    // No pill in the top bar any more.
    expect(screen.queryByRole("link", { name: "Automation off" })).toBeNull();
    expect(command().title).toBe("Turn automation on");

    await command().run?.(currentContext());
    await tick();
    expect((api.setUiState.mock.calls.at(-1)![0] as UiState).control.automationOff).toBe(false);
    await vi.waitFor(() => expect(card.textContent).toContain("Automation on"));
  });
});

describe("Flow log toasts", () => {
  it("a flow's Log toast shows on any page; the listener goes with the shell", async () => {
    let handler: ((p: unknown) => void) | undefined;
    const off = vi.fn();
    api.on.mockImplementation((name: string, h: (p: unknown) => void) => {
      if (name === "flow-log") {
        handler = h;
        return off;
      }
      return unsubscribe;
    });
    render(AppShell);
    handler!({ id: "f1", node: "l1", message: "Doors open", at: "2026-10-04T18:00:00Z" });
    expect(toasts.list.at(-1)).toMatchObject({ kind: "info", message: "Doors open" });
    cleanup();
    expect(off).toHaveBeenCalled();
  });
});
