// The update popup: shown when the automatic check offers an update (the event, or the offer at
// mount), closed for that version, Update now with progress and the on-air refusal, View changes.
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { UpdateCheck } from "$lib/types";
import UpdatePopup from "./UpdatePopup.svelte";

type Handler = (payload: unknown) => void;
const events = vi.hoisted(() => ({ handlers: new Map<string, Handler>() }));
const api = vi.hoisted(() => ({
  on: vi.fn((event: string, h: Handler) => {
    events.handlers.set(event, h);
    return () => events.handlers.delete(event);
  }),
  updateOffer: vi.fn(),
  dismissUpdate: vi.fn(async (_v: string) => {}),
  installUpdate: vi.fn(),
  checkForUpdate: vi.fn(),
  cloudLinks: vi.fn(async () => ({ account: "a", pricing: "p", download: "https://kinetra.live/download" })),
}));
vi.mock("$lib/api", () => ({
  ...api,
  toAppError: (e: unknown) =>
    e && typeof e === "object" && "code" in e ? e : { code: "internal", message: String(e) },
}));
vi.mock("$lib/api/app", () => api);
vi.mock("$lib/api/license", () => api);
const opener = vi.hoisted(() => ({ openUrl: vi.fn(async (_u: string) => {}) }));
vi.mock("@tauri-apps/plugin-opener", () => opener);

const emit = (event: string, payload: unknown) => events.handlers.get(event)?.(payload);
const offer = (patch: Partial<UpdateCheck> = {}): UpdateCheck => ({
  available: true,
  version: "0.2.0",
  notes: "Calmer page switches.",
  date: null,
  blocked: null,
  ...patch,
});

beforeEach(() => {
  vi.clearAllMocks();
  events.handlers.clear();
  api.updateOffer.mockResolvedValue(null);
});
afterEach(() => cleanup());

describe("update popup", () => {
  it("shows nothing until an update is offered, then the version and its actions", async () => {
    render(UpdatePopup);
    await waitFor(() => expect(api.updateOffer).toHaveBeenCalled());
    expect(screen.queryByText(/is available/)).toBeNull();
    emit("update-available", offer());
    expect((await screen.findByRole("status")).textContent).toMatch(/Kinetra\s*0\.2\.0\s*is available/);
    expect(screen.getByRole("button", { name: "Update now" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "View changes" })).toBeTruthy();
    // It never takes focus when it appears.
    expect(document.activeElement).toBe(document.body);
  });

  it("shows an offer made before it mounted", async () => {
    api.updateOffer.mockResolvedValue(offer({ version: "0.3.0" }));
    render(UpdatePopup);
    expect((await screen.findByRole("status")).textContent).toMatch(/0\.3\.0/);
  });

  it("X closes it for that version", async () => {
    render(UpdatePopup);
    emit("update-available", offer());
    await fireEvent.click(await screen.findByRole("button", { name: "Dismiss" }));
    expect(api.dismissUpdate).toHaveBeenCalledWith("0.2.0");
    expect(screen.queryByText(/is available/)).toBeNull();
  });

  it("Update now installs with progress; an on-air refusal disables it with the reason", async () => {
    let fail: (e: unknown) => void = () => {};
    api.installUpdate.mockImplementation(() => new Promise((_, reject) => (fail = reject)));
    render(UpdatePopup);
    emit("update-available", offer());
    await fireEvent.click(await screen.findByRole("button", { name: "Update now" }));
    expect(api.installUpdate).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(events.handlers.has("update-progress")).toBe(true));
    emit("update-progress", { downloaded: 5 * 1024 * 1024, total: 20 * 1024 * 1024, phase: "download" });
    await screen.findByRole("progressbar", { name: "Installing the update" });
    expect(screen.getByText(/^Downloading /)).toBeTruthy();
    // No closing mid-install.
    expect(screen.queryByRole("button", { name: "Dismiss" })).toBeNull();

    fail({ code: "onAir", message: "Take everything off air before installing." });
    await screen.findByText("Take everything off air before installing.");
    expect((screen.getByRole("button", { name: "Update now" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("other install errors show under the buttons", async () => {
    api.installUpdate.mockRejectedValue({ code: "internal", message: "signature mismatch" });
    render(UpdatePopup);
    emit("update-available", offer());
    await fireEvent.click(await screen.findByRole("button", { name: "Update now" }));
    expect((await screen.findByRole("alert")).textContent).toBe("Couldn't install the update: signature mismatch");
  });

  it("a failed download shows the core's sentence on its own", async () => {
    api.installUpdate.mockRejectedValue({ code: "updateDownload", message: "Couldn't download the update. Try again later." });
    render(UpdatePopup);
    emit("update-available", offer());
    await fireEvent.click(await screen.findByRole("button", { name: "Update now" }));
    expect((await screen.findByRole("alert")).textContent).toBe("Couldn't download the update. Try again later.");
  });

  it("View changes opens the download page", async () => {
    render(UpdatePopup);
    emit("update-available", offer());
    await fireEvent.click(await screen.findByRole("button", { name: "View changes" }));
    await waitFor(() => expect(opener.openUrl).toHaveBeenCalledWith("https://kinetra.live/download"));
  });

  it("lifts the toasts above itself while shown", async () => {
    render(UpdatePopup);
    expect(document.documentElement.style.getPropertyValue("--toast-offset")).toBe("0px");
    emit("update-available", offer());
    await screen.findByRole("status");
    await fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(document.documentElement.style.getPropertyValue("--toast-offset")).toBe("0px");
  });
});
