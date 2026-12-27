// The template editor's preview bridge (`?edit=1` only; OBS / vMix pages never load it). The
// editor (another origin: the app) posts commands; only messages from the embedding window are
// read, and replies go back to it:
//   {t:"seek", state:"in"|"out", ms}  every layer's root shows `state` (set here, so an out never
//                                     removes the layer) and its CSS animations pause at `ms`
//                                     from the state change (a hold at L_in + ms is the editor's)
//   {t:"play", rate?} / {t:"pause"}   the CSS animations run on from there at `rate` (the preview
//                                     speed; the compositor plays them, so the editor doesn't seek
//                                     every frame) / stop
//   {t:"hide", names}                 the named elements are hidden (visibility) until the next
//                                     hide or release: the editor's eye per element, preview only
//   {t:"release"}                     back to the renderer: its state, animations settled
//   {t:"report", id?}                 → {t:"report", id, els, anims}: every [data-anim] element's
//                                     box (viewport px) and layout size (design px: what % is
//                                     of), and the hand-written animations (not km-*), for
//                                     locked bars, with each keyframe's resolved transform /
//                                     opacity (Take over copies them into the timeline)
//   {t:"pick", x, y, id?}             → {t:"pick", id, path, name}: the element under the point
//                                     as child indices from the root (a data-each run of rows
//                                     counts once, like the source HTML)
//   {t:"override", name, props|null}  a paused script animation holding `props` on the named
//                                     elements (a drag in the preview until its one compile);
//                                     null drops it
// The last seek is applied again whenever a layer recompiles (a draft), the renderer sets a
// root's data-state or settles its animations, so the picture stays where the editor put it
// (while playing: where the running clock is now).
// Space and M in the preview (it has focus after a click there) go to the editor: {t:"key", key}.
import type { App } from "./app";

type Msg = { t: string; [k: string]: unknown };

/** A run of data-each clones is one element in the source. */
export function path(el: Element | null, root: Element): number[] | null {
  const out: number[] = [];
  for (; el && el != root; el = el.parentElement) {
    let i = 0;
    let run = el.getAttribute("data-each") || "";
    for (let s = el.previousElementSibling; s; s = s.previousElementSibling) {
      const e = s.getAttribute("data-each") || "";
      if (e && e == run) continue;
      run = e;
      i++;
    }
    out.unshift(i);
  }
  return el ? out : null;
}

export function edit(app: App) {
  let last: Msg | null = null;
  let again: MutationObserver | undefined;
  let playing = false;
  let rate = 1;
  /** While playing: when it started (performance.now()) and from which ms. */
  let t0 = 0;
  let from = 0;
  const over = new Map<string, Animation[]>();
  /** How many CSS animations a root had after its last state flip (see seek). */
  const counts = new WeakMap<Element, number>();
  /** The eye: one sheet adopted by every layer's shadow root (it survives recompiles). */
  const hidden = typeof CSSStyleSheet == "function" && "replaceSync" in CSSStyleSheet.prototype ? new CSSStyleSheet() : null;
  const roots = () => [...app.layers.values()].map((l) => l.root as HTMLElement).filter(Boolean);
  const css = (r: Element) => r.getAnimations({ subtree: true }).filter((a) => a instanceof CSSAnimation) as CSSAnimation[];

  const seek = (m: Msg) => {
    for (const r of roots()) {
      // Finished animations aren't listed any more (an in with fill backwards, a settled
      // preview): flipping the state away and back starts them all again. A flip restarts every
      // animation (style work each time), so a scrub flips only when the state changes or an
      // animation went missing since the last flip.
      let list = css(r);
      if (r.dataset.state != m.state || list.length != counts.get(r)) {
        r.dataset.state = "";
        r.getAnimations();
        r.dataset.state = m.state as string;
        list = css(r);
        counts.set(r, list.length);
      }
      for (const a of list) {
        a.pause();
        a.currentTime = +(m.ms as number) || 0;
        if (playing) {
          a.playbackRate = rate;
          a.play();
        }
      }
    }
    // Our own state flips aren't news.
    again?.takeRecords();
  };
  /** The last seek, moved on by the running clock while playing. */
  const now = (): Msg | null => (last && playing ? { ...last, ms: from + (performance.now() - t0) * rate } : last);

  const handlers: Record<string, (m: Msg, reply: (r: Msg) => void) => void> = {
    seek: (m) => seek((last = m)),
    // The dock closed: each root back to the renderer's state, its animations shown settled.
    release: () => {
      last = null;
      playing = false;
      hidden?.replaceSync("");
      for (const l of app.layers.values()) {
        const r = l.root as HTMLElement | null;
        if (!r) continue;
        r.dataset.state = l.state || "in";
        for (const a of css(r)) {
          a.play();
          if (a.effect?.getComputedTiming().iterations !== Infinity) a.finish();
        }
      }
    },
    play: (m) => {
      playing = true;
      rate = +(m.rate as number) > 0 ? +(m.rate as number) : 1;
      t0 = performance.now();
      from = +(last?.ms as number) || 0;
      for (const r of roots())
        for (const a of css(r)) {
          a.playbackRate = rate;
          a.play();
        }
    },
    hide: (m) => {
      const names = (Array.isArray(m.names) ? m.names : []).filter((n): n is string => typeof n == "string" && !!n);
      hidden?.replaceSync(names.length ? names.map((n) => `[data-anim="${CSS.escape(n)}"]`).join(",") + "{visibility:hidden!important}" : "");
    },
    pause: () => {
      playing = false;
      for (const r of roots()) for (const a of css(r)) a.pause();
    },
    report: (m, reply) => {
      const els: unknown[] = [];
      const anims: unknown[] = [];
      for (const r of roots()) {
        for (const el of [r, ...r.querySelectorAll("[data-anim]")] as HTMLElement[]) {
          const name = el.getAttribute("data-anim");
          if (!name) continue;
          const b = el.getBoundingClientRect();
          els.push({ name, x: b.x, y: b.y, w: b.width, h: b.height, bw: el.offsetWidth, bh: el.offsetHeight });
        }
        for (const a of css(r)) {
          if (a.animationName.startsWith("km-")) continue;
          const fx = a.effect as KeyframeEffect;
          const t = fx.getTiming();
          const el = fx.target as HTMLElement | null;
          anims.push({
            name: a.animationName,
            el: el?.getAttribute("data-anim") || null,
            path: el ? path(el, r) : null,
            delay: t.delay,
            duration: t.duration,
            iterations: t.iterations,
            dir: t.direction,
            w: el?.offsetWidth,
            h: el?.offsetHeight,
            org: el && getComputedStyle(el).transformOrigin,
            // Each keyframe resolved in the element (var(), calc(), %): a probe animation holds it.
            kf:
              el &&
              !fx.pseudoElement &&
              fx.getKeyframes().map((k) => {
                const f: Keyframe = {};
                if (k.transform) f.transform = k.transform;
                if (k.opacity != null) f.opacity = k.opacity;
                const p = el.animate([f, f], { duration: 1, fill: "both" });
                const cs = getComputedStyle(el);
                const o = { o: k.computedOffset, e: k.easing, tf: k.transform ? cs.transform : null, op: k.opacity != null ? +cs.opacity : null };
                p.cancel();
                return o;
              }),
          });
        }
      }
      reply({ t: "report", id: m.id, els, anims });
    },
    pick: (m, reply) => {
      const found: Msg = { t: "pick", id: m.id, path: null, name: null };
      for (const l of app.layers.values()) {
        const el = l.root && l.shadow.elementFromPoint(m.x as number, m.y as number);
        const p = el && path(el, l.root!);
        if (p) (found.path = p), (found.name = el.closest("[data-anim]")?.getAttribute("data-anim") || null);
      }
      reply(found);
    },
    override: (m) => {
      const name = m.name as string;
      for (const a of over.get(name) || []) a.cancel();
      over.delete(name);
      if (!m.props) return;
      const list: Animation[] = [];
      for (const r of roots())
        for (const el of [r, ...r.querySelectorAll("[data-anim]")])
          if (el.getAttribute("data-anim") == name) {
            const a = el.animate([m.props as Keyframe, m.props as Keyframe], { duration: 1e3, fill: "both" });
            a.pause();
            list.push(a);
          }
      over.set(name, list);
    },
  };

  addEventListener("message", (e) => {
    if (e.source !== parent || parent === window) return;
    const m = e.data as Msg;
    const h = m && typeof m == "object" ? handlers[m.t] : undefined;
    if (h) h(m, (r) => parent.postMessage(r, e.origin == "null" ? "*" : e.origin));
  });

  // Layers come and recompile (drafts); the renderer sets data-state on its own schedule (after
  // fonts load, settling): every such change gets the last seek again.
  const seen = new WeakSet<ShadowRoot>();
  again = new MutationObserver(() => last && seek(now()!));
  const watch = () => {
    for (const l of app.layers.values())
      if (!seen.has(l.shadow)) {
        seen.add(l.shadow);
        const sheets = l.shadow.adoptedStyleSheets as CSSStyleSheet[] | undefined;
        if (hidden && sheets) l.shadow.adoptedStyleSheets = [...sheets, hidden];
        again.observe(l.shadow, { childList: true, subtree: true, attributeFilter: ["data-state"] });
        // The renderer settles a calm play-in with finish() (after fonts load), which fires
        // animationend: the seek goes back on (unless the chunk itself is playing).
        l.shadow.addEventListener("animationend", () => last && !playing && seek(last));
      }
  };
  new MutationObserver(() => (watch(), last && seek(now()!))).observe(document.body, { childList: true, subtree: true });
  // Space plays / pauses and M adds a marker in the editor even while the preview has focus.
  addEventListener("keydown", (e) => {
    const key = e.key == " " ? " " : e.key.toLowerCase() == "m" ? "m" : "";
    if (key && !e.repeat && !e.ctrlKey && !e.altKey && !e.metaKey) {
      e.preventDefault();
      parent.postMessage({ t: "key", key }, "*");
    }
  });
  watch();
  parent.postMessage({ t: "ready" }, "*");
}
