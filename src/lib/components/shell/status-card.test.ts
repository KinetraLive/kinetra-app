// The sidebar's status card (design B): its lines, and dots only when the sidebar is folded.
import { cleanup, render, screen } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { OutputConfig, OutputStatus, ServerStatus } from "$lib/types";

const api = vi.hoisted(() => ({
  on: vi.fn(() => () => {}),
  listOutputs: vi.fn(async () => [] as OutputStatus[]),
}));
vi.mock("$lib/api", () => ({ on: api.on }));
vi.mock("$lib/api/outputs", () => ({ listOutputs: api.listOutputs }));

import { prefs } from "$lib/stores/prefs.svelte";
import { server } from "$lib/stores/output-server.svelte";
import StatusCard, { statusLines } from "./StatusCard.svelte";

const running: ServerStatus = { state: "running", port: 7770, url: "http://127.0.0.1:7770", lanUrl: null };
const display = (id: string, enabled = true) =>
  ({ id, kind: "display", name: `Output ${id}`, enabled, screenId: "s1", mode: "fill" }) as unknown as OutputConfig;
const st = (id: string, state: OutputStatus["state"]) => ({ id, state }) as unknown as OutputStatus;

afterEach(() => {
  cleanup();
  prefs.set(null);
  server.status = null;
  vi.clearAllMocks();
});

describe("statusLines", () => {
  it("server, outputs and automation, each a dot with text", () => {
    expect(statusLines(running, [display("a"), display("b")], [st("a", "showing"), st("b", "showing")], false)).toEqual([
      { id: "server", dot: "preview", text: "Server running" },
      { id: "outputs", dot: "preview", text: "Outputs 2 of 2", hint: undefined },
      { id: "automation", dot: "preview", text: "Automation on" },
    ]);
  });

  it("no server line while stopped, no outputs line without enabled outputs; Automation off is amber", () => {
    expect(statusLines({ state: "stopped" }, [display("a", false)], [], true)).toEqual([
      { id: "automation", dot: "warning", text: "Automation off" },
    ]);
  });

  it("a server problem and an output problem are amber; the problem is the hover text", () => {
    const lines = statusLines(
      { state: "error", code: "portInUse", port: 7770, message: "in use" },
      [display("a"), display("b")],
      [st("a", "showing"), st("b", "displayMissing")],
      false,
    );
    expect(lines[0]).toEqual({ id: "server", dot: "warning", text: "Port 7770 is in use", hint: undefined });
    expect(lines[1]).toEqual({ id: "outputs", dot: "warning", text: "Outputs 1 of 2", hint: "Output b: display disconnected" });
    expect(statusLines({ state: "starting", port: 7770 }, [], [], false)[0]).toEqual({ id: "server", dot: "idle", text: "Server starting" });
  });
});

describe("StatusCard", () => {
  it("labelled: the text shows; folded: dots only, the text for screen readers and the hover hint", async () => {
    server.status = running;
    const { unmount } = render(StatusCard, { labelled: true });
    const card = screen.getByRole("list", { name: "Status" });
    expect(card.querySelector(".text")?.textContent).toBe("Server running");
    expect(card.querySelectorAll(".tally").length).toBe(2);
    unmount();

    render(StatusCard, { labelled: false });
    const folded = screen.getByRole("list", { name: "Status" });
    expect(folded.classList.contains("folded")).toBe(true);
    expect(folded.querySelector(".text")).toBeNull();
    expect(folded.querySelector(".visually-hidden")?.textContent).toBe("Server running");
    expect(folded.querySelector("li")?.getAttribute("title")).toBe("Server running");
  });

  it("asks for output status only while an output is enabled", async () => {
    render(StatusCard, { labelled: true });
    expect(api.listOutputs).not.toHaveBeenCalled();
    cleanup();
    prefs.set({ theme: "dark", outputs: [display("a")] } as never);
    api.listOutputs.mockResolvedValue([st("a", "showing")]);
    render(StatusCard, { labelled: true });
    expect(await screen.findByText("Outputs 1 of 1")).toBeTruthy();
    expect(api.listOutputs).toHaveBeenCalledTimes(1);
    expect(api.on).toHaveBeenCalledWith("outputs-changed", expect.any(Function));
  });
});
