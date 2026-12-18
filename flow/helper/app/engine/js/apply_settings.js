async (target) => {
  // Apply settings inside the OPEN settings panel (Angular Flow, 2026-09).
  // Everything is a labelled radio group:
  //   flow-toggles[aria-label] > mat-button-toggle > button[role=radio][aria-checked]
  // plus a model menu behind button[aria-label="Select model family"].
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const panel = () => [...document.querySelectorAll(".cdk-overlay-pane")].find((p) => p.querySelector("flow-toggles"));

  let changed = 0;
  const notes = [];
  if (!panel()) return { changedCount: 0, notes: ["the settings panel is not open"] };
  const textOf = (t) => {
    const el = t.querySelector(".toggle-text");
    return el ? (el.textContent || "").trim() : "";
  };

  const pick = (groupLabel, wanted, matcher) => {
    const pane = panel();
    if (!pane || wanted === null || wanted === undefined || wanted === "") return;
    const group = [...pane.querySelectorAll("flow-toggles")].find(
      (g) => (g.getAttribute("aria-label") || "").trim().toLowerCase() === groupLabel.toLowerCase()
    );
    if (!group) {
      notes.push("group '" + groupLabel + "' not present");
      return;
    }
    const toggles = [...group.querySelectorAll("mat-button-toggle")];
    const hit = toggles.find((t) => {
      const txt = textOf(t);
      return matcher ? matcher(txt, String(wanted)) : txt.toLowerCase() === String(wanted).toLowerCase();
    });
    if (!hit) {
      notes.push("'" + wanted + "' not offered for " + groupLabel + " (has: " + toggles.map(textOf).join(", ") + ")");
      return;
    }
    const btn = hit.querySelector('button[role="radio"]') || hit.querySelector("button");
    if (!btn) return;
    if (btn.getAttribute("aria-checked") === "true") return; // already set
    btn.click();
    changed++;
  };

  // Mode first: it decides which other groups exist.
  pick("Mode", target.mode);
  await sleep(250);

  if (String(target.mode || "").toLowerCase() !== "image") {
    pick("Video type", target.subMode);
    await sleep(200);
  }
  pick("Aspect ratio", target.aspectRatio);
  pick("Video resolution", target.resolution);
  pick("Video duration", target.seconds);
  // Quantity: the UI now says x1..x4 (it used to be 1x) — match on the digit.
  pick("Output count", target.quantity, (txt, want) => {
    const a = (txt.match(/\d/) || [])[0];
    const b = (String(want).match(/\d/) || [])[0];
    return a && b && a === b;
  });

  // Model lives in a menu.
  if (target.modelName) {
    const pane = panel();
    const trigger = pane ? pane.querySelector('button[aria-label="Select model family"]') : null;
    if (!trigger) {
      notes.push("model trigger not present");
    } else {
      const clean = (t) => (t || "").replace("arrow_drop_down", "").replace(/\s+/g, " ").replace(/^[^A-Za-z0-9]+/, "").trim();
      const key = (t) => String(t || "").toLowerCase().replace(/[^a-z0-9.]+/g, " ").trim();
      const words = (t) => key(t).split(" ").filter(Boolean);
      const current = clean(trigger.innerText);
      if (key(current) !== key(target.modelName)) {
        trigger.click();
        for (let i = 0; i < 20 && !document.querySelector('button[role="menuitem"], .mat-mdc-menu-item'); i++) await sleep(100);
        await sleep(120);
        const items = [...document.querySelectorAll('button[role="menuitem"], .mat-mdc-menu-item')];
        const label = (b) => {
          const l = b.querySelector(".label") || b.querySelector(".item-text") || b;
          return clean(l.innerText);
        };
        // The same name, else the shortest one holding every word asked for
        // ("Omni Flash" -> "Omni 1.1 Flash"; "Veo 3.1 Lite" is not the [Lower Priority] one).
        const want = key(target.modelName), wantWords = words(target.modelName);
        const hit = items.find((b) => key(label(b)) === want) ||
                    items.filter((b) => { const w = words(label(b)); return wantWords.every((x) => w.includes(x)); })
                         .sort((a, b) => label(a).length - label(b).length)[0];
        if (hit) {
          hit.click();
          changed++;
          await sleep(300);
        } else {
          // the menu stays open: the caller closes it with a real Escape
          notes.push("model '" + target.modelName + "' not offered (has: " + items.map(label).join(", ") + ")");
        }
      }
    }
  }
  await sleep(200);
  return { changedCount: changed, notes: notes };
}
