// Shared partial: resolve the element that ACTUALLY scrolls Flow's grid.
//
// Flow (Angular rewrite, 2026-09) runs the CDK virtual scroller in its
// "scrollable parent" mode: <cdk-virtual-scroll-viewport> is overflow:visible
// and fully expanded, so clientHeight === scrollHeight. Setting ITS scrollTop
// is silently ignored, and a `top + clientHeight >= scrollHeight` bottom-check
// against it is TRUE on the very first step -- which is why sweeps used to scan
// only the first screenful and then report "complete".
//
// The element CDK actually scrolls is the ancestor it marks .cdk-virtual-scrollable
// (on Flow: div.cdk-virtual-scrollable.page-container).
const flowScrolls = (e) => {
  if (!e) return false;
  if (e === document.scrollingElement || e === document.documentElement || e === document.body) {
    return e.scrollHeight > e.clientHeight + 4;
  }
  const oy = getComputedStyle(e).overflowY;
  return e.scrollHeight > e.clientHeight + 4 && /auto|scroll|overlay/.test(oy);
};

const flowScroller = () => {
  // 1. What CDK itself marks as the scrolling container.
  const marked = [...document.querySelectorAll(".cdk-virtual-scrollable")].filter(flowScrolls);
  if (marked.length) return marked.sort((a, b) => b.scrollHeight - a.scrollHeight)[0];

  // 2. A viewport in classic mode scrolls itself.
  const vp = document.querySelector("cdk-virtual-scroll-viewport");
  if (flowScrolls(vp)) return vp;

  // 3. Otherwise the nearest scrollable ancestor of the viewport.
  if (vp) {
    for (let p = vp.parentElement; p; p = p.parentElement) if (flowScrolls(p)) return p;
  }

  // 4. Last resorts, so a UI tweak cannot fully blind us.
  const cands = [...document.querySelectorAll("div, main, section")].filter(
    (d) => flowScrolls(d) && d.clientHeight > 200
  );
  if (cands.length) return cands.sort((a, b) => b.clientHeight - a.clientHeight)[0];

  const se = document.scrollingElement || document.documentElement;
  if (flowScrolls(se)) return se;

  // 5. Nothing overflows: a small project fits on one screen. Return the grid's
  //    container anyway so callers read it once and see atBottom at once,
  //    instead of concluding there is no grid at all.
  return marked[0] || vp || document.querySelector("main") || se;
};
