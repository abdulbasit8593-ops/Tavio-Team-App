() => {
  // The confirmation dialog's destructive button. Angular Material renders
  // <mat-dialog-container role="dialog"> inside a .cdk-overlay-pane.
  const dialog =
    document.querySelector("mat-dialog-container") ||
    document.querySelector('.cdk-overlay-pane [role="dialog"]') ||
    document.querySelector('[role="dialog"]');
  if (!dialog) return null;
  const btns = [...dialog.querySelectorAll("button")];
  const text = (b) => {
    const c = b.cloneNode(true);
    c.querySelectorAll("mat-icon").forEach((n) => n.remove());
    return (c.innerText || "").replace(/\s+/g, " ").trim().toLowerCase();
  };
  return (
    btns.find((b) => /^(delete|delete project|move to trash|remove)$/.test(text(b))) ||
    btns.find((b) => /delete|trash|remove/.test(text(b)) && !/cancel|keep|back/.test(text(b))) ||
    null
  );
}
