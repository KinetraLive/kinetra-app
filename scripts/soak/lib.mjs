// Shared helpers for the soak scripts (Node 22+, no dependencies).
import { execFileSync, spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import path from "node:path";

export const HERE = path.dirname(fileURLToPath(import.meta.url));
export const ROOT = path.resolve(HERE, "..", "..");

/** `--key value` and `--flag` arguments into an object. */
export function args(argv = process.argv.slice(2)) {
  const out = { _: [] };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (!a.startsWith("--")) {
      out._.push(a);
      continue;
    }
    const key = a.slice(2);
    const next = argv[i + 1];
    if (next === undefined || next.startsWith("--")) out[key] = true;
    else {
      out[key] = next;
      i++;
    }
  }
  return out;
}

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/**
 * The Control API token: `KINETRA_TOKEN` if set, else read from the Windows Credential Manager
 * (stable channel) by token.ps1. Kept in memory only; never printed or written.
 */
export function controlToken() {
  if (process.env.KINETRA_TOKEN) return process.env.KINETRA_TOKEN.trim();
  try {
    const out = execFileSync(
      "powershell.exe",
      ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", path.join(HERE, "token.ps1")],
      { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] },
    );
    const token = out.trim();
    if (token.startsWith("kt_")) return token;
  } catch {
    /* fall through */
  }
  throw new Error(
    "No Control API token. Switch the Control API on in Kinetra Soak (Preferences › Network & API), or set KINETRA_TOKEN.",
  );
}

/** A tiny Control API client: REST commands and state. */
export function controlApi(base, token) {
  const headers = { Authorization: `Bearer ${token}`, "Content-Type": "application/json" };
  async function req(method, p, body) {
    const res = await fetch(base + p, { method, headers, body: body === undefined ? undefined : JSON.stringify(body) });
    const text = await res.text();
    let json = null;
    try {
      json = text ? JSON.parse(text) : null;
    } catch {
      /* not JSON */
    }
    return { status: res.status, json };
  }
  return {
    req,
    state: async () => (await req("GET", "/api/state")).json?.state,
    command: (action, args = {}) => req("POST", "/api/command", { action, args }),
  };
}

/** Starts the fixture server (`--port 0`) and returns `{port, cmd(line), quit()}`. */
export async function fixture(exe) {
  const child = spawn(exe, [], { stdio: ["pipe", "pipe", "inherit"] });
  const lines = createInterface({ input: child.stdout });
  const waiting = [];
  lines.on("line", (l) => waiting.shift()?.(l));
  const next = () => new Promise((r) => waiting.push(r));
  const first = await next();
  const port = Number(/^PORT=(\d+)/.exec(first)?.[1]);
  if (!port) throw new Error(`fixture server: ${first}`);
  async function cmd(line) {
    const reply = next();
    child.stdin.write(line + "\n");
    const r = await reply;
    if (!r.startsWith("OK")) throw new Error(`${line.slice(0, 80)} → ${r}`);
    return r.slice(2).trim();
  }
  return { port, cmd, quit: () => (child.stdin.end("quit\n"), new Promise((r) => child.on("exit", r))) };
}
