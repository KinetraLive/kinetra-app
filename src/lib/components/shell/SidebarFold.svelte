<!--
  The sidebar's fold button (one component, two places): in the top bar beside the logo while the
  sidebar is labelled (./TopBar.svelte, at the right edge of the sidebar's width), and at the top of
  the folded icon rail, above Dashboard (./Sidebar.svelte), since the logo and the button don't fit
  side by side there. Same name, icon, aria-expanded and keys (Ctrl+B, `shell.pin`) in both.

  Props:
    labelled: boolean   the sidebar shows names (the button folds it), else it unfolds it
    tooltip?: IconButton's tooltip placement (the rail passes "none" and shows its own beside it)
    ...rest             passed to IconButton (pointer / focus handlers for the rail's tooltip)
-->
<script lang="ts">
  import PanelLeftClose from "lucide-svelte/icons/panel-left-close";
  import PanelLeftOpen from "lucide-svelte/icons/panel-left-open";
  import IconButton from "$lib/components/IconButton.svelte";
  import { keysFor } from "$lib/commands/bindings.svelte";
  import { ariaKeys } from "$lib/commands/keys";
  import { toggleSidebar } from "./nav";

  type Props = {
    labelled: boolean;
    tooltip?: "top" | "bottom" | "left" | "right" | "none";
    onclick?: () => void;
    [key: string]: unknown;
  };
  let { labelled, tooltip = "bottom", onclick, ...rest }: Props = $props();
</script>

<IconButton
  {...rest}
  label={labelled ? "Fold sidebar" : "Unfold sidebar"}
  pressedFill={false}
  {tooltip}
  data-idx="fold"
  aria-expanded={labelled}
  aria-keyshortcuts={keysFor("shell.pin").map(ariaKeys).join(" ") || undefined}
  onclick={() => {
    onclick?.();
    void toggleSidebar();
  }}
>
  {#if labelled}<PanelLeftClose size={16} />{:else}<PanelLeftOpen size={16} />{/if}
</IconButton>
