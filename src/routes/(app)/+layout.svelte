<!--
  Layout for every in-project route (/dashboard, /templates, ...). Guards on an open project:
  after a webview reload the backend may still have one open, so we ask it once before sending the
  user back to the picker. Until that resolves only the empty --bg frame shows (no shell flash).
  A pop-out window never goes to the picker: without a project it says so and fills again when
  the next project opens (the main window's `project-changed` reaches it).
-->
<script lang="ts">
  import { onMount, type Snippet } from "svelte";
  import { goto } from "$app/navigation";
  import { toAppError } from "$lib/api";
  import AppShell from "$lib/components/shell/AppShell.svelte";
  import { project } from "$lib/stores/project.svelte";
  import { toasts } from "$lib/stores/toasts.svelte";
  import { isPopout } from "$lib/window-kind";

  const pop = isPopout();

  let { children }: { children: Snippet } = $props();

  let resolved = $state(project.current !== null);

  onMount(() => {
    if (resolved) return;
    project
      .refresh()
      .catch((e: unknown) => {
        toasts.push({
          kind: "error",
          message: `Couldn't restore the open project: ${toAppError(e).message}`,
        });
      })
      .finally(() => {
        resolved = true;
      });
  });

  // No project (none restored, or it was closed from elsewhere): back to the picker.
  $effect(() => {
    if (resolved && !project.current && !project.busy && !pop) void goto("/");
  });
</script>

{#if resolved && project.current}
  <AppShell>{@render children()}</AppShell>
{:else if resolved && pop}
  <p class="no-project">No project open</p>
{/if}

<style>
  .no-project {
    display: grid;
    place-items: center;
    height: 100%;
    margin: 0;
    color: var(--text-muted);
  }
</style>
