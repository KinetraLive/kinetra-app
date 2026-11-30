<!--
  A slot whose content is still loading (perf pass, perceived speed). It holds its place at once
  (no layout jump when the content arrives below a heading) and stays invisible for 200 ms, so a
  quick load never flashes anything. Only then does it show a quiet --surface-2 block: no spinner,
  no text, no motion. The one place this rule lives; pages don't invent their own delay.
-->
<script lang="ts">
  let { height = "160px", label = "Loading" }: { height?: string; label?: string } = $props();

  const DELAY_MS = 200;
  let shown = $state(false);
  $effect(() => {
    const t = setTimeout(() => (shown = true), DELAY_MS);
    return () => clearTimeout(t);
  });
</script>

<div class="pending" class:shown style:height role="status" aria-busy="true" aria-label={label}></div>

<style>
  .pending {
    border-radius: var(--r-panel);
  }
  .shown {
    background: var(--surface-2);
  }
</style>
