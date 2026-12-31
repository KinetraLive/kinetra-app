import { describe, expect, it } from "vitest";
import type { OutputLimitView } from "$lib/types";
import { coverNotice, coveringRefusals, inUse, limitMessage, notStartedLine, notStartedNotice, refusalOf } from "./limit";

const free = (over: Partial<OutputLimitView> = {}): OutputLimitView => ({
  used: 1,
  limit: 1,
  free: true,
  upgradeTo: 8,
  running: ["Program"],
  refused: [],
  ...over,
});

describe("output limit words", () => {
  it("counts what's in use", () => {
    expect(inUse(free())).toBe("1 of 1 in use");
    expect(inUse(free({ used: 3, limit: 8, free: false, upgradeTo: null }))).toBe("3 of 8 in use");
  });

  it("says the Free message word for word, naming what runs", () => {
    expect(limitMessage(free())).toBe("Kinetra Free runs 1 output at a time. Turn off Program first, or upgrade to Pro for up to 8.");
  });

  it("names two running outputs, and says 'one' for more", () => {
    // After a trial ended, more than one can still run (the limit never stops a running output).
    expect(limitMessage(free({ used: 2, running: ["Program", "Stage"] }))).toBe(
      "Kinetra Free runs 1 output at a time. Turn off Program and Stage first, or upgrade to Pro for up to 8.",
    );
    expect(limitMessage(free({ used: 3, running: ["A", "B", "C"] }))).toBe(
      "Kinetra Free runs 1 output at a time. Turn one off first, or upgrade to Pro for up to 8.",
    );
  });

  it("offers no upgrade on a paid plan, and says 'outputs' for more than one", () => {
    const paid = free({ used: 8, limit: 8, free: false, upgradeTo: null, running: ["A", "B", "C", "D", "E", "F", "G", "H"] });
    expect(limitMessage(paid)).toBe("Your plan runs 8 outputs at a time. Turn one off first.");
  });

  it("finds an output's refusal", () => {
    const v = free({ refused: [{ id: "a", name: "Program", reason: "turnOn" }] });
    expect(refusalOf(v, "a")?.reason).toBe("turnOn");
    expect(refusalOf(v, "b")).toBeUndefined();
    expect(refusalOf(null, "a")).toBeUndefined();
  });

  it("names the outputs that didn't start", () => {
    expect(notStartedLine(free())).toBeNull();
    expect(notStartedLine(null)).toBeNull();
    const one = free({ refused: [{ id: "a", name: "Stage", reason: "start" }] });
    expect(notStartedLine(one)).toBe("Stage didn't start");
    const three = free({
      refused: [
        { id: "a", name: "Stage", reason: "start" },
        { id: "b", name: "Lobby", reason: "turnOn" },
        { id: "c", name: "Foyer", reason: "start" },
        { id: "d", name: "Web", reason: "start" },
      ],
    });
    expect(notStartedLine(three)).toBe("Stage, Foyer and Web didn't start");
  });

  it("outputs held back so they don't cover Kinetra: their own notice on any plan, and in the pre-show line", () => {
    const pro = free({ limit: 8, free: false, upgradeTo: null, refused: [{ id: "a", name: "Program", reason: "cover" }] });
    expect(coverNotice(pro)).toBe("Program didn't start, so it doesn't cover Kinetra.");
    expect(coveringRefusals(pro).map((r) => r.id)).toEqual(["a"]);
    expect(notStartedNotice(pro)).toBeNull();
    expect(notStartedLine(pro)).toBe("Program didn't start");
    const two = free({
      refused: [
        { id: "a", name: "Program", reason: "cover" },
        { id: "b", name: "Stage", reason: "start" },
        { id: "c", name: "Lobby", reason: "cover" },
      ],
    });
    expect(coverNotice(two)).toBe("Program and Lobby didn't start, so they don't cover Kinetra.");
    expect(notStartedNotice(two)).toBe("Kinetra Free runs 1 output at a time, so Stage didn't start.");
    expect(notStartedLine(two)).toBe("Stage, Program and Lobby didn't start");
    expect(coverNotice(free())).toBeNull();
    expect(coverNotice(null)).toBeNull();
  });

  it("explains in the main window why outputs didn't start, only while on Free", () => {
    const held = free({
      refused: [
        { id: "b", name: "Stage", reason: "start" },
        { id: "c", name: "Lobby", reason: "start" },
      ],
    });
    expect(notStartedNotice(held)).toBe("Kinetra Free runs 1 output at a time, so Stage and Lobby didn't start.");
    expect(notStartedNotice(free())).toBeNull();
    expect(notStartedNotice({ ...held, free: false, limit: 8, upgradeTo: null })).toBeNull();
    expect(notStartedNotice(null)).toBeNull();
  });
});
