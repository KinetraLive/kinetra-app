// Perf mode's hooks (kinetra-private docs/PERF_PASS_PLAN.md, phase 0). Empty unless the app runs
// with KINETRA_PERF=1: then `$lib/perf/trace` (lazy) fills them in, and the places below call
// them. Off, each call site costs one property check.
//
//   nav(to)       AppShell: a page switch began (the click)
//   navigated()   AppShell: the new page has rendered (afterNavigate, also when the shell mounts)
//   opening()     project store: the picker started opening a project
//   preview(el)   a live preview iframe was created (revealOnLoad)

export const perf: {
  nav?: (to: string) => void;
  navigated?: () => void;
  opening?: () => void;
  preview?: (el: HTMLIFrameElement) => void;
} = {};
