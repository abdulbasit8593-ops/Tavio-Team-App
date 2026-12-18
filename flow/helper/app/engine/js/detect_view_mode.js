() => {
  // Which view the project grid is in. The Angular rewrite renders batches as
  // .batch-container (each with its own prompt + metadata block); a flat grid
  // has tiles without batch wrappers.
  const viewport =
    document.querySelector("cdk-virtual-scroll-viewport.tiles-container") ||
    document.querySelector("cdk-virtual-scroll-viewport");
  if (!viewport) return { mode: "no-list", batches: 0, tiles: 0 };
  const batches = viewport.querySelectorAll(".batch-container").length;
  const tiles = viewport.querySelectorAll("flow-grid-tile-container").length;
  if (batches > 0) return { mode: "batch", batches: batches, tiles: tiles };
  if (tiles > 0) return { mode: "grid", batches: 0, tiles: tiles };
  return { mode: "no-list", batches: 0, tiles: 0 };
}
