<!--
  App top bar (design B: 52 px, on the canvas, no divider), left to right: Kinetra logo (mark
  centred over the folded rail; its slot is the sidebar's width, --nav-w, so the project switcher
  starts where the content does when the sidebar is labelled; while labelled the slot also holds
  the sidebar's fold button, ./SidebarFold.svelte, at its right edge) · project switcher (a pill) ·
  flexible space · the on-air chip (what is on air in Program, a link to Control:
  ./OnAirChip.svelte, a lazy chunk) · cloud backup's chip (only in builds with cloud backup and while the
  open project backs up or restores: a lazy chunk that also hosts the version history; `$cloud`) ·
  remote control's chip (only in builds with remote control and while
  it is on: a lazy chunk with its panel; `$remote`) · output server status · Pop out (this page
  in its own window, ./popout.ts) · theme toggle. Watches remote control (`remote`: the view and
  the cue list's position, which Control's cue strip reads) on every app page.

  Server status is a pill: a tally dot + text, never the program (on-air) colour:
    running      preview dot + mono URL (127.0.0.1:7770, or LAN 192.168.x.x:7770) + copy button
    starting     idle dot + "Starting…"
    port in use  warning dot + "Port 7770 is in use", linking to Preferences > Server
    other error  warning dot + "Server couldn't start", the backend message in a tooltip
    stopped      nothing
  Watches the server status store while mounted. No props.
-->
<script lang="ts">
  import Copy from "lucide-svelte/icons/copy";
  import SquareArrowOutUpRight from "lucide-svelte/icons/square-arrow-out-up-right";
  import { page } from "$app/state";
  import IconButton from "$lib/components/IconButton.svelte";
  import TallyDot from "$lib/components/TallyDot.svelte";
  import ThemeToggle from "$lib/components/ThemeToggle.svelte";
  import Tooltip from "$lib/components/Tooltip.svelte";
  import { copyUrl, hostPort, server } from "$lib/stores/output-server.svelte";
  import { preferencesLink } from "$lib/components/settings/open";
  import Logo from "./Logo.svelte";
  import SidebarFold from "./SidebarFold.svelte";
  import { uiState } from "$lib/stores/uiState.svelte";
  import { sidebarLabelled, sidebarWindow } from "./sidebar-state.svelte";
  import ProjectSwitcher from "./ProjectSwitcher.svelte";
  import { canPopOut, popOutPage } from "./popout";
  import { remote } from "$lib/components/remote/state.svelte";
  import { loadChip } from "$remote";
  import { loadTopBar } from "$cloud";

  $effect(() => server.watch());
  $effect(() => remote.watch());

  /** The on-air chip: a lazy chunk, so the shell doesn't carry the live mirror. */
  const loadOnAir = () => import("./OnAirChip.svelte");

  /** The sidebar shows names: its fold button sits here, beside the logo. */
  const labelled = $derived(sidebarLabelled(uiState.value, sidebarWindow.wide));
  const status = $derived(server.status);
  /** What "Copy output URL" copies: the LAN URL when there is one (it works everywhere). */
  const copyTarget = $derived(
    status?.state === "running" ? (status.lanUrl ?? status.url) : null,
  );
</script>

<header class="topbar">
  <span class="brand">
    <Logo />
    {#if labelled}<span class="fold"><SidebarFold labelled={true} /></span>{/if}
  </span>
  <ProjectSwitcher />
  <div class="right">
    {#await loadOnAir() then OnAir}<OnAir.default />{/await}
    {#if loadChip && remote.view?.on}
      {#await loadChip() then Chip}<Chip />{/await}
    {/if}
    {#if loadTopBar}
      {#await loadTopBar() then CloudPart}<CloudPart />{/await}
    {/if}
    <div class="status" class:chip={!!status && status.state !== "stopped"} role="status">
      {#if status?.state === "running"}
        <span class="state">
          <TallyDot state="preview" />
          {#if status.lanUrl}
            <span class="mono url" title="Also at {hostPort(status.url)}"
              >LAN {hostPort(status.lanUrl)}</span
            >
          {:else}
            <span class="mono url">{hostPort(status.url)}</span>
          {/if}
        </span>
        <IconButton
          label="Copy output URL"
          size="sm"
          onclick={() => copyTarget && copyUrl(copyTarget)}
        >
          <Copy size={14} />
        </IconButton>
      {:else if status?.state === "starting"}
        <span class="state muted"><TallyDot state="idle" />Starting…</span>
      {:else if status?.state === "error" && status.code === "portInUse"}
        <a class="state link vf" href="/settings#server" onclick={preferencesLink("server")}>
          <TallyDot state="warning" />Port {status.port} is in use
        </a>
      {:else if status?.state === "error"}
        <Tooltip text={status.message} placement="bottom" focusable>
          <span class="state"><TallyDot state="warning" />Server couldn't start</span>
        </Tooltip>
      {/if}
    </div>
    {#if canPopOut(page.url.pathname)}
      <IconButton label="Pop out this page" onclick={() => void popOutPage(page.url.pathname)}>
        <SquareArrowOutUpRight size={16} />
      </IconButton>
    {/if}
    <ThemeToggle />
  </div>
</header>

<style>
  .topbar {
    display: flex;
    align-items: center;
    gap: var(--s-3);
    min-width: 0;
    padding-right: var(--s-4);
    background: var(--bg);
  }
  /* The sidebar's width, so the project switcher lines up with the content. The logo's mark
     (16 px from the artwork's left edge, inside the logo's --s-1 padding) is centred over the
     folded rail's icons, and over the labelled rows' icons (--s-3 + --s-3 + 9 px in). */
  .brand {
    display: flex;
    flex: none;
    align-items: center;
    min-width: var(--nav-w);
    padding-left: calc(var(--rail-w) / 2 - 16px - var(--s-1));
  }
  :global(.shell[data-sidebar="open"]) .brand {
    padding-left: calc(var(--s-3) * 2 + 9px - 16px - var(--s-1));
  }
  @media (min-width: 1600px) {
    :global(.shell[data-sidebar="auto"]) .brand {
      padding-left: calc(var(--s-3) * 2 + 9px - 16px - var(--s-1));
    }
  }
  /* At the right edge of the sidebar's width, lined up with the labelled rows' right edge. The
     slot keeps exactly --nav-w, so the project switcher doesn't move. */
  .fold {
    display: flex;
    margin-left: auto;
    padding-right: var(--s-3);
  }
  .right {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--s-2);
    margin-left: auto;
  }
  /* Fixed height in every state, so the bar never shifts; the theme toggle stays put because the
     group is right-aligned. */
  .status {
    display: flex;
    align-items: center;
    gap: var(--s-1);
    height: var(--control-h);
  }
  .status.chip {
    padding: 0 var(--s-1) 0 var(--s-2);
    border-radius: var(--r-control);
    background: var(--surface-1);
  }
  .state {
    display: inline-flex;
    align-items: center;
    gap: var(--s-2);
    height: var(--control-h-sm);
    padding: 0 var(--s-1);
    border-radius: var(--r-control);
    color: var(--text);
    font-size: var(--fs-sm);
    white-space: nowrap;
  }
  .muted {
    color: var(--text-muted);
  }
  .url {
    font-size: var(--fs-sm);
  }
  .link {
    --vf-radius: var(--r-control);
    text-decoration: none;
  }
  .link:hover {
    text-decoration: underline;
  }
</style>
