({ action, cands, name, index: at }) => {
  // Flow's "@" menu (the asset picker that opens when "@" is typed in the
  // prompt). action:
  //   "state" -> {open, focused, search, items: [{title, active}]}
  //   "find"  -> {open, index, activeIndex, items} - the entry for the wanted image:
  //              its id / thumbnail tokens (`cands`) first, then its title
  //   "item"  -> the entry element at `index` (the caller clicks it for real)
  //   "add"   -> the "Add to prompt" button
  // #include _media_match
  const pane = [...document.querySelectorAll(".cdk-overlay-pane")].find((p) =>
    p.querySelector("flow-add-menu-popover-content"));
  if (!pane) return action === "item" || action === "add" ? null : { open: false };
  const norm = (s) => String(s || "").replace(/\s+/g, " ").trim().toLowerCase();
  const items = [...pane.querySelectorAll("flow-add-menu-asset-item")];
  const host = (it) => it.parentElement || it;
  const titleOf = (it) => ((it.querySelector(".asset-title") || {}).textContent || "").trim();
  if (action === "item") return items[at] || null;
  if (action === "add") {
    return [...pane.querySelectorAll("button")].find((b) => norm(b.innerText) === "add to prompt") || null;
  }
  const input = pane.querySelector("input.search-input, input");
  const list = items.map((it) => ({ title: titleOf(it), active: /asset-item-active/.test(host(it).className || "") }));
  const activeIndex = list.findIndex((x) => x.active);
  const base = {
    open: true,
    focused: !!(input && document.activeElement === input),
    search: input ? input.value : null,
    items: list.slice(0, 12),
    count: items.length,
    activeIndex,
  };
  if (action !== "find") return base;

  const want = flowWanted(cands);
  let index = want.length ? items.findIndex((it) => flowImgMatches(it.querySelector("img"), want)) : -1;
  const wn = norm(name);
  const stem = wn.replace(/\.[a-z0-9]{2,5}$/, "");
  if (index < 0 && wn) index = items.findIndex((it) => norm(titleOf(it)) === wn);
  if (index < 0 && stem) index = items.findIndex((it) => norm(titleOf(it)).replace(/\.[a-z0-9]{2,5}$/, "") === stem);
  if (index < 0 && wn) index = items.findIndex((it) => norm(titleOf(it)).startsWith(wn));
  const dupes = index >= 0 ? items.filter((it) => norm(titleOf(it)) === norm(titleOf(items[index]))).length : 0;
  return { ...base, index, title: index >= 0 ? titleOf(items[index]) : null, sameTitle: dupes };
}
