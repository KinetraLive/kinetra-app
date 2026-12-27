<!--
  @component
  The small tag next to an output's kind while that output type is not finished: "Beta" (NDI®) or
  "Experimental" (DeckLink).
-->
<script lang="ts">
  let { label }: { label: "Beta" | "Experimental" } = $props();
</script>

<span class="tag" title={label === "Beta" ? "In beta: try it before a show" : "Experimental: not tested with every card yet"}>{label}</span>

<style>
  .tag {
    padding: 0 var(--s-1);
    border-radius: var(--r-sm);
    background: var(--surface-3);
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-weight: 600;
    line-height: 18px;
  }
</style>
