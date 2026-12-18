async ({ shouldOpenDropdown }) => {
  // Read the prompt-box state on the Angular Flow UI (rewrite of 2026-09).
  //
  //   prompt      div.ProseMirror[contenteditable]
  //   settings    button[aria-label="Settings trigger"], whose own text is a
  //               live summary: "Video · 720p · 8s <crop icon> x2"
  //   generate    button[aria-label="Start generation"]
  //
  // The summary carries neither the model nor the video sub-mode, so callers
  // that need exact state (set_settings) pass shouldOpenDropdown and we read
  // the panel itself: flow-toggles[aria-label] > mat-button-toggle[aria-checked].
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

  const promptBox = document.querySelector('div.ProseMirror[contenteditable="true"]');
  const settingsBtn = document.querySelector('button[aria-label="Settings trigger"]');
  const genBtn = document.querySelector('button[aria-label="Start generation"]');

  let promptText = "";
  if (promptBox) {
    // The placeholder is a widget span inside the editor — never part of the text.
    const clone = promptBox.cloneNode(true);
    clone.querySelectorAll(".prosemirror-placeholder, .ProseMirror-separator").forEach((n) => n.remove());
    promptText = (clone.innerText || "").replace(/\u00a0/g, " ").trim();
  }

  const summaryEl = settingsBtn ? settingsBtn.querySelector(".settings-summary") : null;
  const summary = summaryEl ? (summaryEl.innerText || "").replace(/\s+/g, " ").trim() : "";

  const state = {
    url: location.href,
    promptFound: !!promptBox,
    promptText: promptText,
    generateBtnFound: !!genBtn,
    generateBtnEnabled: !!genBtn && !genBtn.disabled,
    settingsBtnFound: !!settingsBtn,
    settingsSummary: summary,
    mode: null,
    subMode: null,
    activeModel: null,
    aspectRatio: null,
    quantity: null,
    seconds: null,
    resolution: null,
    startFrameSet: false,
    creditCost: null,
    ingredients: []
  };

  // Attached ingredients / frames live as chips in the prompt box.
  const chips = [...document.querySelectorAll("flow-prompt-box flow-ingredient-chip, flow-prompt-box .chip-container")];
  state.ingredients = chips.map((c) => {
    const img = c.querySelector("img");
    return { src: img ? img.getAttribute("src") : null, label: (c.getAttribute("aria-label") || "").trim() };
  });
  state.startFrameSet = state.ingredients.length > 0;

  const readPanel = () => {
    const pane = [...document.querySelectorAll(".cdk-overlay-pane")].find((p) => p.querySelector("flow-toggles"));
    if (!pane) return false;
    const groups = {};
    pane.querySelectorAll("flow-toggles").forEach((g) => {
      const label = (g.getAttribute("aria-label") || "").trim();
      let picked = null;
      g.querySelectorAll("mat-button-toggle").forEach((t) => {
        const btn = t.querySelector('button[role="radio"]');
        const el = t.querySelector(".toggle-text");
        const txt = el ? el.textContent : null;
        if (btn && btn.getAttribute("aria-checked") === "true" && txt) picked = txt.trim();
      });
      if (label) groups[label] = picked;
    });
    state.mode = (groups["Mode"] || "").toLowerCase() || null;
    state.subMode = (groups["Video type"] || "").toLowerCase() || null;
    state.aspectRatio = groups["Aspect ratio"] || null;
    state.resolution = groups["Video resolution"] || null;
    state.seconds = groups["Video duration"] || null;
    state.quantity = groups["Output count"] || null;
    const cost = (pane.innerText || "").match(/use\s+([\d,]+)\s+credits?/i);
    state.creditCost = cost ? parseInt(cost[1].replace(/,/g, ""), 10) : null;
    const modelBtn = pane.querySelector('button[aria-label="Select model family"]');
    if (modelBtn) {
      const t = modelBtn.querySelector(".model-select-trigger-content") || modelBtn;
      // The trigger shows a family emoji before the name ("🍌 Nano Banana 2").
      state.activeModel = (t.innerText || "").replace("arrow_drop_down", "").replace(/\s+/g, " ")
        .replace(/^[^A-Za-z0-9]+/, "").trim() || null;
    }
    return true;
  };

  if (shouldOpenDropdown && settingsBtn) {
    // The panel may ALREADY be open (e.g. right after applying settings).
    // Clicking the trigger then would CLOSE it and we'd read nothing.
    const wasOpen = !!document.querySelector(".cdk-overlay-pane flow-toggles");
    if (!wasOpen) {
      settingsBtn.click();
      for (let i = 0; i < 20 && !document.querySelector(".cdk-overlay-pane flow-toggles"); i++) await sleep(100);
      await sleep(120);
    }
    readPanel();
    // Leave the UI as we found it: only close what we opened.
    if (!wasOpen) {
      document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      await sleep(150);
      if (document.querySelector(".cdk-overlay-pane flow-toggles")) settingsBtn.click();
    }
  } else {
    readPanel(); // free if a panel happens to be open already
    if (!state.mode && summary) {
      if (/^\s*Image\b/i.test(summary)) state.mode = "image";
      else if (/^\s*Video\b/i.test(summary)) state.mode = "video";
      const dur = summary.match(/\b(\d+)s\b/);
      if (dur) state.seconds = dur[1] + "s";
      const res = summary.match(/\b(\d{3,4}p)\b/);
      if (res) state.resolution = res[1];
      const qty = summary.match(/\bx(\d)\b/);
      if (qty) state.quantity = "x" + qty[1];
      const ratioIcon = summaryEl ? summaryEl.querySelector("mat-icon") : null;
      if (ratioIcon) {
        const m = (ratioIcon.textContent || "").trim().match(/^crop_(\d+)_(\d+)$/);
        if (m) state.aspectRatio = m[1] + ":" + m[2];
      }
      // The summary names the model ("<icon> Nano Banana 2 crop_9_16 x2"); the
      // mode follows from which family the model belongs to.
      const KNOWN = ["Veo 3.1 - Lite [Lower Priority]", "Veo 3.1 - Lite", "Veo 3.1 - Fast", "Veo 3.1 - Quality",
        "Omni 1.1 Flash", "Omni Flash", "Nano Banana Pro", "Nano Banana 2.1", "Nano Banana 2 Lite", "Nano Banana 2", "Imagen 4"];
      const IMAGE_MODELS = ["Nano Banana Pro", "Nano Banana 2.1", "Nano Banana 2 Lite", "Nano Banana 2", "Imagen 4"];
      if (!state.activeModel) {
        const low = summary.toLowerCase();
        const found = KNOWN.filter((m) => low.includes(m.toLowerCase())).sort((a, b) => b.length - a.length)[0];
        if (found) state.activeModel = found;
      }
      if (!state.mode && state.activeModel) state.mode = IMAGE_MODELS.includes(state.activeModel) ? "image" : "video";
      if (!state.mode) state.mode = state.seconds ? "video" : (state.aspectRatio ? "image" : null);
    }
  }
  return state;
}
