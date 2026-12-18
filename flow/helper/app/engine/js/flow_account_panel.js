() => {
  // Read Flow's open "Account settings" panel (flow-account-panel): name,
  // email, avatar, credits, plan links and the watermark toggle.
  const panel = document.querySelector("flow-account-panel .panel, flow-account-panel");
  if (!panel) return { ok: false, error: "The account panel is not open." };
  const text = (sel) => ((panel.querySelector(sel) || {}).textContent || "").replace(/\s+/g, " ").trim() || null;
  const href = (sel) => { const a = panel.querySelector(sel); return a ? a.getAttribute("href") : null; };
  const creditsText = text(".credits-count");
  let credits = null;
  if (creditsText) {
    const n = creditsText.replace(/[^\d.,]/g, "").replace(/,/g, "");
    if (n) credits = parseInt(n, 10);
  }
  const toggle = panel.querySelector("flow-watermark-toggle button[role=switch]");
  const buttons = [...panel.querySelectorAll(".action-buttons-group button, .action-buttons-group a")]
    .map((b) => ({ label: (b.textContent || "").replace(/\s+/g, " ").trim(), href: b.getAttribute("href") }))
    .filter((b) => b.label);
  return {
    ok: true,
    name: text(".user-name"),
    email: text(".user-email"),
    avatar: (panel.querySelector(".user-avatar") || {}).getAttribute ? panel.querySelector(".user-avatar").getAttribute("src") : null,
    credits: credits,
    creditsText: creditsText,
    creditsUrl: href(".credits-link"),
    upgradeUrl: href(".upsell-link"),
    manageSubscriptionUrl: (buttons.find((b) => /manage subscription/i.test(b.label)) || {}).href || null,
    switchAccountUrl: href(".switch-account-link"),
    watermark: toggle ? toggle.getAttribute("aria-checked") === "true" : null,
    actions: buttons.map((b) => b.label),
  };
}
