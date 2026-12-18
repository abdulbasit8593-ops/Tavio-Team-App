({ mediaNames }) => {
  // The "Download batch" button of the batch-view row that holds any of these
  // media ids (Flow's toolbar above the prompt: download · trash). Returned as
  // an element so the caller clicks it with a real Playwright mouse.
  const ids = (mediaNames || []).map((m) => String(m).toLowerCase());
  const tiles = [...document.querySelectorAll("flow-grid-tile-container")];
  const tile = tiles.find((t) => {
    const img = t.querySelector("flow-image-tile img.image") || t.querySelector("flow-video-tile img.thumbnail") || t.querySelector("img");
    const vid = t.querySelector("video");
    const hay = [
      img ? (img.getAttribute("data-media-id") || "") : "",
      img ? (img.currentSrc || img.getAttribute("src") || "") : "",
      vid ? (vid.currentSrc || vid.getAttribute("src") || "") : "",
    ].join(" ").toLowerCase();
    return ids.some((id) => hay.indexOf(id) !== -1);
  });
  if (!tile) return null;
  const row = tile.closest(".batch-container");
  if (!row) return null;
  row.scrollIntoView({ block: "center" });
  return (
    [...row.querySelectorAll("button")].find((b) => /download batch/i.test(b.getAttribute("aria-label") || "")) ||
    [...row.querySelectorAll("button")].find((b) => /^download\b/i.test(b.getAttribute("aria-label") || "")) ||
    null
  );
}
