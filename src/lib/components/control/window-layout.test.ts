// A pop-out window's Control keeps its layout choices (selected screen, view, columns, hidden
// screens, panel width) to itself; shared settings still go to the project's ui-state.
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { UiState } from "$lib/types";

const api = vi.hoisted(() => ({
  getUiState: vi.fn(),
  setUiState: vi.fn(async (v: unknown) => v),
  on: vi.fn(() => () => {}),
  call: vi.fn(),
  toAppError: (e: unknown) => ({ code: "internal", message: String(e) }),
}));
vi.mock("$lib/api", () => api);

import { uiState } from "$lib/stores/uiState.svelte";
import { ControlCtl, DEFAULT_CONTROL } from "./control.svelte";

const state = (patch: Partial<UiState["control"]> = {}): UiState =>
  ({ sidebarPinned: false, control: { ...DEFAULT_CONTROL, selectedScreenId: "s1", ...patch } }) as UiState;

beforeEach(() => {
  vi.clearAllMocks();
  uiState.set(state());
});

describe("Control's layout in a pop-out window", () => {
  it("keeps the selection, view, columns and panel width in the window", async () => {
    const ctl = new ControlCtl({ local: true });
    ctl.select("s2");
    ctl.setView("single");
    ctl.setColumns(3);
    await ctl.setPanelWidth(400);
    ctl.setHidden("s3", true);
    expect(ctl.ui).toMatchObject({ selectedScreenId: "s2", view: "single", gridColumns: 3, panelWidth: 400, hiddenScreenIds: ["s3"] });
    expect(ctl.windowLayout).toEqual({ selectedScreenId: "s2", view: "single", gridColumns: 3, panelWidth: 400, hiddenScreenIds: ["s3"] });
    expect(api.setUiState).not.toHaveBeenCalled();
    expect(uiState.value?.control.selectedScreenId).toBe("s1");
  });

  it("shares live edit and Automation off with every window", async () => {
    const ctl = new ControlCtl({ local: true });
    ctl.select("s2");
    ctl.setLiveEdit("immediate");
    await vi.waitFor(() => expect(api.setUiState).toHaveBeenCalledTimes(1));
    const saved = api.setUiState.mock.calls[0][0] as unknown as UiState;
    expect(saved.control.liveEdit).toBe("immediate");
    // The window's own selection never reaches the file.
    expect(saved.control.selectedScreenId).toBe("s1");
  });

  it("follows the project's choice until the window makes its own", () => {
    const ctl = new ControlCtl({ local: true });
    uiState.set(state({ gridColumns: 4 }));
    expect(ctl.ui.gridColumns).toBe(4);
    ctl.setColumns(2);
    uiState.set(state({ gridColumns: 5 }));
    expect(ctl.ui.gridColumns).toBe(2);
  });

  it("the main window's Control writes its layout to the project as before", async () => {
    const ctl = new ControlCtl({ local: false });
    expect(ctl.windowLayout).toBeNull();
    ctl.select("s2");
    await vi.waitFor(() => expect(api.setUiState).toHaveBeenCalledTimes(1));
    expect((api.setUiState.mock.calls[0][0] as unknown as UiState).control.selectedScreenId).toBe("s2");
  });
});
