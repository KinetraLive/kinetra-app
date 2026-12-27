// SvelteKit asks the server for `_app/version.json` whenever a window gains focus or becomes
// visible (src/runtime/client/client.js), to notice a new deployment. Kinetra updates through its
// own updater, so the request would only add work on every window switch, and SvelteKit has no
// option to turn it off (`version.pollInterval: 0` in kit.config.js stops only the hourly poll).
// This plugin removes the two calls from SvelteKit's client when it is bundled. If SvelteKit
// changes that code and a call can't be found, the build fails instead of letting the checks
// back in quietly (e2e/ui/version-check.spec.ts checks the built app makes no such request).

const CLIENT = /[\\/]@sveltejs[\\/]kit[\\/]src[\\/]runtime[\\/]client[\\/]client\.js$/;

/** `addEventListener('focus', () => { void updated.check(); });` */
const FOCUS = /addEventListener\(\s*['"]focus['"]\s*,\s*\(\)\s*=>\s*\{\s*void updated\.check\(\);\s*\}\s*\);/;
/** The call in the `visibilitychange` listener's "became visible" branch (with its comment). */
const VISIBLE = /(addEventListener\(\s*['"]visibilitychange['"][\s\S]{0,300}?\}\s*else\s*\{)(\s*(?:\/\/[^\n]*\n\s*)?void updated\.check\(\);)/;

/**
 * SvelteKit's client.js without the focus and visibility version checks.
 * @param {string} code
 * @returns {string}
 */
export function withoutVersionChecks(code) {
  if (!FOCUS.test(code) || !VISIBLE.test(code)) {
    throw new Error(
      "kinetra:no-version-checks: SvelteKit's focus / visibility version checks weren't found in " +
        "@sveltejs/kit/src/runtime/client/client.js. SvelteKit changed: update scripts/no-version-checks.mjs.",
    );
  }
  return code.replace(FOCUS, "").replace(VISIBLE, "$1");
}

/** @returns {import("vite").Plugin} */
export function noVersionChecks() {
  let seen = false;
  return {
    name: "kinetra:no-version-checks",
    enforce: "pre",
    transform(code, id) {
      if (!CLIENT.test(id.split("?")[0])) return null;
      seen = true;
      return { code: withoutVersionChecks(code), map: null };
    },
    buildEnd(error) {
      // A production build always bundles the client; not finding it means the path changed.
      if (!error && this.environment?.config.command === "build" && this.environment.name === "client" && !seen) {
        this.error("kinetra:no-version-checks: SvelteKit's client.js was never bundled; update scripts/no-version-checks.mjs.");
      }
    },
  };
}
