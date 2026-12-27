// The schedule's binding columns, apart from the runtime half of $lib/types (fonts, limits), so
// Control's binding labels don't load it. $lib/types re-exports SCHEDULE_COLUMNS.

/** Columns a schedule exposes to bindings; `countdown` is a timer state (bind it to a timer). */
export const SCHEDULE_COLUMNS: ReadonlyArray<{ key: string; label: string }> = [
  { key: "title", label: "Title" },
  { key: "subtitle", label: "Subtitle" },
  { key: "location", label: "Location" },
  { key: "start", label: "Start" },
  { key: "end", label: "End" },
  { key: "day", label: "Day" },
  { key: "new_start", label: "New start" },
  { key: "label", label: "Status label" },
  { key: "status", label: "Status" },
  { key: "countdown", label: "Countdown" },
];
