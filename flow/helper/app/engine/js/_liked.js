// Shared partial: is this tile marked as a favourite ("liked")?
//
// Angular rewrite (2026-09): there is no status strip. Every tile carries a
// Favorite BUTTON whose state is expressed two ways, both verified live:
//     not liked -> aria-label="Favorite",        icon FILL axis 0
//     liked     -> aria-label="Remove favorite", icon FILL axis 1
// The aria-label is the primary signal; the Material Symbols variable-font
// FILL axis corroborates it if Google ever relabels the button.
const flowTileLiked = (tile) => {
  if (!tile) return false;
  const btn = [...tile.querySelectorAll("button")].find((b) =>
    /favorit/i.test(b.getAttribute("aria-label") || "")
  );
  if (btn) {
    const label = (btn.getAttribute("aria-label") || "").toLowerCase();
    if (/^remove|unfavorit|favorited/.test(label)) return true;
    const ic = btn.querySelector("mat-icon");
    if (ic) {
      const fvs = getComputedStyle(ic).fontVariationSettings || "";
      if (/"FILL"\s*1/.test(fvs)) return true;
      if (ic.classList.contains("fill")) return true;
    }
    return false;
  }
  // Fallback for any future markup: a filled favourite glyph anywhere in the tile.
  return [...tile.querySelectorAll("mat-icon")].some(
    (i) =>
      (i.textContent || "").trim() === "favorite" &&
      (i.classList.contains("fill") ||
        /"FILL"\s*1/.test(getComputedStyle(i).fontVariationSettings || ""))
  );
};
