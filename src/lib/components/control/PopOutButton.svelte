<!--
  Pop out one of Control's parts for a screen in its own window (shell/popout.ts `popOutPanel`):
  in the headers of the layers panel, the cue strip and the sources strip, and on a screen tile
  (Monitor). Nothing inside a pop-out window (it already is one).
  Props:
    panel: PopPanel     monitor | cues | layers | sources
    screen: string      the screen's id
    name: string        the screen's name (the window's title)
-->
<script lang="ts">
  import SquareArrowOutUpRight from "lucide-svelte/icons/square-arrow-out-up-right";
  import IconButton from "$lib/components/IconButton.svelte";
  import { PANEL_NAMES, popOutPanel } from "$lib/components/shell/popout";
  import type { PopPanel } from "$lib/types";
  import { isPopout } from "$lib/window-kind";

  let { panel, screen, name }: { panel: PopPanel; screen: string; name: string } = $props();
  const shown = !isPopout();
</script>

{#if shown}
  <IconButton label="Pop out {PANEL_NAMES[panel].toLowerCase()} of {name}" size="sm" onclick={() => void popOutPanel(panel, screen, name)}>
    <SquareArrowOutUpRight size={14} />
  </IconButton>
{/if}
