// Tavio Generator: Google Flow - the popup. Says in plain words whether this Chrome is connected to Tavio Generator
// and what Google Flow needs from the person. Everything comes from the service worker (no HTTP calls).
const $ = (id) => document.getElementById(id);
const ask = (msg) => new Promise((res) => chrome.runtime.sendMessage(msg, (r) => res(r || {})));

async function refresh() {
  const st = await ask({ type: "status" });
  const on = !!st.connected;
  const info = st.info || null;
  $("ver").textContent = `Extension ${st.version || ""}` + (info && info.helper ? `, helper ${info.helper}` : "");
  $("connDot").className = "dot " + (on ? "on" : "off");
  $("connText").textContent = on ? "Connected to Tavio Generator" : "Not connected to Tavio Generator";
  $("cancelNote").hidden = !(st.lastCancel && Date.now() - st.lastCancel < 30 * 60 * 1000);
  $("showFlow").disabled = !on;
  $("pause").disabled = !on && st.lastError === "Paused here";
  if (!on) {
    $("connSub").textContent = st.lastError === "Paused here"
      ? "You paused it here. Press Reconnect to let Tavio Generator work in Google Flow again."
      : "Open the Tavio Generator app on this computer. This connects by itself within a few seconds.";
    $("flowCard").hidden = true;
    return;
  }
  $("connSub").textContent = "Tavio Generator makes pictures and videos in Google Flow through this Chrome.";
  $("flowCard").hidden = false;
  if (!info) {
    $("flowText").textContent = "Getting ready...";
    $("flowSub").textContent = "";
    return;
  }
  const t = $("flowText");
  if (info.signedIn === false) {
    t.textContent = "Sign in to Google Flow";
    t.className = "tval bad";
  } else if (info.account) {
    t.textContent = info.account;
    t.className = "tval good";
  } else {
    t.textContent = "Getting ready...";
    t.className = "tval";
  }
  const work = (info.running || info.queued) ? ` Working on ${info.running || 0}, ${info.queued || 0} waiting.` : "";
  $("flowSub").textContent = (info.ready ? "Ready." : (info.text || "")) + (info.ready ? work : "");
}

$("showFlow").onclick = async () => {
  const r = await ask({ type: "showFlow" });
  if (r && r.ok === false) $("flowSub").textContent = r.error || "";
};
$("reconnect").onclick = async () => { await ask({ type: "reconnect" }); refresh(); };
$("pause").onclick = async () => { await ask({ type: "pause" }); refresh(); };

refresh();
setInterval(refresh, 2000);
