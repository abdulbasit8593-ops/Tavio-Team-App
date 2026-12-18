() => {
  // Dismiss any open CDK overlay (settings panel, media picker, menus) so the
  // next interaction is not swallowed by a backdrop.
  let closed = 0;
  document.querySelectorAll(".cdk-overlay-backdrop").forEach((b) => { b.click(); closed++; });
  if (!closed) {
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  }
  return { ok: true, closed: closed };
}
