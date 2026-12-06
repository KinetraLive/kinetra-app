// The usage data texts, in one place with the consent revision they belong to (the core's
// `telemetry::REVISION`). A new text needs a new revision: people who said yes to an older one
// are asked again. English is shown; the Norwegian texts wait for the app's Norwegian table.

/** The consent text's revision (src-tauri core/telemetry.rs `REVISION`). */
export const REVISION = 1;

/** The privacy policy's section on usage data ("What we collect"). */
export const PRIVACY_URL = "https://kinetra.live/legal/privacy#app-usage-data";

export interface TelemetryTexts {
  title: string;
  body: string;
  share: string;
  dontShare: string;
  toggle: string;
  line: string;
  link: string;
}

export const TEXTS: Record<"en" | "nb", TelemetryTexts> = {
  en: {
    title: "Help improve Kinetra",
    body:
      "Share usage data, such as which features you use and whether the app ran into problems. " +
      "Never your templates, file names, text on your graphics, name or email. You can change " +
      "this anytime in Preferences › Privacy.",
    share: "Share usage data",
    dontShare: "Don't share",
    toggle: "Share usage data",
    line:
      "Which features you use and whether the app ran into problems. Never your templates, " +
      "file names, text on your graphics, name or email.",
    link: "What we collect",
  },
  nb: {
    title: "Hjelp oss å gjøre Kinetra bedre",
    body:
      "Del bruksdata, for eksempel hvilke funksjoner du bruker og om appen fikk problemer. " +
      "Aldri malene dine, filnavn, tekst i grafikken, navn eller e-post. Du kan endre dette " +
      "når som helst under Innstillinger › Personvern.",
    share: "Del bruksdata",
    dontShare: "Ikke del",
    toggle: "Del bruksdata",
    line:
      "Hvilke funksjoner du bruker og om appen fikk problemer. Aldri malene dine, filnavn, " +
      "tekst i grafikken, navn eller e-post.",
    link: "Hva vi samler inn",
  },
};

/** The texts shown today. */
export const texts: TelemetryTexts = TEXTS.en;
