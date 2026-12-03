// The template editor's preview bridge (`?edit=1` only; OBS / vMix pages never load it). The
// editor (another origin: the app) posts commands; only messages from the embedding window are
// read, and replies go back to it:
//   {t:"seek", state:"in"|"out", ms}  every layer's root shows `state` (set here, so an out never
//                                     removes the layer) and its CSS animations pause at `ms`
//                                     from the state change (a hold at L_in + ms is the editor's)
//   {t:"play"} / {t:"pause"}          the CSS animations run on from there / stop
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
// root's data-state or settles its animations, so the picture stays where the editor put it.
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
  const over = new Map<string, Animation[]>();
  const roots = () => [...app.layers.values()].map((l) => l.root as HTMLElement).filter(Boolean);
  const css = (r: Element) => r.getAnimations({ subtree: true }).filter((a) => a instanceof CSSAnimation) as CSSAnimation[];

  const seek = (m: Msg) => {
    for (const r of roots()) {
      // Finished animations aren't listed any more (an in with fill backwards, a settled
      // preview): flipping the state away and back starts them all again.
      r.dataset.state = "";
      r.getAnimations();
      r.dataset.state = m.state as string;
      for (const a of css(r)) {
        a.pause();
        a.currentTime = +(m.ms as number) || 0;
        if (playing) a.play();
      }
    }
    // Our own state flips aren't news.
    again?.takeRecords();
  };

  const handlers: Record<string, (m: Msg, reply: (r: Msg) => void) => void> = {
    seek: (m) => seek((last = m)),
    // The dock closed: each root back to the renderer's state, its animations shown settled.
    release: () => {
      last = null;
      playing = false;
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
    play: () => {
      playing = true;
      for (const r of roots()) for (const a of css(r)) a.play();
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
  again = new MutationObserver(() => last && seek(last));
  const watch = () => {
    for (const l of app.layers.values())
      if (!seen.has(l.shadow)) {
        seen.add(l.shadow);
        again.observe(l.shadow, { childList: true, subtree: true, attributeFilter: ["data-state"] });
        // The renderer settles a calm play-in with finish() (after fonts load), which fires
        // animationend: the seek goes back on (unless the chunk itself is playing).
        l.shadow.addEventListener("animationend", () => last && !playing && seek(last));
      }
  };
  new MutationObserver(() => (watch(), last && seek(last))).observe(document.body, { childList: true, subtree: true });
  watch();
  parent.postMessage({ t: "ready" }, "*");
}
