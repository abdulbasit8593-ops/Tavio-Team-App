() => {
  // Is this Flow page USABLE right now?  ok | loading | error | auth
  // Flow (Angular rewrite, 2026-09) renders the editor as <flow-prompt-box>
  // with a ProseMirror contenteditable and an aria-labelled Create button.
  const raw = (document.body && document.body.innerText) || "";
  const txt = raw.replace(/\s+/g, " ").trim();
  const squashed = raw.replace(/\s+/g, "").toLowerCase();

  const href = location.href || "";
  // Tavio helper: signed out, flow.google.com sends the tab to its public page /about
  const publicPage = /(^|\.)flow\.google\.com$/i.test(location.hostname) && /^\/about(\/|$)/.test(location.pathname);
  if (/accounts\.google\.com|ServiceLogin/i.test(href) || /sign in to continue/i.test(txt) || publicPage) {
    return { state: "auth", detail: "Google is asking for sign-in." };
  }
  const hasBackBtn = [...document.querySelectorAll("button, a")].some(
    (b) => /back to projects/i.test((b.textContent || "").trim())
  );
  if (/somethingwentwrong/.test(squashed) && hasBackBtn) {
    return { state: "error", detail: "Something went wrong." };
  }

  const isProject = /\/project\//.test(location.pathname);
  const promptBox = document.querySelector('div.ProseMirror[contenteditable="true"]');
  const genBtn = document.querySelector('button[aria-label="Start generation"]');
  const settingsBtn = document.querySelector('button[aria-label="Settings trigger"]');
  const projectCards = document.querySelector("flow-project-card");
  const grid = document.querySelector("cdk-virtual-scroll-viewport");

  if (isProject && (promptBox || genBtn || settingsBtn)) {
    return { state: "ok", detail: "project editor rendered" };
  }
  if (!isProject && (projectCards || /newproject/.test(squashed))) {
    return { state: "ok", detail: "home rendered" };
  }
  if (isProject && grid) return { state: "ok", detail: "project grid rendered" };

  if (/loading/.test(squashed) || txt.length < 40) {
    return { state: "loading", detail: txt.slice(0, 80) || "(blank)" };
  }
  return { state: "unknown", detail: txt.slice(0, 120) };
}
