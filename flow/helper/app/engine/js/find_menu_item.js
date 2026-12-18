({ label }) => {
  // Return the element for a menu entry in the open CDK overlay, matched on its
  // visible text. Menu entries render as "<icon glyph> <Label>" (the leading
  // word is the Material Symbols ligature), so the icon text is stripped first.
  const want = String(label || "").trim().toLowerCase();
  const nodes = [
    ...document.querySelectorAll(
      '.cdk-overlay-pane [role="menuitem"], .cdk-overlay-pane [role="menuitemradio"], .cdk-overlay-pane [role="radio"], ' +
      '.cdk-overlay-pane [role="option"], .cdk-overlay-pane mat-button-toggle, .cdk-overlay-pane button'
    )
  ];
  const textOf = (el) => {
    const clone = el.cloneNode(true);
    clone.querySelectorAll("mat-icon").forEach((n) => n.remove());
    return (clone.innerText || "").replace(/\s+/g, " ").trim().toLowerCase();
  };
  return (
    nodes.find((n) => textOf(n) === want) ||
    nodes.find((n) => textOf(n).startsWith(want)) ||
    nodes.find((n) => textOf(n).indexOf(want) !== -1) ||
    null
  );
}
