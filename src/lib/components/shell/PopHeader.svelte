<!--
  A pop-out window's header (in place of the top bar and sidebar; a lazy chunk of AppShell):
  the page's name on the left (a Control part's "<screen> · Layers", `popTitle`), Pop in on the
  right (the main window goes to this page, or to Control for a part, and this window closes,
  `pop_in`). The Automation off pill is AppShell's, as in the main window.
  Props:
    pathname: string   the page shown
-->
<script lang="ts">
  import SquareArrowDownLeft from "lucide-svelte/icons/square-arrow-down-left";
  import { toAppError } from "$lib/api";
  import { popIn } from "$lib/api/popouts";
  import Button from "$lib/components/Button.svelte";
  import { toasts } from "$lib/stores/toasts.svelte";
  import { pageTitle, popInRoute } from "./popout";
  import { popTitle } from "./pop-title.svelte";

  let { pathname }: { pathname: string } = $props();

  async function back() {
    try {
      await popIn(popInRoute(pathname));
    } catch (e) {
      toasts.push({ kind: "error", message: toAppError(e).message });
    }
  }
</script>

<header class="pop-header">
  <h1 class="title">{popTitle.text ?? pageTitle(pathname)}</h1>
  <Button size="sm" variant="ghost" onclick={() => void back()}>
    <SquareArrowDownLeft size={14} />Pop in
  </Button>
</header>

<style>
  .pop-header {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    min-width: 0;
    height: 100%;
    padding: 0 var(--s-2) 0 var(--s-4);
    border-bottom: 1px solid var(--line);
    background: var(--surface-1);
  }
  .title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    font-family: var(--font-heading);
    font-size: var(--fs-md);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
