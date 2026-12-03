// Saved views: Preferences › Views, Open at start, and the menu / palette commands.
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Prefs, SavedView } from "$lib/types";

const api = vi.hoisted(() => ({
  getPrefs: vi.fn(),
  setPrefs: vi.fn(async (p: unknown) => p),
  openView: vi.fn(async () => {}),
  saveView: vi.fn(),
  openPreferences: vi.fn(),
  on: vi.fn(() => () => {}),
  call: vi.fn(),
}));
vi.mock("$lib/api", () => ({ ...api, toAppError: (e: unknown) => ({ code: "x", message: String(e) }) }));
vi.mock("$lib/api/popouts", () => api);
vi.mock("$app/navigation", () => ({ goto: vi.fn() }));

import ViewsPane from "$lib/components/settings/panes/ViewsPane.svelte";
import { appCommands, viewsProvider } from "$lib/commands/menu/commands";
import { prefs } from "$lib/stores/prefs.svelte";
import { project } from "$lib/stores/project.svelte";
import { resetViewsForTests, startViews } from "./startup.svelte";

const place = { display: null, x: 0, y: 0, w: 800, h: 600, maximized: false, fullscreen: false };
const view = (id: string, name: string, n = 2): SavedView => ({
  id,
  name,
  main: { route: "/control", place },
  windows: Array.from({ length: n }, () => ({ spec: { kind: "page" as const, route: "/sources" }, title: "Sources", place })),
});
const base = (startup: string | null = null) =>
  ({ theme: "dark", backup: { enabled: true, intervalMinutes: 15, retention: 10 }, views: { list: [view("a", "Show"), view("b", "Rehearsal", 1)], startup } }) as unknown as Prefs;
const proj = { path: "C:\\shows\\a", name: "A", createdAt: "", settings: { port: 7770, lanAccess: false, defaultResolution: { width: 1920, height: 1080 } } };
const lastViews = () => (api.setPrefs.mock.calls.at(-1)![0] as Prefs).views!;

beforeEach(() => {
  vi.clearAllMocks();
  prefs.set(base());
  project.current = null;
});
afterEach(() => cleanup());

describe("Preferences › Views", () => {
  it("lists the views; rename, Open at start, Open and Delete", async () => {
    render(ViewsPane);
    expect(screen.getByText("2 pop-outs")).toBeTruthy();
    expect(screen.getByText("1 pop-out")).toBeTruthy();
    const name = screen.getByRole("textbox", { name: "Name of Show" }) as HTMLInputElement;
    name.value = "Main show";
    await fireEvent.change(name);
    expect(lastViews().list[0].name).toBe("Main show");
    await fireEvent.click(screen.getAllByRole("switch", { name: "Open at start" })[1]);
    expect(lastViews().startup).toBe("b");
    await fireEvent.click(screen.getAllByRole("button", { name: "Open" })[0]);
    expect(api.openView).toHaveBeenCalledWith("a");
    await fireEvent.click(screen.getByRole("button", { name: "Delete Rehearsal" }));
    expect(lastViews()).toEqual({ list: [expect.objectContaining({ id: "a" })], startup: null });
  });

  it("says how to save one when there are none", () => {
    prefs.set({ ...base(), views: { list: [], startup: null } });
    render(ViewsPane);
    expect(screen.getByText(/Save view…/)).toBeTruthy();
  });
});

describe("Open at start", () => {
  it("opens the marked view once the first project is open, and never again", () => {
    resetViewsForTests();
    prefs.set(base("b"));
    const stop = startViews();
    flushSync();
    expect(api.openView).not.toHaveBeenCalled();
    project.current = proj;
    flushSync();
    return vi
      .waitFor(() => expect(api.openView).toHaveBeenCalledWith("b"))
      .then(() => {
        project.current = { ...proj, path: "C:\\shows\\b" };
        flushSync();
        expect(api.openView).toHaveBeenCalledTimes(1);
        stop();
      });
  });
});

describe("view commands", () => {
  const ctx = { route: "control", project: true } as never;

  it("one Open view item per saved view", async () => {
    const items = viewsProvider.items(ctx);
    expect(items.map((c) => c.id)).toEqual(["view.open:a", "view.open:b"]);
    await items[1].run?.(ctx);
    expect(api.openView).toHaveBeenCalledWith("b");
  });

  it("Save view… saves the desk with this page; Update view… into the picked one", async () => {
    const stored = base();
    api.saveView.mockResolvedValue(stored);
    const cmds = appCommands();
    const save = cmds.find((c) => c.id === "view.save")!;
    const next = save.next as unknown as { kind: "text"; validate: (t: string) => string | null; run: (t: string) => Promise<void> };
    expect(next.validate("  ")).toBeTruthy();
    await next.run("Show 2");
    expect(api.saveView).toHaveBeenCalledWith("Show 2", location.pathname, undefined);
    const update = cmds.find((c) => c.id === "view.update")!;
    const pick = update.next as unknown as { kind: "pick"; options: (c: never) => { id: string }[]; run: (id: string) => Promise<void> };
    expect(pick.options(ctx).map((o) => o.id)).toEqual(["a", "b"]);
    await pick.run("a");
    expect(api.saveView).toHaveBeenLastCalledWith("", location.pathname, "a");
  });
});
