// /control's budget: a value imported from $lib/types loads its whole constants chunk (the font
// table, limits), even when Rolldown inlines the value. Control's state, the live mirror and the
// binding labels take types only; their few constants live in small modules of their own.
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const FILES = [
  "src/lib/components/control/control.svelte.ts",
  "src/lib/stores/live.svelte.ts",
  "src/lib/components/fields/binding-label.ts",
];

describe("Control's eager modules", () => {
  it.each(FILES)("%s imports only types from $lib/types", (file) => {
    const src = readFileSync(file, "utf8");
    const imports = [...src.matchAll(/import\s+(type\s+)?\{[^}]*\}\s+from\s+"\$lib\/types"/g)];
    expect(imports.length).toBeGreaterThan(0);
    for (const m of imports) expect(m[1], m[0]).toBe("type ");
  });
});
