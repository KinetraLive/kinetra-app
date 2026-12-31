import { readFileSync } from "node:fs";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { LicenseView } from "$lib/types";

const handlers = vi.hoisted(() => new Map<string, (p: unknown) => void>());
const api = vi.hoisted(() => ({
  licenseView: vi.fn(),
  signInStart: vi.fn(),
  signInCancel: vi.fn(),
  cloudLinks: vi.fn(),
  licenseActivate: vi.fn(),
  licenseDeactivate: vi.fn(),
  licenseMoveHere: vi.fn(),
  licenseRedeem: vi.fn(() => Promise.resolve({ outcome: "moved", planName: null })),
  licenseTrialDismiss: vi.fn(() => Promise.resolve()),
}));
const prefsApi = vi.hoisted(() => ({ setPrefs: vi.fn(async (p: unknown) => p), getPrefs: vi.fn(), openPreferences: vi.fn() }));
vi.mock("$lib/api", () => ({
  ...prefsApi,
  on: (name: string, h: (p: unknown) => void) => {
    handlers.set(name, h);
    return () => handlers.delete(name);
  },
  toAppError: (e: unknown) =>
    e && typeof e === "object" && "code" in e ? e : { code: "internal", message: e instanceof Error ? e.message : String(e) },
}));
vi.mock("$lib/api/license", () => api);
vi.mock("$lib/api/ai", () => ({ aiJobs: vi.fn(() => Promise.resolve([])), aiCancel: vi.fn() }));
const outputs = vi.hoisted(() => ({ outputLimit: vi.fn(() => Promise.resolve(null)) }));
vi.mock("$lib/api/outputs", () => outputs);
vi.mock("$app/navigation", () => ({ goto: vi.fn() }));
const opener = vi.hoisted(() => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-opener", () => opener);
const cover = vi.hoisted(() => ({ confirmCover: vi.fn(async (_id: string, _n: string) => true) }));
vi.mock("$lib/components/outputs/cover", () => cover);

import { API_MESSAGES, cloudMessage, keyComplete, normalizeKey } from "./messages";
import LicenseHost from "./LicenseHost.svelte";
import { planName } from "./plans";
import { trialCopy } from "./trial";
import { license } from "./state.svelte";
import { prefs } from "$lib/stores/prefs.svelte";

function view(over: Partial<LicenseView> = {}): LicenseView {
  return {
    signedIn: false,
    account: null,
    status: "none",
    access: "free",
    plan: null,
    planName: null,
    entitlements: ["core.app"],
    features: { ai: false, polls: false, control: false, cloud: false },
    pending: null,
    endsAt: null,
    updatesUntil: null,
    fullUntil: null,
    reducedUntil: null,
    offlineDaysLeft: 0,
    lastCheckAt: null,
    online: null,
    machineName: "EDIT-PC",
    slot: null,
    licenses: [],
    upgradeBlocked: null,
    beta: null,
    trial: null,
    notice: null,
    welcome: false,
    onAir: false,
    signin: { state: "idle" },
    ...over,
  };
}

/** Types like a person: one character at a time at the cursor, each with its input event. */
async function typeKey(input: HTMLInputElement, text: string) {
  input.focus();
  for (const ch of text) {
    const at = input.selectionStart ?? input.value.length;
    input.value = input.value.slice(0, at) + ch + input.value.slice(input.selectionEnd ?? at);
    input.setSelectionRange(at + 1, at + 1);
    await fireEvent(input, new InputEvent("input", { inputType: "insertText", data: ch, bubbles: true }));
  }
}

/** Pastes over the field's whole value. */
async function pasteKey(input: HTMLInputElement, text: string) {
  input.value = text;
  await fireEvent(input, new InputEvent("input", { inputType: "insertFromPaste", bubbles: true }));
}

async function show(v: LicenseView) {
  license.view = v;
  await tick();
}

beforeEach(() => {
  license.dismissed = { movePro: "", seats: "", beta: false };
  license.pendingKey = null;
  render(LicenseHost);
});
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

describe("messages", () => {
  it("has a message for every error code in docs/API.md", () => {
    const doc = readFileSync("docs/API.md", "utf8");
    const codes = new Set([...doc.matchAll(/^\| \d{3}(?:, \d{3})? \| `([a-z_]+)` \|/gm)].map((m) => m[1]));
    codes.add("ai_job_gone");
    for (const m of doc.matchAll(/`(ai_[a-z_]+)`/g)) codes.add(m[1]);
    expect(codes.size).toBeGreaterThan(30);
    for (const c of codes) expect(Object.keys(API_MESSAGES), c).toContain(c);
  });

  it("maps cloud errors to human copy, or shows the server's message where API.md says so", () => {
    expect(cloudMessage({ code: "cloud", apiCode: "access_denied", message: "x" })).toBe("Sign-in was denied.");
    expect(cloudMessage({ code: "cloud", apiCode: "invalid_license_key", message: "This key was already used." })).toBe(
      "This key was already used.",
    );
    expect(cloudMessage({ code: "offline", message: "Kinetra can't reach the server." })).toBe("Kinetra can't reach the server.");
  });

  it("accepts a whole key in any shape", () => {
    for (const shape of [
      "KNTR-4B7X-9Q2Z-HHHH",
      "kntr-4b7x-9q2z-hhhh",
      "4B7X-9Q2Z-HHHH",
      "4b7x9q2zhhhh",
      "KNTR4B7X9Q2ZHHHH",
      "  kntr 4b7x 9q2z hhhh ",
      "KNTR--4B7X–9Q2Z—HHHH",
      "Kntr-4B7X 9q2z-HhHh",
    ]) {
      expect(normalizeKey(shape), shape).toBe("KNTR-4B7X-9Q2Z-HHHH");
    }
    // A bare 12-character key that starts with KNTR keeps it.
    expect(normalizeKey("kntr-4b7x-9q2z")).toBe("KNTR-KNTR-4B7X-9Q2Z");
    expect(normalizeKey("KNTR-KNTR-4B7X-9Q2Z")).toBe("KNTR-KNTR-4B7X-9Q2Z");
    for (const partial of ["", "KNTR-", "KNTR-4B7X", "4B7X-9Q2Z-HHH", "4B7X-9Q2Z-HHHH-2", "4B7X-9Q2Z-HHH0", "4B7X-9Q2Z-HHHO"]) {
      expect(normalizeKey(partial), partial).toBeNull();
    }
    expect(keyComplete("kntr 4b7x 9q2z hhhh")).toBe(true);
    expect(keyComplete("KNTR-4B7X")).toBe(false);
  });
});

describe("license host", () => {
  it("first launch: sign in (opens the browser) or a key; no way around it", async () => {
    api.signInStart.mockResolvedValue({ state: "waiting", userCode: "RKPH-XHVM", url: "https://account.kinetra.live/device?code=RKPH-XHVM", expiresAt: 0 });
    await show(view({ welcome: true }));
    await fireEvent.click(screen.getByRole("button", { name: "Sign in to get your free license" }));
    await vi.waitFor(() => expect(opener.openUrl).toHaveBeenCalledWith("https://account.kinetra.live/device?code=RKPH-XHVM"));
    // The core reports progress: the code shows.
    await show(view({ welcome: true, signin: { state: "waiting", userCode: "RKPH-XHVM", url: "u", expiresAt: 0 } }));
    expect(screen.getByText("RKPH-XHVM")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(api.signInCancel).toHaveBeenCalled();
    await show(view({ welcome: true }));
    expect(screen.queryByRole("button", { name: /continue/i })).toBeNull();
  });

  it("a key typed by hand stays as typed, character by character", async () => {
    await show(view({ welcome: true }));
    await fireEvent.click(screen.getByRole("button", { name: "I have a license key" }));
    const input = screen.getByLabelText("License key") as HTMLInputElement;
    const button = () => screen.getByRole("button", { name: "Sign in and add key" }) as HTMLButtonElement;
    for (const typed of ["KNTR-4B7X-9Q2Z-HHHH", "kntr-4b7x-9q2z-hhhh", "4b7x 9q2z hhhh", "kntr4b7x9q2zhhhh"]) {
      input.value = "";
      await fireEvent.input(input);
      let so = "";
      for (const ch of typed) {
        await typeKey(input, ch);
        so += ch;
        expect(input.value).toBe(so);
        expect(input.selectionStart).toBe(so.length);
      }
      expect(button().disabled).toBe(false);
      // Tidied once, when the field loses focus.
      await fireEvent.blur(input);
      expect(input.value).toBe("KNTR-4B7X-9Q2Z-HHHH");
    }
    // A fix in the middle keeps the cursor where it is.
    input.value = "KNTR-4B7X-9QZ-HHHH";
    await fireEvent.input(input);
    input.setSelectionRange(12, 12);
    await typeKey(input, "2");
    expect(input.value).toBe("KNTR-4B7X-9Q2Z-HHHH");
    expect(input.selectionStart).toBe(13);
    // An incomplete key stays as typed, also on blur.
    input.value = "";
    await fireEvent.input(input);
    await typeKey(input, "kntr-4b7");
    await fireEvent.blur(input);
    expect(input.value).toBe("kntr-4b7");
    expect(button().disabled).toBe(true);
  });

  it("a pasted key is tidied at once, with or without KNTR-", async () => {
    await show(view({ welcome: true }));
    await fireEvent.click(screen.getByRole("button", { name: "I have a license key" }));
    const input = screen.getByLabelText("License key") as HTMLInputElement;
    for (const pasted of ["KNTR-4B7X-9Q2Z-HHHH", "4b7x-9q2z-hhhh", "  kntr 4b7x 9q2z hhhh\n", "4B7X9Q2ZHHHH"]) {
      await pasteKey(input, pasted);
      expect(input.value).toBe("KNTR-4B7X-9Q2Z-HHHH");
    }
    await pasteKey(input, "not a key");
    expect(input.value).toBe("not a key");
  });

  it("a license key is redeemed after sign-in, in its tidy form", async () => {
    api.signInStart.mockResolvedValue({ state: "idle" });
    await show(view({ welcome: true }));
    await fireEvent.click(screen.getByRole("button", { name: "I have a license key" }));
    const input = screen.getByLabelText("License key") as HTMLInputElement;
    await typeKey(input, "kntr 4b7x9q2zhhhh");
    expect(input.value).toBe("kntr 4b7x9q2zhhhh");
    await fireEvent.click(screen.getByRole("button", { name: "Sign in and add key" }));
    expect(api.signInStart).toHaveBeenCalled();
    expect(api.licenseRedeem).not.toHaveBeenCalled();
    // Signed in: the key goes to the core.
    api.licenseView.mockResolvedValue(view({ signedIn: true }));
    license.start();
    handlers.get("license-changed")!(view({ signedIn: true }));
    expect(api.licenseRedeem).toHaveBeenCalledWith("KNTR-4B7X-9Q2Z-HHHH");
  });

  it("losing access on air: a quiet notice, nothing blocks", async () => {
    await show(view({ status: "expired", entitlements: ["core.app", "pro.ai"], pending: ["core.app"] }));
    expect(screen.getByRole("status").textContent).toBe("Your Pro subscription ended. Kinetra keeps running until you end the show.");
    expect(screen.queryByRole("dialog")).toBeNull();
    await show(view({ status: "reduced", entitlements: ["core.app", "pro.ai"] }));
    expect(screen.getByRole("status").textContent).toContain("Pro features are limited until it does");
  });

  it("Pro on another computer: Move Pro here", async () => {
    await show(
      view({
        upgradeBlocked: { license_id: "l", plan: "pro_yearly", reason: "seats_full", activations: [{ id: "a1", machine_name: "STUDIO-PC", slot: "main", created_at: null, last_refreshed_at: null, this_machine: false }] },
      }),
    );
    expect(screen.getByRole("heading", { name: "Pro is active on STUDIO-PC. Move Pro here?" })).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Move Pro here" }));
    expect(api.licenseMoveHere).toHaveBeenCalledWith("a1");
  });

  it("the move offer names the blocked license's plan", async () => {
    const activations = [{ id: "a1", machine_name: "STUDIO-PC", slot: "main", created_at: null, last_refreshed_at: null, this_machine: false }];
    const team = { id: "l-team", plan: "business_monthly", plan_name: "Kinetra Team", kind: "subscription", status: "active", entitlements: [], seats: 5, seats_used: 5, backup_used: false, starts_at: null, ends_at: null, updates_until: null, revoked_at: null, beta_program_id: null, activations };
    await show(view({ licenses: [team], upgradeBlocked: { license_id: "l-team", plan: "business_monthly", reason: "seats_full", activations } }));
    expect(screen.getByRole("heading", { name: "Kinetra Team is active on STUDIO-PC. Move Kinetra Team here?" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Move Kinetra Team here" })).toBeTruthy();
  });

  it("seats full: deactivate one and use this computer, or use as backup", async () => {
    await show(
      view({
        notice: { kind: "seatsFull", code: "seats_full", backup: true, activations: [{ id: "a2", machine_name: "TRUCK", slot: "main", created_at: null, last_refreshed_at: null, this_machine: false }] },
      }),
    );
    await fireEvent.click(screen.getByRole("button", { name: "Deactivate and use this computer" }));
    await vi.waitFor(() => expect(api.licenseActivate).toHaveBeenCalledWith("main"));
    expect(api.licenseDeactivate).toHaveBeenCalledWith("a2");
    await fireEvent.click(screen.getByRole("button", { name: "Use as backup" }));
    expect(api.licenseActivate).toHaveBeenCalledWith("backup");
  });

  it("a plan without a backup computer offers no backup, only freeing a seat", async () => {
    const activations = [{ id: "a2", machine_name: "TRUCK", slot: "main", created_at: null, last_refreshed_at: null, this_machine: false }];
    await show(view({ notice: { kind: "seatsFull", code: "seats_full", backup: false, activations } }));
    expect(screen.queryByRole("button", { name: "Use as backup" })).toBeNull();
    await show(view({ notice: { kind: "seatsFull", code: "backup_not_included", backup: false, activations } }));
    expect(screen.getByRole("heading", { name: "This plan doesn't include a backup computer" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Use as backup" })).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Deactivate and use this computer" }));
    await vi.waitFor(() => expect(api.licenseActivate).toHaveBeenCalledWith("main"));
  });

  it("Beta Ended waits for the show to end and shows the signed lines", async () => {
    const beta = { name: "Spring", state: "ended" as const, endsAt: 0, endMessage: ["Beta Ended", "Thanks for testing!", "Watch out for a new beta soon."], ended: true, blocking: false };
    await show(view({ beta, onAir: true }));
    expect(screen.queryByText("Beta Ended")).toBeNull();
    await show(view({ beta, onAir: false }));
    expect(screen.getByRole("heading", { name: "Beta Ended" })).toBeTruthy();
    expect(screen.getByText("Watch out for a new beta soon.")).toBeTruthy();
    // Stable: Continue (Free). Beta / canary: blocked, with the download link.
    expect(screen.getByRole("button", { name: "Continue" })).toBeTruthy();
    api.cloudLinks.mockResolvedValue({ account: "a", pricing: "p", download: "https://kinetra.live/download" });
    await show(view({ beta: { ...beta, blocking: true } }));
    expect(screen.queryByRole("button", { name: "Continue" })).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Download the stable version" }));
    await vi.waitFor(() => expect(opener.openUrl).toHaveBeenCalledWith("https://kinetra.live/download"));
  });

  it("the trial popups: started, then ends soon with Upgrade; never on air; each closes for good", async () => {
    const endsAt = Date.now() / 1000 + 7 * 86_400;
    const trial = { endsAt, days: 7, active: true, show: "started" as const };
    await show(view({ plan: "trial", trial: { ...trial, show: null }, onAir: true }));
    expect(screen.queryByRole("dialog")).toBeNull();
    // The core holds it on air (show: null); off air it comes.
    await show(view({ plan: "trial", trial }));
    expect(screen.getByRole("heading", { name: "You've received a 7-day Pro trial" })).toBeTruthy();
    expect(screen.getByText(/We'll notify you before it expires\./)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Upgrade to Pro" })).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Got it" }));
    expect(api.licenseTrialDismiss).toHaveBeenCalledWith("started");
    expect(screen.queryByRole("dialog")).toBeNull();
    api.cloudLinks.mockResolvedValue({ account: "a", pricing: "p", download: "d", billing: "https://account.kinetra.live/billing" });
    await show(view({ plan: "trial", trial: { ...trial, endsAt: Date.now() / 1000 + 2 * 86_400, show: "endsSoon" } }));
    expect(screen.getByRole("heading", { name: "Your Pro trial ends in 2 days" })).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Upgrade to Pro" }));
    expect(api.licenseTrialDismiss).toHaveBeenLastCalledWith("endsSoon");
    await vi.waitFor(() => expect(opener.openUrl).toHaveBeenCalledWith("https://account.kinetra.live/billing"));
  });

  it("the trial ended: Continue on Free, or Escape; waits behind the welcome screen", async () => {
    const trial = { endsAt: Date.now() / 1000 - 60, days: 7, active: false, show: "ended" as const };
    await show(view({ welcome: true, trial }));
    expect(screen.queryByRole("heading", { name: /trial has ended/ })).toBeNull();
    await show(view({ plan: "free", trial }));
    const dialog = screen.getByRole("dialog", { name: "Your 7-day Pro trial has ended" });
    expect(screen.getByRole("button", { name: "Continue on Free" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Upgrade to Pro" })).toBeTruthy();
    await fireEvent.keyDown(dialog, { key: "Escape" });
    expect(api.licenseTrialDismiss).toHaveBeenCalledWith("ended");
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("outputs that didn't start at launch on Free: a quiet notice with Upgrade to Pro and Dismiss, never a dialog", async () => {
    api.cloudLinks.mockResolvedValue({ account: "a", pricing: "p", download: "d", billing: "https://account.kinetra.live/billing" });
    await show(view());
    const held = {
      used: 1,
      limit: 1,
      free: true,
      upgradeTo: 8,
      running: ["Program"],
      refused: [
        { id: "b", name: "Stage", reason: "start" },
        { id: "c", name: "Lobby", reason: "start" },
      ],
    };
    handlers.get("output-limit")!(held);
    await tick();
    const note = document.querySelector("[data-outputs-not-started]") as HTMLElement;
    expect(note.getAttribute("role")).toBe("status");
    expect(note.textContent).toContain("Kinetra Free runs 1 output at a time, so Stage and Lobby didn't start.");
    expect(screen.queryByRole("dialog")).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Upgrade to Pro" }));
    await vi.waitFor(() => expect(opener.openUrl).toHaveBeenCalledWith("https://account.kinetra.live/billing"));
    await fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(document.querySelector("[data-outputs-not-started]")).toBeNull();
    // After an upgrade there's nothing to explain: they start when turned on.
    handlers.get("output-limit")!({ ...held, refused: [{ id: "d", name: "Foyer", reason: "start" }] });
    await tick();
    expect(document.querySelector("[data-outputs-not-started]")).toBeTruthy();
    handlers.get("output-limit")!({ ...held, limit: 8, free: false, upgradeTo: null });
    await tick();
    expect(document.querySelector("[data-outputs-not-started]")).toBeNull();
  });

  it("an output held back so it doesn't cover Kinetra: a notice on any plan, Turn on asks first", async () => {
    await show(view());
    prefs.set({ theme: "dark", backup: { enabled: true, intervalMinutes: 15, retention: 10 }, outputs: [
      { id: "a", kind: "display", name: "Program", enabled: false, display: { id: "d", name: "D", edidKey: "", width: 1920, height: 1080 }, screenId: null, mode: "fill", background: { kind: "black" }, keyOf: null, alwaysOnTop: true },
    ] });
    const held = { used: 0, limit: 8, free: false, upgradeTo: null, running: [], refused: [{ id: "a", name: "Program", reason: "cover" }] };
    handlers.get("output-limit")!(held);
    await tick();
    const note = document.querySelector("[data-outputs-covering]") as HTMLElement;
    expect(note.getAttribute("role")).toBe("status");
    expect(note.textContent).toContain("Program didn't start, so it doesn't cover Kinetra.");
    expect(screen.queryByRole("dialog")).toBeNull();
    // Cancel in the warning: nothing changes.
    cover.confirmCover.mockResolvedValueOnce(false);
    await fireEvent.click(screen.getByRole("button", { name: "Turn on" }));
    await vi.waitFor(() => expect(cover.confirmCover).toHaveBeenCalledWith("a", "Program"));
    expect(prefsApi.setPrefs).not.toHaveBeenCalled();
    // Turn on in the warning: saved on.
    await fireEvent.click(screen.getByRole("button", { name: "Turn on" }));
    await vi.waitFor(() => expect(prefsApi.setPrefs).toHaveBeenCalled());
    expect((prefsApi.setPrefs.mock.calls[0][0] as { outputs: { enabled: boolean }[] }).outputs[0].enabled).toBe(true);
    await fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(document.querySelector("[data-outputs-covering]")).toBeNull();
  });

  it("a trial that ends on air says so in the notice", async () => {
    await show(view({ plan: "trial", status: "expired", entitlements: ["core.app", "pro.ai"], pending: ["core.app"] }));
    expect(screen.getByRole("status").textContent).toBe("Your Pro trial ended. Kinetra keeps running until you end the show.");
  });
});

describe("trial words", () => {
  it("names the plan and never makes up a length", () => {
    expect(planName("trial")).toBe("Kinetra Trial");
    const t = { endsAt: 1_800_000_000, days: null, active: true, show: "started" as const };
    expect(trialCopy(t)?.title).toBe("You've received a Pro trial");
    expect(trialCopy({ ...t, show: "ended" })?.title).toBe("Your Pro trial has ended");
    expect(trialCopy({ ...t, show: null })).toBeNull();
  });

  it("says up front what happens to templates made with AI", () => {
    const t = { endsAt: 1_800_000_000, days: 7, active: true, show: "started" as const };
    expect(trialCopy(t)?.body).toMatch(/Templates you make with AI during the trial need Pro to edit once it ends.$/);
    expect(trialCopy({ ...t, show: "ended" })?.body).toMatch(/keep working, with a trial mark on air until you upgrade.$/);
  });

  it("counts down in days, then hours", () => {
    const now = 1_800_000_000;
    const soon = (s: number) => trialCopy({ endsAt: now + s, days: 7, active: true, show: "endsSoon" }, now)?.title;
    expect(soon(36 * 3600)).toBe("Your Pro trial ends in 2 days");
    expect(soon(26 * 3600)).toBe("Your Pro trial ends in 1 day");
    expect(soon(5 * 3600 + 60)).toBe("Your Pro trial ends in 5 hours");
    expect(soon(70 * 60)).toBe("Your Pro trial ends in 1 hour");
    expect(soon(20 * 60)).toBe("Your Pro trial ends in less than an hour");
  });
});
