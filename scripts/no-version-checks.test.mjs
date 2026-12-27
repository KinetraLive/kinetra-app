import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { describe, expect, it } from "vitest";
import { withoutVersionChecks } from "./no-version-checks.mjs";

const require = createRequire(import.meta.url);
const kit = dirname(require.resolve("@sveltejs/kit/package.json"));
const client = readFileSync(join(kit, "src/runtime/client/client.js"), "utf8");
const checks = (code) => code.match(/updated\.check\(\)/g)?.length ?? 0;

describe("no version checks", () => {
  it("takes the focus and visibility checks out of the installed SvelteKit", () => {
    const out = withoutVersionChecks(client);
    expect(checks(out)).toBe(checks(client) - 2);
    expect(out).not.toMatch(/addEventListener\(\s*['"]focus['"]/);
    // The visibility listener stays (it saves scroll state when the window is hidden).
    expect(out).toMatch(/addEventListener\(\s*['"]visibilitychange['"]/);
  });

  it("fails loudly when SvelteKit's code changed", () => {
    expect(() => withoutVersionChecks("addEventListener('focus', () => {});")).toThrow(/SvelteKit changed/);
  });
});
