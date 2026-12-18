async ({ mediaName, hint }) => {
  // Bring the tile holding `mediaName` into the DOM. Flow virtualises the grid,
  // so a tile that is far down simply does not exist until we scroll to it.
  // We search by MEDIA IDENTITY rather than row position: the CDK viewport
  // renders only a window of rows, so a positional index from an earlier scan
  // does not survive scrolling.
  // `mediaName`: a media id, a thumbnail token, or a list of both.
  // `hint`: where the media sits in the grid, 0 (top) .. 1 (bottom), from the
  // project's records (Flow lists the newest first). The grid jumps there and
  // looks around it before sweeping from the top (2026-10-29: a 4K waited up to
  // 12 minutes while the sweep went down screen by screen).
  // #include _scroller
  // #include _media_match
  const el = flowScroller();
  const cands = flowWanted(mediaName);
  const label = cands[0] || "?";
  const find = () => {
    if (!cands.length) return null;
    return [...document.querySelectorAll("flow-grid-tile-container")].find((t) => flowTileMatches(t, cands)) || null;
  };

  let hit = find();
  if (hit) {
    hit.scrollIntoView({ block: "center" });
    return { ok: true, msg: "already rendered", scrolled: 0 };
  }
  if (!el) return { ok: false, error: "No scrollable grid container found." };

  const start = el.scrollTop;
  if (typeof hint === "number" && hint > 0.02 && hint <= 1) {
    const near = Math.max(300, Math.round(el.clientHeight * 0.7));
    const base = Math.round(hint * Math.max(0, el.scrollHeight - el.clientHeight));
    // its place first, then one step below and above it, two steps... (6 each way)
    for (let k = 0; k <= 6; k++) {
      for (const dir of k ? [1, -1] : [0]) {
        el.scrollTop = Math.max(0, base + dir * k * near);
        el.dispatchEvent(new Event("scroll", { bubbles: true }));
        await new Promise((r) => setTimeout(r, 450));
        hit = find();
        if (hit) {
          hit.scrollIntoView({ block: "center" });
          await new Promise((r) => setTimeout(r, 250));
          return { ok: true, msg: "found near its place", scrolled: k, near: true };
        }
      }
    }
  }
  el.scrollTop = 0;
  el.dispatchEvent(new Event("scroll", { bubbles: true }));
  await new Promise((r) => setTimeout(r, 500));

  const step = Math.max(300, Math.round(el.clientHeight * 0.7));
  for (let i = 0; i < 400; i++) {
    hit = find();
    if (hit) {
      hit.scrollIntoView({ block: "center" });
      await new Promise((r) => setTimeout(r, 250));
      return { ok: true, msg: "found after " + i + " steps", scrolled: i };
    }
    const before = el.scrollTop;
    el.scrollTop = before + step;
    el.dispatchEvent(new Event("scroll", { bubbles: true }));
    await new Promise((r) => setTimeout(r, 450));
    if (el.scrollTop <= before + 1) {
      await new Promise((r) => setTimeout(r, 1100)); // maybe lazy-loading more
      el.scrollTop = el.scrollTop + 100;
      el.dispatchEvent(new Event("scroll", { bubbles: true }));
      await new Promise((r) => setTimeout(r, 400));
      if (el.scrollTop <= before + 1) break;
    }
  }

  hit = find();
  if (hit) {
    hit.scrollIntoView({ block: "center" });
    return { ok: true, msg: "found at bottom", scrolled: -1 };
  }
  el.scrollTop = start;
  return { ok: false, error: "Media " + label + " was not found anywhere in the grid." };
}
