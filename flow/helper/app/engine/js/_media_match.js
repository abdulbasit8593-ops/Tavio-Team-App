// Shared partial: does a tile (or an image) belong to one media item?
// `want` is a media id, a thumbnail token, or a list of them (a media id plus
// every token Flow signed for it - each page load signs new ones). A tile
// matches when one of its <img>/<video>/<source> elements carries a candidate:
// data-media-id equal to it, or a src containing it (signed image URLs contain
// the media id, grid thumbnails and hover previews contain a token). A video
// tile that is showing its hover preview has no <img> at all, only <video>.
const flowWanted = (want) => (Array.isArray(want) ? want : [want]).filter(Boolean).map(String);
const flowImgMatches = (el, cands) => {
  if (!el || !cands.length) return false;
  const id = el.getAttribute("data-media-id");
  const src = (el.getAttribute("src") || "") + " " + (el.currentSrc || "");
  return cands.some((c) => id === c || src.indexOf(c) !== -1);
};
const flowTileMatches = (tile, cands) =>
  !!tile && [...tile.querySelectorAll("img, video, source")].some((el) => flowImgMatches(el, cands));
