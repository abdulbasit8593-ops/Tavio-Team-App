() => {
  // A toast / snackbar / alert Flow is showing right now: its text, or null.
  // Flow uses Material snack bars for refusals ("You've reached your usage
  // limit...", "Flow is experiencing high demand...") and progress notices.
  const sel = "mat-snack-bar-container, .mat-mdc-snack-bar-container, simple-snack-bar, " +
              ".cdk-overlay-pane [role=alert], .cdk-overlay-pane [role=status], flow-toast, [role=alert]";
  const visible = (el) => {
    const r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) return false;
    const cs = getComputedStyle(el);
    return cs.visibility !== "hidden" && cs.display !== "none" && parseFloat(cs.opacity || "1") > 0.05;
  };
  const texts = [];
  for (const el of document.querySelectorAll(sel)) {
    if (!visible(el)) continue;
    const clone = el.cloneNode(true);
    clone.querySelectorAll("button, mat-icon").forEach((n) => n.remove());
    const t = (clone.innerText || "").replace(/\s+/g, " ").trim();
    if (t && !texts.includes(t)) texts.push(t);
  }
  return texts.length ? texts.join(" | ") : null;
}
