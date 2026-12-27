import { cleanup, render, screen, fireEvent } from "@testing-library/svelte";
import { createRawSnippet } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("$lib/api", () => ({
  getPrefs: vi.fn(),
  setPrefs: vi.fn(async (p: unknown) => p),
  toAppError: (e: unknown) => ({ code: "internal", message: String(e) }),
}));

import * as api from "$lib/api";
import { prefs } from "$lib/stores/prefs.svelte";
import { showHints } from "$lib/stores/prefs.svelte";
import type { HintsPrefs, Prefs } from "$lib/types";
import Hint from "./Hint.svelte";
import HelpTip from "./HelpTip.svelte";
import SettingsRow from "./SettingsRow.svelte";

const NOW = 1_800_000_000_000;
const base = (hints?: HintsPrefs): Prefs =>
  ({ theme: "system", backup: { enabled: true, intervalMinutes: 10, retention: 10 }, hints }) as Prefs;
const control = createRawSnippet(() => ({ render: () => "<span>control</span>" }));

afterEach(cleanup);
beforeEach(() => {
  prefs.set(null);
  vi.mocked(api.setPrefs).mockClear();
});

describe("showHints", () => {
  it("is off until prefs load and for an install from before hints", () => {
    expect(showHints(NOW)).toBe(false);
    prefs.set(base({ show: false }));
    expect(showHints(NOW)).toBe(false);
  });

  it("a new install shows them for its first week, then not", () => {
    prefs.set(base({ autoUntilMs: NOW + 1000 }));
    expect(showHints(NOW)).toBe(true);
    expect(showHints(NOW + 1000)).toBe(false);
    prefs.set(base({}));
    expect(showHints(NOW)).toBe(false);
  });

  it("the switch wins over the week either way", () => {
    prefs.set(base({ show: false, autoUntilMs: NOW + 1000 }));
    expect(showHints(NOW)).toBe(false);
    prefs.set(base({ show: true, autoUntilMs: NOW - 1 }));
    expect(showHints(NOW)).toBe(true);
  });

});

describe("Hint and HelpTip", () => {
  it("exactly one shows: the inline line with hints on, the ? tooltip with hints off", async () => {
    prefs.set(base({ show: true }));
    const { unmount } = render(Hint, { text: "Explains it." });
    render(HelpTip, { text: "Explains it." });
    expect(screen.getByText("Explains it.").tagName).toBe("P");
    expect(screen.queryByRole("button", { name: "Help" })).toBeNull();
    unmount();

    prefs.set(base({ show: false }));
    await Promise.resolve();
    const help = await screen.findByRole("button", { name: "Help" });
    const tip = document.getElementById(help.getAttribute("aria-describedby")!);
    expect(tip?.textContent).toBe("Explains it.");
    expect(tip?.getAttribute("role")).toBe("tooltip");
  });
});

describe("SettingsRow", () => {
  it("an explanation is inline with hints on and a ? tooltip with hints off", async () => {
    prefs.set(base({ show: false }));
    render(SettingsRow, { label: "Mode", description: "Simple hides some things.", children: control });
    expect(document.querySelector(".desc")).toBeNull();
    expect(screen.getByRole("button", { name: "Help" })).toBeTruthy();
    prefs.set(base({ show: true }));
    await Promise.resolve();
    await vi.waitFor(() => expect(document.querySelector(".desc")?.textContent).toBe("Simple hides some things."));
    expect(screen.queryByRole("button", { name: "Help" })).toBeNull();
  });

  it("`keep` (data, consequences) always shows the description, without a ?", () => {
    prefs.set(base({ show: false }));
    render(SettingsRow, { label: "Move", description: "Copies everything.", keep: true, children: control });
    expect(document.querySelector(".desc")?.textContent).toBe("Copies everything.");
    expect(screen.queryByRole("button", { name: "Help" })).toBeNull();
  });
});

describe("Preferences › General", () => {
  it("Show hints is a switch that saves the choice", async () => {
    prefs.set(base({ autoUntilMs: Date.now() + 60_000 }));
    const { default: GeneralSection } = await import("./settings/GeneralSection.svelte");
    render(GeneralSection);
    const sw = screen.getByRole("switch", { name: "Show hints" });
    expect(sw.getAttribute("aria-checked")).toBe("true");
    await fireEvent.click(sw);
    // Saves the switch and keeps the week.
    expect(api.setPrefs).toHaveBeenCalledWith(expect.objectContaining({ hints: expect.objectContaining({ show: false, autoUntilMs: expect.any(Number) }) }));
  });
});
