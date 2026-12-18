async (top) => {
  // #include _scroller
  const el = flowScroller();
  if (!el) return false;
  const max = Math.max(0, el.scrollHeight - el.clientHeight);
  const want = Math.max(0, Math.min(Math.round(top), max));
  el.scrollTop = want;
  // Let CDK's scroll listener run before the caller's next scan. NOT
  // requestAnimationFrame: Chrome pauses rAF entirely on a hidden tab, and the
  // generation tab is hidden whenever the scan tab is fronted -- a sweep step
  // would then hang while holding the engine lock.
  await new Promise((r) => setTimeout(r, 0));
  el.dispatchEvent(new Event("scroll", { bubbles: true }));
  return Math.abs(el.scrollTop - want) < 8 || el.scrollTop > 0;
}
