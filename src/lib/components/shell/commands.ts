// The shell's commands (palette, navigation, theme, sidebar pin, the Automation switch, Remote
// control on / off, Apply
// style…) as a factory: AppShell registers them with real actions, and Preferences > Keyboard
// shortcuts (another window, without the shell) lists inert copies from the same factory, so
// titles, ids and default keys can't drift.

import type { Command } from "$lib/commands/registry.svelte";
import { applyStyleCommand } from "$lib/components/styles/command.svelte";
import { theme } from "$lib/stores/theme.svelte";
import { navCommands, toggleSidebar } from "./nav";
import { canPopOut, popOutPage } from "./popout";

export interface ShellActions {
  openPalette: () => void;
  go: (href: string) => void;
  toggleAutomation: () => void;
  automationOff: () => boolean;
  /** Absent in builds without remote control: no command then. */
  toggleRemote?: () => void;
  remoteOn: () => boolean;
  /** The open project's cloud version history (absent: no command). */
  openHistory?: () => void;
  /** Cloud backup has a history for the open project. */
  historyReady?: () => boolean;
}

export function shellCommands(a: ShellActions): Command[] {
  return [
    {
      id: "palette.open",
      title: "Show all commands",
      section: "settings",
      defaultKeys: ["Ctrl+K", "Ctrl+P", "Ctrl+Shift+P"],
      whileTyping: true,
      noRecent: true,
      run: a.openPalette,
    },
    ...navCommands(a.go),
    {
      id: "view.popOut",
      title: "Pop out this page",
      section: "goto",
      keywords: ["window", "pop out", "detach", "second screen"],
      when: (ctx) => ctx.project && canPopOut(location.pathname),
      run: () => void popOutPage(location.pathname),
    },
    { id: "shell.theme", title: "Toggle light / dark theme", section: "settings", scope: "setting", run: () => theme.toggle() },
    {
      id: "shell.pin",
      title: "Fold or unfold the sidebar",
      keywords: ["pin", "collapse", "expand", "sidebar"],
      section: "settings",
      scope: "setting",
      defaultKeys: ["Ctrl+B"],
      notWhileTyping: true,
      run: toggleSidebar,
    },
    {
      id: "shell.automation",
      get title() {
        return a.automationOff() ? "Turn automation on" : "Turn automation off";
      },
      keywords: ["automation on", "automation off", "triggers"],
      section: "settings",
      run: a.toggleAutomation,
    },
    ...(a.toggleRemote
      ? [
          {
            id: "shell.remote",
            get title() {
              return a.remoteOn() ? "Remote control off" : "Remote control on";
            },
            keywords: ["remote", "crew", "browser"],
            section: "settings" as const,
            run: a.toggleRemote,
          },
        ]
      : []),
    ...(a.openHistory
      ? [
          {
            id: "cloud.history",
            title: "Version history",
            keywords: ["cloud", "backup", "versions", "history"],
            section: "goto" as const,
            when: () => a.historyReady?.() ?? false,
            run: a.openHistory,
          },
        ]
      : []),
    applyStyleCommand,
  ];
}
