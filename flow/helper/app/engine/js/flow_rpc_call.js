async ({ rpc, args, path, reqid }) => {
  // Call one of Flow's own READ-ONLY data endpoints (batchexecute) from inside
  // the signed-in page, exactly the way Flow's code does: same URL, same
  // tokens (read from the page's WIZ_global_data), same headers. The response
  // also reaches the context-wide listener, so the data feed learns from it.
  const w = window.WIZ_global_data || {};
  if (!w.SNlM0e) {
    return { ok: false, status: 0, error: "This tab is not a signed-in Google Flow page (no request token)." };
  }
  const qs = new URLSearchParams({
    rpcids: rpc,
    "source-path": location.pathname,
    bl: w.cfb2h || "",
    "f.sid": w.FdrFJe || "",
    hl: document.documentElement.lang || "en",
    _reqid: reqid || String(Math.floor(100000 + Math.random() * 900000)),
    rt: "c",
  });
  const body = "f.req=" + encodeURIComponent(JSON.stringify([[[rpc, JSON.stringify(args), null, "generic"]]])) +
    "&at=" + encodeURIComponent(w.SNlM0e) + "&";
  try {
    const r = await fetch((path || "/_/AiSandboxAngularFrontend/data/batchexecute") + "?" + qs.toString(), {
      method: "POST",
      credentials: "include",
      headers: { "Content-Type": "application/x-www-form-urlencoded;charset=UTF-8", "X-Same-Domain": "1" },
      body,
    });
    return { ok: r.ok, status: r.status, text: await r.text() };
  } catch (e) {
    return { ok: false, status: 0, error: String((e && e.message) || e) };
  }
}
