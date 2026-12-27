<!--
  What a page shows when it failed to draw. SvelteKit 3 replaces a page that throws while it renders
  with the nearest +error.svelte (src/routes/(app)/+error.svelte inside the shell, so the sidebar
  and top bar stay; src/routes/+error.svelte for the picker, Preferences and pop-outs). Output
  pages are a separate renderer, so graphics on air are never affected.
-->
<script lang="ts">
  import EmptyState from "$lib/components/EmptyState.svelte";
  import Button from "$lib/components/Button.svelte";
  import { t } from "$lib/i18n";
</script>

<div class="page-error" role="alert">
  <EmptyState title={t("This page ran into a problem")} description={t("Graphics on air keep running.")}>
    {#snippet actions()}
      <Button variant="primary" onclick={() => location.reload()}>{t("Reload page")}</Button>
    {/snippet}
  </EmptyState>
</div>

<style>
  .page-error {
    display: grid;
    place-items: center;
    min-height: 100%;
    flex: 1;
    padding: var(--s-4);
  }
</style>
