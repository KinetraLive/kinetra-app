<!--
  The sidebar's status card (design B; a lazy chunk of the sidebar): one line each, a TallyDot and
  text, never color alone.
    Server       "Server running" (green) · "Server starting" (gray) · "Port 7770 is in use" /
                 "Server couldn't start" (amber); no line while stopped (no project)
    Outputs      "Outputs 2 of 2": showing of the enabled outputs on this computer, green when all
                 show, amber when one has a problem (the problems in the hover text), gray
                 otherwise; no line without enabled outputs
    Automation   "Automation on" (green) · "Automation off" (amber), from ui-state
                 `control.automationOff`
  Folded (the icon rail) it shows the dots alone; the text stays for screen readers and in the
  hover hint. Reads the server and prefs stores; asks `listOutputs` and follows `outputs-changed`
  only while outputs are configured. No timers, no polling.

  Props:
    labelled: boolean   the sidebar shows names (else dots only)
-->
<script lang="ts" module>
  import type { OutputConfig, OutputStatus, ServerStatus } from "$lib/types";
  import { warningText } from "$lib/components/outputs/labels";

  export type Dot = "preview" | "warning" | "idle";
  export interface Line {
    id: "server" | "outputs" | "automation";
    dot: Dot;
    text: string;
    /** Hover text when it says more than `text`. */
    hint?: string;
  }

  /** The card's lines (pure, for tests). */
  export function statusLines(
    server: ServerStatus | null,
    outputs: readonly OutputConfig[],
    status: readonly OutputStatus[],
    automationOff: boolean,
  ): Line[] {
    const lines: Line[] = [];
    if (server?.state === "running") lines.push({ id: "server", dot: "preview", text: "Server running" });
    else if (server?.state === "starting") lines.push({ id: "server", dot: "idle", text: "Server starting" });
    else if (server?.state === "error")
      lines.push({
        id: "server",
        dot: "warning",
        text: server.code === "portInUse" ? `Port ${server.port} is in use` : "Server couldn't start",
        hint: server.code === "portInUse" ? undefined : server.message,
      });
    const enabled = outputs.filter((o) => o.enabled);
    if (enabled.length > 0) {
      const of = (o: OutputConfig) => status.find((s) => s.id === o.id);
      const showing = enabled.filter((o) => of(o)?.state === "showing").length;
      const problems = enabled.map((o) => warningText(o, of(o))).filter((w): w is string => !!w);
      lines.push({
        id: "outputs",
        dot: problems.length > 0 ? "warning" : showing === enabled.length ? "preview" : "idle",
        text: `Outputs ${showing} of ${enabled.length}`,
        hint: problems.length > 0 ? problems.join("\n") : undefined,
      });
    }
    lines.push(
      automationOff
        ? { id: "automation", dot: "warning", text: "Automation off" }
        : { id: "automation", dot: "preview", text: "Automation on" },
    );
    return lines;
  }
</script>

<script lang="ts">
  import { on } from "$lib/api";
  import { listOutputs } from "$lib/api/outputs";
  import TallyDot from "$lib/components/TallyDot.svelte";
  import { prefs } from "$lib/stores/prefs.svelte";
  import { server } from "$lib/stores/output-server.svelte";
  import { uiState } from "$lib/stores/uiState.svelte";

  let { labelled }: { labelled: boolean } = $props();

  const outputs = $derived(prefs.value?.outputs ?? []);
  const anyEnabled = $derived(outputs.some((o) => o.enabled));
  let status = $state.raw<readonly OutputStatus[]>([]);

  // Output status only while this computer has an enabled output.
  $effect(() => {
    if (!anyEnabled) return;
    const off = on("outputs-changed", (s) => (status = s));
    listOutputs().then(
      (s) => (status = s),
      () => {},
    );
    return off;
  });

  const lines = $derived(
    statusLines(server.status, outputs, status, uiState.value?.control.automationOff ?? false),
  );
</script>

<ul class="card" class:folded={!labelled} aria-label="Status">
  {#each lines as l (l.id)}
    <li title={labelled ? l.hint : [l.text, l.hint].filter(Boolean).join("\n")}>
      <TallyDot state={l.dot} />
      <span class={labelled ? "text" : "visually-hidden"}>{l.text}</span>
    </li>
  {/each}
</ul>

<style>
  .card {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: 6px;
    margin: var(--s-2) 0 0;
    padding: var(--s-3);
    border-radius: var(--r-panel);
    background: var(--surface-1);
    color: var(--text-muted);
    font-size: var(--fs-sm);
    list-style: none;
  }
  .card.folded {
    align-items: center;
    gap: var(--s-2);
    padding: var(--s-3) 0;
  }
  li {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    min-width: 0;
  }
  .text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
