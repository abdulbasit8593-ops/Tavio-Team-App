({ mediaName }) => {
  // #include _media_match
  // Return the "More options" BUTTON of the tile holding `mediaName` (a media
  // id, a thumbnail token, or a list of both), so the caller can click it with
  // a real Playwright mouse (Angular Material menus ignore a synthetic
  // el.click() from some triggers).
  const cands = flowWanted(mediaName);
  const tiles = [...document.querySelectorAll("flow-grid-tile-container")];
  const tile = tiles.find((t) => flowTileMatches(t, cands));
  if (!tile) return null;
  tile.scrollIntoView({ block: "center" });
  return (
    [...tile.querySelectorAll("button")].find((b) =>
      /more options/i.test(b.getAttribute("aria-label") || "")
    ) || null
  );
}
