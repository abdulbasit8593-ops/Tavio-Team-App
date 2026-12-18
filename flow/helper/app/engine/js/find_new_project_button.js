() => {
  // The "New project" control on the Flow home (Angular UI, 2026-09). Matched
  // by meaning, not markup: aria-label first, then visible text with any
  // mat-icon ligature stripped, then an "add" icon next to the words.
  const clean = (el) => {
    const c = el.cloneNode(true);
    c.querySelectorAll("mat-icon, i").forEach((n) => n.remove());
    return (c.innerText || c.textContent || "").replace(/\s+/g, " ").trim();
  };
  const cands = [...document.querySelectorAll('button, a, [role="button"]')];
  return (
    cands.find((e) => /new project/i.test(e.getAttribute("aria-label") || "")) ||
    cands.find((e) => /^new project$/i.test(clean(e))) ||
    cands.find((e) => /new project/i.test(clean(e))) ||
    cands.find((e) => [...e.querySelectorAll("mat-icon")].some((i) => /^(add|add_2)$/.test((i.textContent || "").trim()))
                      && /project/i.test(e.innerText || "")) ||
    null
  );
}
