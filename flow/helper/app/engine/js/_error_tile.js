// Shared partial: Flow's error tile on a failed output, read part by part.
//   <flow-error-tile> .error-title ("Failed") · .error-message-text (the
//   message) · .settings-message (optional note) · .disclaimer-message ("You
//   have not been charged for this generation.")
// Returns {failed, errorMessage, errorTitle, errorNote, errorDisclaimer}.
const flowTileError = (tile, isVisible) => {
  const txt = (el) => (el ? (el.innerText || el.textContent || "").replace(/\s+/g, " ").trim() || null : null);
  const out = { failed: false, errorMessage: null, errorTitle: null, errorNote: null, errorDisclaimer: null };
  const errTile = tile.querySelector("flow-error-tile");
  if (errTile && isVisible(errTile)) {
    out.failed = true;
    out.errorTitle = txt(errTile.querySelector(".error-title"));
    out.errorMessage = txt(errTile.querySelector(".error-message-text"));
    out.errorNote = txt(errTile.querySelector(".settings-message"));
    out.errorDisclaimer = txt(errTile.querySelector(".disclaimer-message"));
    if (!out.errorMessage) {
      const sub = txt(errTile.querySelector(".error-subtitle")) || "";
      out.errorMessage = sub.replace(out.errorNote || "", "").replace(out.errorDisclaimer || "", "").trim() || null;
    }
    return out;
  }
  const warn = [...tile.querySelectorAll("mat-icon")].find((i) => (i.textContent || "").trim() === "warning" && isVisible(i));
  if (warn) {
    out.failed = true;
    const box = warn.parentElement;
    const t = box ? (box.innerText || "").replace(/\s+/g, " ").trim() : "";
    out.errorMessage = t.replace(/^warning\s*/i, "").replace(/^Failed\s*/i, "").trim() || null;
  }
  return out;
};
