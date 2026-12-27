// DeckLink outputs, the pure part: status lines, the Exit rule, names, adding one, the device's
// keyers and modes, and the mode kept across device / keying changes.
import { describe, expect, it } from "vitest";
import type { DeckLinkDevice, OutputConfig, OutputStatus } from "$lib/types";
import {
  canAddDeckLink,
  deckLinkName,
  deviceOptions,
  fitMode,
  isOnAir,
  keyingOptions,
  menuLabel,
  modeOptions,
  newDeckLinkOutput,
  referenceText,
  startMode,
  statusLine,
  warningText,
  withDeckLink,
} from "./model";

const duo: DeckLinkDevice = {
  id: "p1-0",
  name: "DeckLink Duo (1)",
  model: "DeckLink Duo 2",
  internalKeying: false,
  externalKeying: false,
  modes: ["1080i50", "1080p25", "1080p50", "720p50"],
  keyModes: [],
};
const ext: DeckLinkDevice = {
  id: "p2-0",
  name: "DeckLink 4K Extreme",
  model: "DeckLink 4K Extreme",
  internalKeying: true,
  externalKeying: true,
  modes: ["1080i50", "1080i59.94", "1080p50", "1080p59.94", "2160p50"],
  keyModes: ["1080i50", "1080i59.94", "1080p50"],
};
const dl = (id: string, patch: Partial<OutputConfig> = {}): OutputConfig => ({
  id,
  kind: "decklink",
  name: `SDI ${id}`,
  enabled: true,
  display: { id: "", name: "", edidKey: "", width: 0, height: 0 },
  screenId: "main",
  mode: "fill",
  background: { kind: "black" },
  keyOf: null,
  alwaysOnTop: false,
  decklink: { device: "p1-0", deviceName: "DeckLink Duo (1)", mode: "1080i50", keying: "none", keyLevel: 255, premultiplied: false, autoStart: false },
  ...patch,
});
const st = (state: OutputStatus["state"], patch: Partial<OutputStatus> = {}): OutputStatus => ({
  id: "a",
  state,
  displayId: null,
  frameLocked: null,
  pattern: null,
  message: null,
  ...patch,
});
const live = { running: true, reference: "locked" as const, late: 0, dropped: 0, letterboxed: false };

describe("DeckLink outputs", () => {
  it("status: playing (on air) once the card runs; missing Desktop Video, failures", () => {
    const o = dl("a");
    expect(statusLine(o, st("showing", { decklink: live }))).toEqual({ tone: "program", text: "Playing" });
    expect(statusLine(o, st("showing", { decklink: { ...live, running: false } }))).toEqual({ tone: "muted", text: "Starting" });
    expect(statusLine(o, st("deckLinkMissing")).text).toBe("Blackmagic Desktop Video is not installed");
    expect(statusLine(o, st("failed", { message: "DeckLink Duo (1) isn't connected" })).text).toBe("DeckLink Duo (1) isn't connected");
    expect(statusLine(dl("a", { enabled: false }), st("off")).text).toBe("Stopped");
    expect(isOnAir(st("showing", { decklink: live }))).toBe(true);
    expect(menuLabel(o)).toBe("SDI a — DeckLink");
    expect(warningText(o, st("deckLinkMissing"))).toBe("SDI a: Blackmagic Desktop Video is not installed");
    expect(referenceText("notLocked")).toBe("Not locked");
  });

  it("adds one on the first free device, stopped, Auto-start off; ≤ 4", () => {
    const first = newDeckLinkOutput([], { id: "s1", name: "Main" }, [duo, ext], "1080i59.94")!;
    // The Duo doesn't play 1080i59.94: its first 1080 mode.
    expect(first).toMatchObject({ kind: "decklink", name: "DeckLink Duo (1)", enabled: false, screenId: "s1" });
    expect(first.decklink).toMatchObject({ device: "p1-0", mode: "1080i50", keying: "none", premultiplied: false, autoStart: false, keyLevel: 255 });
    const second = newDeckLinkOutput([first], null, [duo, ext], "1080i59.94")!;
    expect(second.decklink).toMatchObject({ device: "p2-0", mode: "1080i59.94" });
    const four = [dl("a"), dl("b"), dl("c"), dl("d")];
    expect(canAddDeckLink(four)).toBe(false);
    expect(newDeckLinkOutput(four, null, [duo], "1080i50")).toBeNull();
    // Without a device it still adds one (chosen later).
    expect(newDeckLinkOutput([], null, [], "1080i50")!.decklink!.device).toBeNull();
  });

  it("names: the device's, then numbered", () => {
    expect(deckLinkName([dl("a", { name: "DeckLink Duo (1)" })], "DeckLink Duo (1)")).toBe("DeckLink Duo (1) 2");
    expect(deckLinkName([], null)).toBe("DeckLink");
  });

  it("offers only the keyers and modes the device has", () => {
    expect(keyingOptions(duo).map((k) => k.value)).toEqual(["none"]);
    expect(keyingOptions(ext).map((k) => k.label)).toEqual(["Fill only", "External key", "Internal key"]);
    expect(modeOptions(ext, "none", "1080i50").map((m) => m.value)).toEqual(["1080i50", "1080i59.94", "1080p50", "1080p59.94", "2160p50"]);
    expect(modeOptions(ext, "external", "1080i50").map((m) => m.value)).toEqual(["1080i50", "1080i59.94", "1080p50"]);
    // A mode the device doesn't play stays visible, marked.
    expect(modeOptions(duo, "none", "2160p50").at(-1)).toEqual({ value: "2160p50", label: "2160p50 (not supported)" });
  });

  it("keeps the mode when it can, else the nearest of the same rate", () => {
    expect(fitMode(ext, "external", "1080p50")).toBe("1080p50");
    expect(fitMode(ext, "external", "2160p50")).toBe("1080i50");
    expect(fitMode(duo, "none", "1080p59.94")).toBe("1080i50");
    expect(startMode(duo, "1080i59.94")).toBe("1080i50");
    expect(startMode(null, "1080i59.94")).toBe("1080i59.94");
  });

  it("device choices: connected ones, the remembered one marked when unplugged", () => {
    expect(deviceOptions(dl("a"), [duo, ext]).map((d) => d.label)).toEqual(["DeckLink Duo (1)", "DeckLink 4K Extreme"]);
    expect(deviceOptions(dl("a"), [ext]).at(-1)).toEqual({ value: "p1-0", label: "DeckLink Duo (1) (not connected)" });
    const none = dl("a", { decklink: { ...dl("a").decklink!, device: null, deviceName: null } });
    expect(deviceOptions(none, [])[0]).toEqual({ value: "", label: "No DeckLink devices" });
  });

  it("patches settings over the defaults", () => {
    expect(withDeckLink(dl("a"), { keying: "internal", keyLevel: 128 }).decklink).toMatchObject({ keying: "internal", keyLevel: 128, device: "p1-0" });
  });
});
