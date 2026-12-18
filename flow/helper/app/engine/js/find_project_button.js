({ projectId, which }) => {
  // The per-card edit / delete controls on the Angular Flow home. Matched by
  // aria-label or icon meaning, never by hashed class names.
  const link = document.querySelector('a[href*="/project/' + projectId + '"]');
  if (!link) return null;
  const card = link.closest("flow-project-card") || link.parentElement;
  if (!card) return null;
  const btns = [...card.querySelectorAll('button, [role="button"], [role="menuitem"]')];
  const aria = (b) => (b.getAttribute("aria-label") || "").toLowerCase();
  const icon = (b) => [...b.querySelectorAll("mat-icon")].map((i) => (i.textContent || "").trim());
  if (which === "delete") {
    return (
      btns.find((b) => /delete|trash|remove/.test(aria(b))) ||
      btns.find((b) => icon(b).some((i) => /^(delete|delete_outline|delete_forever)$/.test(i))) ||
      null
    );
  }
  return (
    btns.find((b) => /edit|rename/.test(aria(b))) ||
    btns.find((b) => icon(b).some((i) => /^(edit|drive_file_rename_outline|mode_edit)$/.test(i))) ||
    null
  );
}
