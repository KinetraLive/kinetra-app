<!--
  Dashboard community buttons: "Join our Discord" (the same invite as Preferences › About) and
  "Send feedback" (the public feedback board). Both open the browser.
-->
<script lang="ts">
  import MessagesSquare from "lucide-svelte/icons/messages-square";
  import MessageSquarePlus from "lucide-svelte/icons/message-square-plus";
  import Button from "$lib/components/Button.svelte";
  import { DISCORD, FEEDBACK } from "$lib/community";
  import { openInBrowser } from "$lib/components/license/open";
</script>

<div class="community" role="group" aria-label="Community">
  <Button size="sm" onclick={() => void openInBrowser(DISCORD)}>
    {#snippet icon()}<MessagesSquare size={14} />{/snippet}
    Join our Discord
  </Button>
  <Button size="sm" onclick={() => void openInBrowser(FEEDBACK)}>
    {#snippet icon()}<MessageSquarePlus size={14} />{/snippet}
    Send feedback
  </Button>
</div>

<style>
  .community {
    display: flex;
    flex-wrap: wrap;
    gap: var(--s-2);
  }
</style>
