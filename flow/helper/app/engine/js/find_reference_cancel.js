(index) => {
  // The remove control of the Nth attached reference chip. On the Angular UI
  // each chip is a button holding a .hover-icon-overlay whose mat-icon is
  // "cancel"; the overlay only reacts to a real pointer, so the caller clicks
  // the returned element through Playwright.
  const box = document.querySelector("flow-prompt-box") || document.body;
  // one flow-image-ingredient-chip per attached image (wrapped in a
  // flow-ingredient-chip in image / ingredients mode) - same order as scan_references
  const chips = [...box.querySelectorAll("flow-image-ingredient-chip")];
  const chip = chips[index || 0];
  if (!chip) return null;
  const overlay = chip.querySelector(".hover-icon-overlay");
  if (overlay) {
    const icon = overlay.querySelector("mat-icon");
    if (icon && (icon.textContent || "").trim() === "cancel") return overlay;
    return overlay;
  }
  return chip.querySelector("button") || chip;
}
