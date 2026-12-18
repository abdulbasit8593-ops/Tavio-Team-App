() => {
  // Scan the Flow projects home (flow.google.com) on the Angular UI
  // (rewrite of 2026-09):
  //
  //   flow-project-card
  //     a.project-thumbnail-container[aria-label="Open project"][href="/project/<id>"]
  //       img                                   <- thumbnail (lazy; may be absent)
  //     .project-card-footer
  //       .project-title-label   "Sep 04 - 23:54" + <button aria-label="Edit project title">
  //       button[aria-label="Delete project"]
  const cards = [...document.querySelectorAll("flow-project-card")];
  if (!cards.length) {
    // Not on the home, or the list has not rendered yet.
    const anyLink = document.querySelector('a[href*="/project/"]');
    if (!anyLink) return { ok: false, gridMissing: true, error: "Projects list not visible (no flow-project-card)." };
  }

  const assetToken = (src) => {
    if (!src) return null;
    const m = src.match(/\/asb\/([A-Za-z0-9_\-]+)/);
    return m ? m[1] : null;
  };

  const seen = new Set();
  const projects = [];

  const push = (link, scope) => {
    const href = link.getAttribute("href") || "";
    const m = href.match(/\/project\/([a-zA-Z0-9-]+)/);
    if (!m) return;
    const projectId = m[1];
    if (seen.has(projectId)) return;
    seen.add(projectId);

    // Title: the footer label, with the inline edit button's text removed.
    let name = null;
    const labelEl = scope.querySelector(".project-title-label");
    if (labelEl) {
      const clone = labelEl.cloneNode(true);
      clone.querySelectorAll("button, mat-icon").forEach((n) => n.remove());
      name = (clone.textContent || "").replace(/\s+/g, " ").trim() || null;
    }

    const img = scope.querySelector("img");
    const src = img ? (img.currentSrc || img.getAttribute("src")) : null;

    projects.push({
      projectId: projectId,
      name: name,
      isNamed: true,          // refined server-side against the date pattern
      url: location.origin + (href.startsWith("/") ? href : "/" + href),
      thumbnail: assetToken(src),
      thumbnailSrc: src || null,
      hasThumbnail: !!src
    });
  };

  if (cards.length) {
    cards.forEach((card) => {
      const link = card.querySelector('a[href*="/project/"]');
      if (link) push(link, card);
    });
  } else {
    document.querySelectorAll('a[href*="/project/"]').forEach((link) => {
      push(link, link.closest("flow-project-card") || link.parentElement || link);
    });
  }

  return { ok: true, projects: projects };
}
