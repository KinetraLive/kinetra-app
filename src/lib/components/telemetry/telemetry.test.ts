// Usage data: the prompt (equal answers, neither focused, Esc = Don't share, only when the core
// says it's due, once per session, never on top of another dialog) and Preferences › Privacy.
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

type Handler = (payload: unknown) => void;
const events = vi.hoisted(() => ({ handlers: new Map<string, Handler>() }));
const api = vi.hoisted(() => ({
  on: vi.fn((event: string, h: Handler) => {
    events.handlers.set(event, h);
    return () => events.handlers.delete(event);
  }),
  toAppError: (e: unknown) => ({ code: "internal", message: String(e) }),
  telemetryView: vi.fn(),
  setTelemetry: vi.fn(async (on: boolean) => ({ sharing: on, ask: false })),
}));
const opener = vi.hoisted(() => ({ openUrl: vi.fn(async () => {}) }));
vi.mock("$lib/api", () => api);
vi.mock("$lib/api/telemetry", () => api);
vi.mock("@tauri-apps/plugin-opener", () => opener);

import { loadTelemetryPrompt, resetTelemetryPromptForTests } from "./load";
import { PRIVACY_URL, REVISION, TEXTS } from "./texts";

const emit = (event: string, payload: unknown) => events.handlers.get(event)?.(payload);

// The prompt and the pane are lazy chunks: load them before the tests (docs/TESTING.md).
let PrivacyPane: typeof import("../settings/panes/PrivacyPane.svelte").default;
beforeAll(async () => {
  await import("./TelemetryPrompt.svelte");
  PrivacyPane = (await import("../settings/panes/PrivacyPane.svelte")).default;
});
beforeEach(() => {
  vi.clearAllMocks();
  events.handlers.clear();
  resetTelemetryPromptForTests();
  api.telemetryView.mockResolvedValue({ sharing: false, ask: false });
});
afterEach(() => {
  document.querySelectorAll("dialog").forEach((d) => d.remove());
  cleanup();
});

describe("the usage data prompt", () => {
  it("shows equal answers, neither focused, with the approved text", async () => {
    api.telemetryView.mockResolvedValue({ sharing: false, ask: true });
    await loadTelemetryPrompt();
    const dialog = await screen.findByRole("dialog", { name: "Help improve Kinetra" });
    expect(dialog.textContent).toContain("You can change this anytime in Preferences › Privacy.");
    const share = screen.getByRole("button", { name: "Share usage data" });
    const dont = screen.getByRole("button", { name: "Don't share" });
    expect(share.className).toBe(dont.className);
    expect(document.activeElement).not.toBe(share);
    expect(document.activeElement).not.toBe(dont);
  });

  it("Share usage data says yes; Don't share says no", async () => {
    api.telemetryView.mockResolvedValue({ sharing: false, ask: true });
    await loadTelemetryPrompt();
    await fireEvent.click(await screen.findByRole("button", { name: "Share usage data" }));
    expect(api.setTelemetry).toHaveBeenCalledWith(true);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

    resetTelemetryPromptForTests();
    await loadTelemetryPrompt();
    await fireEvent.click(await screen.findByRole("button", { name: "Don't share" }));
    expect(api.setTelemetry).toHaveBeenLastCalledWith(false);
  });

  it("Esc is Don't share", async () => {
    api.telemetryView.mockResolvedValue({ sharing: false, ask: true });
    await loadTelemetryPrompt();
    const dialog = await screen.findByRole("dialog");
    await fireEvent(dialog, new Event("cancel", { cancelable: true }));
    expect(api.setTelemetry).toHaveBeenCalledWith(false);
    expect(api.setTelemetry).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("waits for the core, and shows once per session", async () => {
    await loadTelemetryPrompt();
    await waitFor(() => expect(api.telemetryView).toHaveBeenCalled());
    expect(screen.queryByRole("dialog")).toBeNull();
    emit("telemetry-changed", { sharing: false, ask: true });
    await screen.findByRole("dialog");
    emit("telemetry-changed", { sharing: false, ask: true });
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
  });

  it("waits for another open dialog to close first", async () => {
    const other = document.createElement("dialog");
    other.setAttribute("open", "");
    other.setAttribute("aria-label", "What's new");
    document.body.append(other);
    api.telemetryView.mockResolvedValue({ sharing: false, ask: true });
    await loadTelemetryPrompt();
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.queryByRole("dialog", { name: "Help improve Kinetra" })).toBeNull();
    other.removeAttribute("open");
    other.dispatchEvent(new Event("close"));
    await screen.findByRole("dialog", { name: "Help improve Kinetra" });
  });
});

describe("Preferences › Privacy", () => {
  it("shows the switch off by default and turns sharing on and off", async () => {
    render(PrivacyPane);
    const sw = await screen.findByRole("switch", { name: "Share usage data" });
    await waitFor(() => expect(sw.getAttribute("aria-checked")).toBe("false"));
    await waitFor(() => expect(sw.hasAttribute("disabled")).toBe(false));
    await fireEvent.click(sw);
    expect(api.setTelemetry).toHaveBeenCalledWith(true);
    await waitFor(() => expect(sw.getAttribute("aria-checked")).toBe("true"));
    await fireEvent.click(sw);
    expect(api.setTelemetry).toHaveBeenLastCalledWith(false);
  });

  it("follows changes from elsewhere and links to the policy", async () => {
    render(PrivacyPane);
    const sw = await screen.findByRole("switch", { name: "Share usage data" });
    emit("telemetry-changed", { sharing: true, ask: false });
    await waitFor(() => expect(sw.getAttribute("aria-checked")).toBe("true"));
    const link = screen.getByRole("link", { name: "What we collect" });
    expect(link.getAttribute("href")).toBe(PRIVACY_URL);
    await fireEvent.click(link);
    await waitFor(() => expect(opener.openUrl).toHaveBeenCalledWith(PRIVACY_URL));
  });
});

describe("the texts", () => {
  it("are revision 1, in English and Norwegian, with equal answers", () => {
    expect(REVISION).toBe(1);
    for (const t of Object.values(TEXTS)) {
      expect(t.share).not.toBe(t.dontShare);
      expect(t.title && t.body && t.toggle && t.line && t.link).toBeTruthy();
    }
    expect(PRIVACY_URL).toBe("https://kinetra.live/legal/privacy#app-usage-data");
  });
});
