async ({ targetName, targetSrc, targetTitle, projectName }) => {
  // Click the picker entry for one media item (Flow's "Select a frame image" /
  // add-ingredient popover, 2026-09 UI).
  //
  // The popover is NOT a plain list of the open project's media:
  //   - a PROJECT selector at the top (defaults to the most recent project, not
  //     necessarily the one open in the tab) decides whose assets are listed;
  //   - a "Search assets" box filters the virtualised list by title;
  //   - only a handful of "Recent" items are rendered without a search.
  // So: switch the selector to our project, search the title, then match by
  // thumbnail token (exact identity) or title.
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const norm = (s) => String(s || "").replace(/\s+/g, " ").trim();
  const findPane = () => [...document.querySelectorAll(".cdk-overlay-pane")].find((p) => p.querySelector("flow-add-menu-popover-content, [role='option'], .asset-item"));
  let pane = findPane();
  if (!pane) return { ok: false, error: "Media picker is not open." };

  const tokenOfSrc = (src) => {
    if (!src) return null;
    const m = String(src).match(/\/asb\/([A-Za-z0-9_\-]+)/);
    return m ? m[1] : null;
  };
  const isUuid = (v) => /^[0-9a-fA-F-]{36}$/.test(String(v || ""));

  // targetSrc: a URL, a token, or a list of identities (media id + tokens).
  const srcList = (Array.isArray(targetSrc) ? targetSrc : [targetSrc]).filter(Boolean).map(String);
  const idCands = [...new Set([...srcList.map((v) => tokenOfSrc(v) || v), targetName].filter(Boolean).map(String))];
  targetSrc = srcList[0] || null;
  let wantToken = tokenOfSrc(targetSrc);
  if (!wantToken && /^[A-Za-z0-9_\-]{24,}$/.test(String(targetSrc || ""))) wantToken = String(targetSrc);
  let wantName = norm(targetTitle) || (isUuid(targetName) ? "" : norm(targetName));
  // Titles we stored come from the grid's footer and may be cut ("… / â€¦").
  wantName = wantName.split(/…|â€¦|\.\.\./)[0].trim();

  // The grid (if the tile happens to be rendered) knows the token and title too.
  const uuid = [targetSrc, targetName].find(isUuid);
  if (uuid) {
    const gridImg = document.querySelector('img[data-media-id="' + uuid + '"]');
    if (gridImg) {
      wantToken = wantToken || tokenOfSrc(gridImg.currentSrc || gridImg.getAttribute("src"));
      const tile = gridImg.closest("flow-grid-tile-container");
      const t = tile ? norm((tile.querySelector(".footer-title") || {}).textContent) || norm(tile.getAttribute("aria-label")) : "";
      if (t && !wantName) wantName = t.split(/…|â€¦|\.\.\./)[0].trim();
    }
  }

  const steps = [];
  // 1. the right project
  const selector = pane.querySelector(".header-project-selector");
  const currentProject = selector ? norm((selector.querySelector(".mat-mdc-select-value") || {}).innerText) : null;
  if (selector && projectName && currentProject !== norm(projectName)) {
    (selector.querySelector(".mat-mdc-select-trigger") || selector).click();
    await sleep(600);
    const opts = [...document.querySelectorAll(".cdk-overlay-pane mat-option, .cdk-overlay-pane [role='option']")]
      .filter((o) => !pane.contains(o));
    const want = norm(projectName).toLowerCase();
    const hit = opts.find((o) => norm(o.innerText).toLowerCase() === want) || opts.find((o) => norm(o.innerText).toLowerCase().startsWith(want));
    if (hit) { hit.click(); steps.push("project:" + norm(hit.innerText)); await sleep(1200); }
    else {
      steps.push("project-not-listed:" + projectName);
      document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      await sleep(300);
    }
    pane = findPane() || pane;
  } else steps.push("project:" + (currentProject || "?"));

  // 2. search by title (filters the virtualised list to a few entries)
  const input = pane.querySelector("input.search-input, input[aria-label='Search assets']");
  const typeSearch = async (q) => {
    if (!input) return;
    input.focus(); input.value = q;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.dispatchEvent(new KeyboardEvent("keyup", { bubbles: true, key: q ? q.slice(-1) : "Backspace" }));
    await sleep(1000);
    pane = findPane() || pane;
  };
  const options = () => [...(pane ? pane.querySelectorAll("[role='option'], .asset-item") : [])].filter((o) => o.closest("flow-add-menu-asset-list") || o.classList.contains("asset-item"));
  const titleOf = (el) => norm((el.querySelector(".asset-title") || {}).textContent || (el.innerText || "").split("\n")[0]);
  const tokenOf = (el) => { const img = el.querySelector("img"); return tokenOfSrc(img ? (img.currentSrc || img.getAttribute("src")) : null); };
  // Exact identity: the entry's image carries the media id (signed image URL /
  // data-media-id) or one of the thumbnail tokens Flow signed for it.
  const identityOf = (el) => {
    const img = el.querySelector("img");
    return img ? ((img.getAttribute("data-media-id") || "") + " " + (img.currentSrc || "") + " " + (img.getAttribute("src") || "")) : "";
  };
  let shared = 0;
  const match = () => {
    const opts = options();
    const wl = wantName.toLowerCase();
    let hit = idCands.length ? opts.find((el) => { const t = identityOf(el); return idCands.some((c) => t.indexOf(c) !== -1); }) : null;
    if (!hit && wantToken) hit = opts.find((el) => tokenOf(el) === wantToken);
    // By title only when ONE entry carries it: several pictures of a project often share Flow's title
    // (2026-10-22: a video started from the wrong "worms in the gut" image).
    const one = (list) => { if (list.length > 1) shared = Math.max(shared, list.length); return list.length === 1 ? list[0] : null; };
    if (!hit && wl) hit = one(opts.filter((el) => titleOf(el).toLowerCase() === wl));
    if (!hit && wl) hit = one(opts.filter((el) => titleOf(el).toLowerCase().startsWith(wl)));
    if (!hit && wl && !wantToken) hit = one(opts.filter((el) => titleOf(el).toLowerCase().includes(wl)));
    return hit;
  };

  let hit = match();
  if (!hit && wantName) { await typeSearch(wantName); steps.push("search:" + wantName); hit = match(); }
  if (!hit && wantName && wantName.includes(" ")) { await typeSearch(wantName.split(" ").slice(0, 3).join(" ")); steps.push("search-short"); hit = match(); }
  if (!hit && input && input.value) { await typeSearch(""); }
  if (!hit) {
    const seen = options().slice(0, 12).map(titleOf);
    return {
      ok: false,
      error: (shared ? shared + " picker entries share the title '" + (wantName || targetName) + "' and none could be identified exactly; not guessing."
                     : "No picker entry matched '" + (wantName || targetName || targetSrc || "?") + "'" + (projectName ? " in project '" + projectName + "'" : "") + "."),
      resolvedName: wantName || null, resolvedToken: wantToken || null, steps, available: seen,
    };
  }
  hit.click();
  await sleep(300);
  // The frame-slot picker selects first and confirms with "Add to prompt";
  // the add-menu attaches immediately and has no such button.
  const confirm = [...(findPane() || pane).querySelectorAll("button")].find(
    (b) => norm(b.innerText).toLowerCase() === "add to prompt"
  );
  if (confirm) confirm.click();
  return { ok: true, name: titleOf(hit), token: tokenOf(hit), confirmed: !!confirm, steps };
}
