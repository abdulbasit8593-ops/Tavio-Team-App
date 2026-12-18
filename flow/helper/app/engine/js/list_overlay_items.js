() => {
  // Visible texts of everything clickable in the open CDK overlay - used to
  // explain, in an error message, what the menu actually offered.
  return [...document.querySelectorAll(
    '.cdk-overlay-pane [role="menuitem"], .cdk-overlay-pane [role="menuitemradio"], .cdk-overlay-pane [role="radio"], ' +
    '.cdk-overlay-pane [role="option"], .cdk-overlay-pane mat-button-toggle, .cdk-overlay-pane button'
  )].map((e) => {
    const c = e.cloneNode(true);
    c.querySelectorAll("mat-icon").forEach((n) => n.remove());
    return (c.innerText || e.getAttribute("aria-label") || "").replace(/\s+/g, " ").trim();
  }).filter(Boolean);
}
