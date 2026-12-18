(targetMode) => {
  // Return the ELEMENT that opens the media picker for a slot. The caller
  // clicks it with a real Playwright mouse: Angular Material overlays are
  // opened on genuine pointer events, and a synthetic el.click() is silently
  // ignored by some of these triggers.
  //
  //   video + frames      -> flow-ingredient-bar "Start" / "End" buttons
  //   ingredients / image -> flow-add-menu "+" button
  const mode = String(targetMode || "add").toLowerCase();
  const box = document.querySelector("flow-prompt-box") || document.body;
  const byText = (want) =>
    [...box.querySelectorAll("button")].find(
      (b) => (b.innerText || "").replace(/\s+/g, " ").trim().toLowerCase() === want
    );

  if (mode === "start" || mode === "end") {
    return byText(mode) || box.querySelector("flow-add-menu button") || null;
  }
  return (
    box.querySelector("flow-add-menu button.add-menu-trigger") ||
    box.querySelector("flow-add-menu button") ||
    box.querySelector('button[aria-label*="Add ingredient" i]') ||
    byText("start") ||
    null
  );
}
