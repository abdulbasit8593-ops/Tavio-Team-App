({ resolution }) => {
  // Pick an entry from Flow's Download submenu, which offers e.g.
  //     "270p Animated GIF" | "720p Original size" | "1080p Upscaled"
  //     | "4K Upscaled - 50 credits"
  // Rules, in order:
  //   1. NEVER an option that costs credits, and never the animated GIF --
  //      spending the user's credits must be a deliberate choice, not a
  //      side effect of asking for a download.
  //   2. The requested resolution, if offered.
  //   3. The clip at its original size (what the user actually generated).
  //   4. Otherwise the first free option.
  const want = String(resolution || "").trim().toLowerCase();
  const nodes = [
    ...document.querySelectorAll('.cdk-overlay-pane [role="menuitem"], .cdk-overlay-pane button')
  ];
  const entries = nodes
    .map((el) => ({ el: el, text: (el.innerText || "").replace(/\s+/g, " ").trim().toLowerCase() }))
    .filter((e) => /\b(\d{3,4}p|4k|8k)\b/.test(e.text) || /original size|animated gif|upscaled/.test(e.text));

  // "Priced" means: a credit/coin/currency word in any of Flow's UI languages,
  // OR a trailing segment (after a separator) that carries a number which is
  // not itself a resolution -- e.g. "4K Upscaled - 50 credits".
  const PAID = /cr[e\u00e9]dits?|cr[e\u00e9]ditos?|kredit|coins?|\bpts\b|points?|[$\u20ac\u00a3\u00a5]/i;
  const priced = (t) => {
    if (PAID.test(t)) return true;
    const segs = t.split(/\s*[\u00b7\u2022|]\s*|\s[-\u2013\u2014]\s/);
    return segs.slice(1).some((sg) => /\d/.test(sg) && !/\b\d{3,4}p\b|\b[48]k\b/i.test(sg));
  };
  const free = entries.filter((e) => !priced(e.text) && !/animated gif|gif anim/.test(e.text));
  if (!free.length) return null;

  // Token match, no regex building: resolutions are plain words like "720p".
  const exact = want
    ? free.find((e) => e.text.split(/[^a-z0-9]+/).indexOf(want) !== -1)
    : null;
  const original = free.find((e) => /original size/.test(e.text));
  const chosen = exact || original || free[0];
  return chosen ? chosen.el : null;
}
