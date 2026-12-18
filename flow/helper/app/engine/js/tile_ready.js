(cands) => {
  // Has the grid tile of this media drawn its picture yet? A tile scrolled
  // into view a moment ago is a grey placeholder, and its menu is not complete.
  // #include _media_match
  const want = flowWanted(cands);
  const tile = [...document.querySelectorAll("flow-grid-tile-container")].find((t) => flowTileMatches(t, want));
  if (!tile) return false;
  const img = tile.querySelector("img");
  return !img || (img.complete && img.naturalWidth > 0);
}
