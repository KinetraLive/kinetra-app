// Makes a fake release appear in a debug build of Kinetra, to try the "New update available"
// dialog (src-tauri/src/updates.rs, debug builds only):
//
//   1. start the app with KINETRA_UPDATE_FAKE=<file> (default file below), e.g.
//        $env:KINETRA_UPDATE_FAKE = "$env:TEMP\kinetra-fake-release.json"; pnpm tauri dev
//   2. node scripts/fake-release.mjs 0.3.0        → within 15 s the dialog offers 0.3.0
//      node scripts/fake-release.mjs 0.4.0 --history 0.3.1,0.3.0
//                                                 → 0.4.0, with 0.3.1 and 0.3.0's notes under it
//      node scripts/fake-release.mjs --clear      → no release (up to date)
//
// "A release appears while on air": take a layer on air in Control, run step 2, and the dialog
// waits; take it off air and it shows right after (after the out-animation). Update now refuses
// a fake release. The file has the update feed's shape (version, notes, pub_date, history).
//
//   --file <path>   another file (default: %TEMP%/kinetra-fake-release.json)

import { rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const SAMPLE = [
  "Animate your templates on a timeline: pick any part of the graphic in the preview.",
  "Kinetra tells you when a browser source runs on a browser too old for its graphics.",
  "Restoring a backup is more robust.",
];

export function fakeFeed(version, history = [], now = new Date()) {
  const day = 24 * 60 * 60 * 1000;
  const date = (i) => new Date(now.getTime() - i * 7 * day).toISOString().replace(/\.\d{3}Z$/, "Z");
  return {
    version,
    notes: SAMPLE.join("\n"),
    pub_date: date(0),
    history: history.map((v, i) => ({ version: v, notes: `Fixes and improvements in ${v}.`, pub_date: date(i + 1) })),
    platforms: {},
  };
}

function main(argv) {
  const at = (flag) => {
    const i = argv.indexOf(flag);
    return i >= 0 ? argv[i + 1] : undefined;
  };
  const file = at("--file") ?? join(tmpdir(), "kinetra-fake-release.json");
  if (argv.includes("--clear")) {
    rmSync(file, { force: true });
    console.log(`no fake release (${file} removed)`);
    return;
  }
  const version = argv.find((a, i) => !a.startsWith("--") && !["--file", "--history"].includes(argv[i - 1]));
  if (!version || !/^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/.test(version)) {
    console.error("usage: node scripts/fake-release.mjs <version> [--history a,b] [--file F] | --clear");
    process.exit(2);
  }
  const history = (at("--history") ?? "").split(",").map((v) => v.trim()).filter(Boolean);
  writeFileSync(file, JSON.stringify(fakeFeed(version, history), null, 2));
  console.log(`fake release ${version} written to ${file}; the app reads it within 15 s`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main(process.argv.slice(2));
