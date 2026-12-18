// Tavio Generator: Google Flow - service worker.
//
// A copy of the FlowPilot extension's background.js (FlowPilot-Extension/extension, version 1.0.3) for the Tavio
// Generator app. What changed: its own port (8612 only), its own words, no tab groups, no side panel, and the popup
// gets what it shows from the helper over this socket (the helper's HTTP API needs a token the extension does not have).
//
// Keeps one WebSocket to the Tavio Flow helper on this computer (ws://127.0.0.1:8612/ext/ws) and runs what it asks:
//   cmd  {id, tabId, sessionId?, method, params}  a DevTools command for one of this extension's OWN tabs (chrome.debugger)
//   job  {id, name, args}                         open / close / arrange its windows, attach, detach
// and pushes back the DevTools events of those tabs. The helper's engine (Playwright) sees them as an ordinary Chrome.
// Only tabs this extension opened itself are ever attached. The person's own tabs, and the tabs of any other
// extension (FlowPilot's included), are never touched.

const VERSION = chrome.runtime.getManifest().version;
const PORT = 8612;               // the Tavio Flow helper's port (flow/helper/tavio/__init__.py DEFAULT_PORT)
const DEFAULTS = { enabled: true };
const PING_MS = 20000;
const RETRY_MS = 5000;
const APP = "Tavio Generator";

let ws = null;
let connecting = false;
let lastError = "";
let connectedAt = null;
let lastCancel = null;           // the person pressed Cancel on Chrome's "is debugging this browser" bar
let info = null;                 // what the helper last said: {ready, text, account, signedIn, ...}
const attached = new Set();      // tabIds the debugger is attached to
let owned = new Set();           // this extension's own tabs
let ownedLoaded = null;

function loadOwned() {
  if (!ownedLoaded) {
    ownedLoaded = chrome.storage.session.get("owned").then(({ owned: o }) => {
      for (const id of o || []) owned.add(id);
    });
  }
  return ownedLoaded;
}
function saveOwned() { return chrome.storage.session.set({ owned: [...owned] }); }
async function settings() { return chrome.storage.local.get(DEFAULTS); }

function send(msg) {
  if (ws && ws.readyState === WebSocket.OPEN) {
    try { ws.send(JSON.stringify(msg)); } catch (e) { /* the close handler deals with it */ }
  }
}

function chromeProduct() {
  const m = /Chrome\/([\d.]+)/.exec(navigator.userAgent);
  return "Chrome/" + (m ? m[1] : "0");
}

function tryOpen(url, timeoutMs) {
  return new Promise((resolve) => {
    let done = false;
    let s;
    try { s = new WebSocket(url); } catch (e) { resolve(null); return; }
    const finish = (v) => { if (!done) { done = true; clearTimeout(t); resolve(v); } };
    const t = setTimeout(() => { try { s.close(); } catch (e) { /* ignore */ } finish(null); }, timeoutMs);
    s.onopen = () => finish(s);
    s.onerror = () => finish(null);
    s.onclose = () => finish(null);
  });
}

async function connect() {
  if (connecting || (ws && ws.readyState <= WebSocket.OPEN)) return;
  connecting = true;               // before any await: start-up, install and the alarm may all call this at once
  const { enabled } = await settings();
  if (!enabled) { connecting = false; lastError = "Paused here"; updateBadge(); return; }
  try {
    await loadOwned();
    const sock = await tryOpen(`ws://127.0.0.1:${PORT}/ext/ws`, 2500);
    if (sock) { adopt(sock); return; }
    lastError = `${APP} is not running on this computer`;
  } finally {
    connecting = false;
    updateBadge();
    if (!ws) setTimeout(connect, RETRY_MS);
  }
}

function adopt(sock) {
  ws = sock;
  lastError = "";
  connectedAt = Date.now();
  sock.onmessage = (ev) => onServerMessage(ev.data);
  sock.onerror = () => {};
  sock.onclose = (ev) => {
    if (ws !== sock) return;
    ws = null;
    connectedAt = null;
    info = null;
    const busy = ev && ev.code === 4409;
    lastError = busy ? `Another Chrome is already connected to ${APP}` : `${APP} closed the connection`;
    detachAll();                 // nothing controls this extension's tabs while the app is away
    updateBadge();
    setTimeout(connect, busy ? 30000 : RETRY_MS);
  };
  send({ type: "hello", protocol: 1, version: VERSION, product: chromeProduct(), userAgent: navigator.userAgent,
         extension: "tavio-flow" });
  updateBadge();
}

setInterval(() => send({ type: "ping", t: Date.now() }), PING_MS);

function cdpError(e) {
  const m = String((e && e.message) || e);
  try {
    const j = JSON.parse(m);
    if (j && j.message) return { code: j.code || -32000, message: j.message };
  } catch (x) { /* not JSON */ }
  return { code: -32000, message: m };
}

async function onServerMessage(data) {
  let msg;
  try { msg = JSON.parse(data); } catch (e) { return; }
  if (msg.type === "cmd") return runCmd(msg);
  if (msg.type === "job") return runJob(msg);
  if (msg.type === "info") { info = msg; updateBadge(); }
}

async function attach(tabId, fresh) {
  if (attached.has(tabId) && fresh) {
    try { await chrome.debugger.detach({ tabId }); } catch (e) { /* already gone */ }
    attached.delete(tabId);
  }
  if (attached.has(tabId)) return;
  try {
    await chrome.debugger.attach({ tabId }, "1.3");
  } catch (e) {
    if (!/already attached/i.test(String(e && e.message))) throw e;
    try { await chrome.debugger.detach({ tabId }); } catch (x) { /* ignore */ }
    await chrome.debugger.attach({ tabId }, "1.3");
  }
  attached.add(tabId);
}

async function runCmd({ id, tabId, sessionId, method, params }) {
  try {
    await loadOwned();
    if (!owned.has(tabId)) throw new Error(`This is not a ${APP} tab.`);
    if (!attached.has(tabId)) await attach(tabId, false);
    const target = sessionId ? { tabId, sessionId } : { tabId };
    const result = await chrome.debugger.sendCommand(target, method, params || {});
    send({ type: "res", id, result: result || {} });
  } catch (e) {
    send({ type: "res", id, error: cdpError(e) });
  }
}

function boundsOf(win) {
  return { left: win.left, top: win.top, width: win.width, height: win.height, windowState: win.state };
}

async function existingOwned() {
  await loadOwned();
  const out = [];
  for (const tabId of [...owned]) {
    try {
      const tab = await chrome.tabs.get(tabId);
      out.push({ tabId, url: tab.url || "", title: tab.title || "", windowId: tab.windowId });
    } catch (e) {
      owned.delete(tabId);
    }
  }
  await saveOwned();
  return out;
}

async function detachAll() {
  for (const tabId of [...attached]) {
    try { await chrome.debugger.detach({ tabId }); } catch (e) { /* ignore */ }
    attached.delete(tabId);
  }
}

async function focusTab(tabId) {
  const tab = await chrome.tabs.update(tabId, { active: true });
  const win = await chrome.windows.get(tab.windowId);
  await chrome.windows.update(tab.windowId, { focused: true, state: win.state === "minimized" ? "normal" : win.state });
}

const JOBS = {
  async listTabs() { return { tabs: await existingOwned() }; },

  async createTab({ url }) {
    await loadOwned();
    // a window of its own, opened behind the person's work (never focused)
    const win = await chrome.windows.create({ url: url || "about:blank", focused: false, type: "normal", width: 1280, height: 900 });
    const tab = win.tabs[0];
    owned.add(tab.id);
    await saveOwned();
    return { tabId: tab.id, url: tab.url || tab.pendingUrl || url, title: tab.title || "", windowId: win.id };
  },

  async attach({ tabId, fresh }) {
    await loadOwned();
    if (!owned.has(tabId)) throw new Error(`This is not a ${APP} tab.`);
    await attach(tabId, !!fresh);
    const targets = await chrome.debugger.getTargets();
    const t = targets.find((x) => x.tabId === tabId);
    const tab = await chrome.tabs.get(tabId);
    return { tabId, targetId: t ? t.id : `tab-${tabId}`, url: tab.url || "", title: tab.title || "", windowId: tab.windowId };
  },

  async detach({ tabId }) {
    try { await chrome.debugger.detach({ tabId }); } catch (e) { /* ignore */ }
    attached.delete(tabId);
    return {};
  },

  async detachAll() { await detachAll(); return {}; },

  async closeTab({ tabId }) {
    await loadOwned();
    if (!owned.has(tabId)) return {};            // never closes a tab this extension did not open
    owned.delete(tabId);
    await saveOwned();
    try { await chrome.tabs.remove(tabId); } catch (e) { /* already closed */ }
    return {};
  },

  async activateTab({ tabId }) {
    await loadOwned();
    if (!owned.has(tabId)) return {};
    await chrome.tabs.update(tabId, { active: true });
    return {};
  },

  async focusTab({ tabId }) {
    await loadOwned();
    if (!owned.has(tabId)) throw new Error(`This is not a ${APP} tab.`);
    await focusTab(tabId);
    return {};
  },

  async windowForTab({ tabId }) {
    const tab = await chrome.tabs.get(tabId);
    const win = await chrome.windows.get(tab.windowId);
    return { windowId: win.id, bounds: boundsOf(win) };
  },

  async windowBounds({ windowId }) {
    return { bounds: boundsOf(await chrome.windows.get(windowId)) };
  },

  async setWindowBounds({ windowId, bounds }) {
    // only a window that holds one of this extension's own tabs is ever moved or resized
    const mine = (await existingOwned()).some((t) => t.windowId === windowId);
    if (!mine) return {};
    const b = bounds || {};
    if (b.windowState && b.windowState !== "normal") {
      await chrome.windows.update(windowId, { state: b.windowState });
      return {};
    }
    const upd = { state: "normal" };
    for (const k of ["left", "top", "width", "height"]) if (typeof b[k] === "number") upd[k] = Math.round(b[k]);
    await chrome.windows.update(windowId, upd);
    return {};
  },

  async eraseDownload({ id }) {
    try { await chrome.downloads.erase({ id }); } catch (e) { /* only the list entry */ }
    return {};
  },

  async status() { return localStatus(); },
};

async function runJob({ id, name, args }) {
  try {
    const fn = JOBS[name];
    if (!fn) throw new Error(`Unknown job ${name}`);
    const result = await fn(args || {});
    send({ type: "res", id, result: result || {} });
  } catch (e) {
    send({ type: "res", id, error: String((e && e.message) || e) });
  }
}

chrome.debugger.onEvent.addListener((source, method, params) => {
  if (source.tabId == null || !owned.has(source.tabId)) return;
  if (method === "Page.downloadWillBegin" && params && params.url) watchDownload(params.url, params.guid);
  send({ type: "event", tabId: source.tabId, sessionId: source.sessionId, method, params });
});

// Downloads one of this extension's tabs starts (Flow's Download menu). The helper decides whether it takes the file
// (it does only while it is waiting for one); the extension says where Chrome saved it and when it is complete.
const dlByUrl = new Map();       // url -> {guid, at}       from the DevTools event
const dlById = new Map();        // chrome download id -> guid
const recentCreated = [];        // [{id, url, at}]  a download may be created before the DevTools event arrives

function watchDownload(url, guid) {
  dlByUrl.set(url, { guid, at: Date.now() });
  for (const c of recentCreated) if (c.url === url && !dlById.has(c.id)) bindDownload(c.id, guid);
  setTimeout(() => dlByUrl.delete(url), 10 * 60 * 1000);
}

function bindDownload(id, guid) {
  dlById.set(id, guid);
  send({ type: "download", guid, id, state: "in_progress" });
}

chrome.downloads.onCreated.addListener((item) => {
  const hit = dlByUrl.get(item.url) || dlByUrl.get(item.finalUrl);
  if (hit) bindDownload(item.id, hit.guid);
  recentCreated.push({ id: item.id, url: item.url, at: Date.now() });
  while (recentCreated.length > 30) recentCreated.shift();
});

chrome.downloads.onChanged.addListener(async (delta) => {
  const guid = dlById.get(delta.id);
  if (!guid || !delta.state) return;
  if (delta.state.current === "complete") {
    const [item] = await chrome.downloads.search({ id: delta.id });
    send({ type: "download", guid, id: delta.id, state: "complete", filename: item ? item.filename : null,
           totalBytes: item ? item.totalBytes : 0 });
    dlById.delete(delta.id);
  } else if (delta.state.current === "interrupted") {
    send({ type: "download", guid, id: delta.id, state: "interrupted", error: delta.error ? delta.error.current : null });
    dlById.delete(delta.id);
  }
});

chrome.debugger.onDetach.addListener((source, reason) => {
  if (source.tabId == null) return;
  attached.delete(source.tabId);
  if (!owned.has(source.tabId)) return;
  if (reason === "canceled_by_user") lastCancel = Date.now();
  send({ type: "detached", tabId: source.tabId, reason });
});

chrome.tabs.onRemoved.addListener(async (tabId) => {
  await loadOwned();
  if (!owned.has(tabId)) return;
  owned.delete(tabId);
  attached.delete(tabId);
  await saveOwned();
  send({ type: "detached", tabId, reason: "target_closed" });
});

chrome.tabs.onUpdated.addListener((tabId, change, tab) => {
  if (!owned.has(tabId) || !(change.url || change.title)) return;
  send({ type: "tab", tabId, url: tab.url || "", title: tab.title || "", windowId: tab.windowId });
});

function localStatus() {
  return {
    connected: !!(ws && ws.readyState === WebSocket.OPEN),
    port: PORT,
    connectedAt,
    lastError,
    lastCancel,
    version: VERSION,
    info,
    ownedTabs: [...owned],
    attachedTabs: [...attached],
  };
}

function updateBadge() {
  const on = !!(ws && ws.readyState === WebSocket.OPEN);
  const needsYou = on && info && info.signedIn === false;
  chrome.action.setBadgeText({ text: on ? (needsYou ? "!" : "") : "off" });
  chrome.action.setBadgeBackgroundColor({ color: on && !needsYou ? "#199E70" : "#D95926" });
  chrome.action.setTitle({ title: on ? `Connected to ${APP}` + (needsYou ? " - sign in to Google Flow" : "")
                                     : `Not connected to ${APP} - ${lastError || "waiting"}` });
}

// the popup
chrome.runtime.onMessage.addListener((msg, _sender, reply) => {
  (async () => {
    if (msg && msg.type === "status") return reply(localStatus());
    if (msg && msg.type === "reconnect") {
      await chrome.storage.local.set({ enabled: true });
      try { if (ws) ws.close(); } catch (e) { /* ignore */ }
      ws = null;
      lastCancel = null;
      await connect();
      return reply(localStatus());
    }
    if (msg && msg.type === "pause") {
      await chrome.storage.local.set({ enabled: false });
      try { if (ws) ws.close(); } catch (e) { /* ignore */ }
      await detachAll();
      lastError = "Paused here";
      updateBadge();
      return reply(localStatus());
    }
    if (msg && msg.type === "showFlow") {
      const tabs = await existingOwned();
      const tab = tabs.find((t) => /flow\.google\.com|labs\.google/.test(t.url)) || tabs[0];
      if (!tab) return reply({ ok: false, error: `${APP} has not opened its Flow window yet.` });
      try { await focusTab(tab.tabId); } catch (e) { return reply({ ok: false, error: String((e && e.message) || e) }); }
      return reply({ ok: true });
    }
    reply({});
  })();
  return true;
});

chrome.alarms.create("tavio-flow-keepalive", { periodInMinutes: 0.5 });
chrome.alarms.onAlarm.addListener(() => { if (!ws) connect(); });
chrome.runtime.onStartup.addListener(connect);
chrome.runtime.onInstalled.addListener(connect);
connect();
