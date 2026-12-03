// The name a pop-out window's header shows when the page knows better than its route: a Control
// part sets "<screen> · Layers" (PopHeader falls back to the page's section name).
export const popTitle = $state<{ text: string | null }>({ text: null });
