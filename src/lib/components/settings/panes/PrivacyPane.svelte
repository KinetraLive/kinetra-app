<!--
  Preferences › Privacy (lazy): "Share usage data" (opt-in, off until the user says yes; this
  computer only: a settings import never changes it, a reset turns it off). Turning it off
  deletes the install ID and anything not yet sent (the core does). "What we collect" opens the
  privacy policy's section on usage data. No props.
-->
<script lang="ts">
  import { on, toAppError } from "$lib/api";
  import { setTelemetry, telemetryView } from "$lib/api/telemetry";
  import SettingsRow from "$lib/components/SettingsRow.svelte";
  import SettingsSection from "$lib/components/SettingsSection.svelte";
  import Switch from "$lib/components/Switch.svelte";
  import { toasts } from "$lib/stores/toasts.svelte";
  import { PRIVACY_URL, texts } from "../../telemetry/texts";

  let sharing = $state(false);
  let loaded = $state(false);

  $effect(() => {
    telemetryView().then(
      (v) => {
        sharing = v.sharing;
        loaded = true;
      },
      () => void (loaded = true),
    );
    return on("telemetry-changed", (v) => void (sharing = v.sharing));
  });

  async function change(on: boolean) {
    try {
      sharing = (await setTelemetry(on)).sharing;
    } catch (e) {
      sharing = !on;
      toasts.push({ kind: "error", message: `Couldn't change usage data: ${toAppError(e).message}` });
    }
  }

  async function openPolicy(e: MouseEvent) {
    e.preventDefault();
    const { openUrl } = await import("@tauri-apps/plugin-opener");
    await openUrl(PRIVACY_URL).catch(() => {});
  }
</script>

<SettingsSection title="Privacy">
  <SettingsRow label={texts.toggle} for="pref-usage-data">
    <Switch id="pref-usage-data" label={texts.toggle} hideLabel checked={sharing} disabled={!loaded} onchange={change} />
  </SettingsRow>
  <p class="line">
    {texts.line}
    <a href={PRIVACY_URL} onclick={openPolicy}>{texts.link}</a>
  </p>
</SettingsSection>

<style>
  .line {
    margin: 0;
    padding: 0 0 var(--s-3);
    color: var(--text-muted);
    line-height: 1.5;
    max-width: 72ch;
  }
  .line a {
    color: var(--accent-text);
  }
</style>
