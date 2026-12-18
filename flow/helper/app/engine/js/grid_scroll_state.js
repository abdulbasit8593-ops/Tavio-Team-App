() => {
  // #include _scroller
  const el = flowScroller();
  if (!el) return { found: false };
  return {
    found: true,
    scrollTop: Math.round(el.scrollTop),
    clientHeight: el.clientHeight,
    scrollHeight: el.scrollHeight,
    atBottom: el.scrollTop + el.clientHeight >= el.scrollHeight - 4,
    scrollable: flowScrolls(el),
    scroller: el.tagName.toLowerCase() + (el.classList.length ? "." + el.classList[0] : "")
  };
}
