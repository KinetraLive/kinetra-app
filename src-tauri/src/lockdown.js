// Release builds: no browser right-click menu in Kinetra's windows (Back, Reload, Save as, Print,
// Inspect). Injected natively into every frame of every Kinetra window by lockdown.rs, so it
// also covers output windows and preview frames, and no page code can forget it.
// Kinetra's own menus still get the event. Text fields and selected text keep the system's edit
// menu (on Windows filtered to undo, redo, cut, copy, paste, select all; lockdown.rs).
(() => {
  const text = /^(text|search|url|email|tel|password|number)$/i;
  addEventListener(
    "contextmenu",
    (e) => {
      const t = e.target;
      if (t instanceof Element) {
        if (t instanceof HTMLTextAreaElement) return;
        if (t instanceof HTMLInputElement && text.test(t.type)) return;
        if (t.closest('[contenteditable]:not([contenteditable="false"])')) return;
        const s = getSelection();
        // Selected text in or around the clicked element.
        if (s && !s.isCollapsed && (t.contains(s.anchorNode) || s.containsNode(t, true))) return;
      }
      e.preventDefault();
    },
    true,
  );
})();
