() => {
  // The signed-in Google account as Flow's header shows it, without opening
  // anything: the tier chip ("ULTRA") and the OneGoogle avatar button whose
  // aria-label reads "Google Account: <name> (<email>), Google membership".
  const host = document.querySelector("flow-header-user-icon");
  if (!host) return { ok: true, signedIn: false, reason: "no account header on this page" };
  const tier = ((host.querySelector(".tier-chip") || {}).textContent || "").trim() || null;
  const acct = host.querySelector('a[aria-label^="Google Account"], a.gb_C[aria-label]');
  const label = acct ? (acct.getAttribute("aria-label") || "") : "";
  const m = label.match(/Google Account:\s*([^(]*?)\s*\(([^)]+)\)/i);
  const avatar = host.querySelector("img.gbii, img[src*='ogw'], img[src*='googleusercontent']");
  return {
    ok: true,
    signedIn: !!(m || acct),
    name: m ? m[1].trim() : null,
    email: m ? m[2].trim() : null,
    tier: tier,
    avatar: avatar ? (avatar.getAttribute("src") || null) : null,
    membershipNote: label.replace(/^.*\),?\s*/, "").trim() || null,
  };
}
