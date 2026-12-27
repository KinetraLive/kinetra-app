// The Dashboard's Getting started card: four steps that tick themselves. The first two come from
// the open project; the last two are recorded by the core the first time they happen on this
// computer (`Prefs.gettingStarted`). Each links to its part of the docs' first-graphic guide.

import type { GettingStartedPrefs, LiveScreenView, TemplateSummary } from "$lib/types";

const GUIDE = "https://docs.kinetra.live/getting-started/first-graphic-on-air/";

export interface StartStep {
  id: "template" | "screen" | "source" | "onAir";
  label: string;
  done: boolean;
  /** The docs section for it. */
  href: string;
}

export function startSteps(
  templates: readonly TemplateSummary[],
  screens: readonly LiveScreenView[],
  record: GettingStartedPrefs | undefined,
): StartStep[] {
  // A template layer (media layers carry `media`).
  const onScreen = screens.some((s) => s.layers.some((l) => !l.media));
  return [
    { id: "template", label: "Create a template", done: templates.length > 0, href: `${GUIDE}#2-create-a-lower-third` },
    {
      id: "screen",
      label: "Add it to a screen",
      done: onScreen,
      href: `${GUIDE}#3-create-a-screen-and-add-the-lower-third`,
    },
    {
      id: "source",
      label: "Add the screen's URL to OBS or vMix",
      done: !!record?.connected,
      href: `${GUIDE}#4-add-the-screen-to-obs-or-vmix`,
    },
    { id: "onAir", label: "Take your first graphic on air", done: !!record?.onAir, href: `${GUIDE}#5-take-it-to-air` },
  ];
}

/** The card shows until every step is done or it was hidden. */
export function showStart(steps: readonly StartStep[], record: GettingStartedPrefs | undefined): boolean {
  return !record?.hidden && steps.some((s) => !s.done);
}
