({ mediaName }) => {
  // #include _media_match
  // The flow-grid-tile-container holding a media item (`mediaName`: its id, a
  // thumbnail token, or a list of both), or null if it is not rendered now.
  const cands = flowWanted(mediaName);
  if (!cands.length) return null;
  return [...document.querySelectorAll("flow-grid-tile-container")].find((t) => flowTileMatches(t, cands)) || null;
}
