import { request } from "./controller.js";
import { ringEditor } from "./ring.js";
import { activityView } from "./activity.js";
import { voiceSettings } from "./voice-settings.js";

const byId = id => document.getElementById(id);
const editor = ringEditor(byId);
const picker = byId("devices");
const login = byId("login");
const signout = byId("signout");
const workspace = byId("workspace");
const renderActivity = activityView(byId);
const showVoiceSettings = voiceSettings(byId);
const voiceLink = byId("voice-link");
const modes = { mock: "Test tone", chatgpt: "ChatGPT", realtime: "OpenAI Realtime", custom: "Custom" };
let device;
let profile;
let profileId;
const logLimit = 150;
let logs = [];
let logCursor = null;
let paging = false;
let role;
let reachable = false;
let volumeDevice;
let busy = false;
let refreshing = false;
let session = 0;

function feedback(id, message = "", failed = false) {
  const element = byId(id);
  element.textContent = message;
  element.dataset.error = failed;
}

function details(id, pairs) {
  byId(id).replaceChildren(...pairs.map(([name, value]) => {
    const line = document.createElement("div");
    const term = document.createElement("dt");
    const description = document.createElement("dd");
    term.textContent = name;
    description.textContent = value ?? "—";
    line.append(term, description);
    return line;
  }));
}

function controls() {
  const editable = reachable && !busy && role === "admin" && device?.approved && profile?.supported;
  for (const id of ["save", "reset", "color", "individual", "phase"]) byId(id).disabled = !editable;
  document.querySelectorAll("#ring button").forEach(dot => { dot.disabled = !editable; });
  byId("preview").disabled = !editable || !device.connected || device.muted ||
    device.listening || device.thinking || device.speaking;
  const live = reachable && !busy && role === "admin" && device?.connected;
  for (const id of ["identify", "volume-save", "volume-input"]) byId(id).disabled = !live;
  picker.disabled = busy || !picker.options.length;
}

function showDevice(status) {
  const state = byId("device-state");
  state.dataset.online = Boolean(device?.connected);
  state.textContent = !device ? "No devices" : !device.approved ? "Awaiting approval" :
    !device.connected ? "Offline" : device.muted ? "Mic muted" : device.speaking ? "Speaking" :
    device.thinking ? "Thinking" : device.listening ? "Listening" : "Online";
  byId("device-address").textContent = device?.ip || "";
  const routed = device && Object.hasOwn(status.audio, device.device_id);
  details("connection", [
    ["Voice service", status.core ? "Ready" : "Unavailable"],
    ["Echo audio", !device?.connected || !routed ? "—" : device.muted ? "Muted" :
      status.audio[device.device_id] ? "Ready" : "Waiting"],
    ["Provider", modes[status.mode] || "Custom"],
  ]);
  byId("device-help").textContent = !device ? "Import your paired Echo." :
    !device.connected ? "Check the Echo’s power and Wi-Fi." :
    !status.core ? "Check the launcher output, then restart Echo AI." :
    device.muted ? "Use the Echo’s mic button to unmute." :
    !routed ? "Echo AI is not assigned to this device." :
    !status.audio[device.device_id] ? "Waiting for the device audio link." : "";
  const stats = device?.stats;
  const model = device && status.wakeModels?.[device.device_id];
  const wakeWord = model?.startsWith("hey_jarvis") ? "Hey Jarvis" : model;
  if (volumeDevice !== device?.device_id || (!byId("volume-input").value && device?.volume != null)) {
    volumeDevice = device?.device_id;
    byId("volume-input").value = device?.volume == null ? "" : Math.round(device.volume * 100);
  }
  details("telemetry", [
    ["Wake word", device && (device.wake_word ? wakeWord || "On" : "Off")],
    ["Firmware", device?.firmware_ver],
    ["Link", device?.connected ? (device.linkTls ? "TLS" : "WebSocket") : null],
    ["Volume", device?.volume == null ? null : `${Math.round(device.volume * 100)}%`],
    ["Wi-Fi network", stats?.wifiSsid],
    ["Wi-Fi signal", stats?.wifiRssi == null ? null : `${stats.wifiRssi} dBm`],
    ["Round trip", device?.rttMs == null ? null : `${device.rttMs} ms`],
    ["CPU", stats?.cpuPct == null ? null : `${stats.cpuPct}%`],
    ["Memory", stats?.memUsedMb == null ? null : `${stats.memUsedMb} / ${stats.memTotalMb} MB`],
    ["Storage", stats?.storageUsedMb == null ? null : `${stats.storageUsedMb} / ${stats.storageTotalMb} MB`],
    ["Temperature", stats?.cpuTempC == null ? null : `${stats.cpuTempC} °C`],
  ]);
  controls();
}

function showLogs() {
  byId("latest-logs").hidden = logCursor === null;
  byId("older-logs").hidden = logs.length < logLimit;
  renderActivity(logs, device?.device_id, logCursor);
}

function showLogin() {
  session++;
  role = null;
  profileId = null;
  profile = null;
  workspace.hidden = true;
  voiceLink.hidden = true;
  showPage();
  signout.hidden = true;
  byId("loading").hidden = true;
  login.hidden = false;
}

async function refresh() {
  if (refreshing || !role) return;
  refreshing = true;
  const currentSession = session;
  try {
    const [devices, status] = await Promise.all([request("/api/devices"), request("/api/echo/status")]);
    if (currentSession !== session) return;
    reachable = true;
    const voiceAvailable = Boolean(status.chatGptModelSettings);
    if (voiceAvailable === voiceLink.hidden) {
      voiceLink.hidden = !voiceAvailable;
      showPage();
    }
    const selected = picker.value;
    if (devices.map(d => d.device_id + d.label).join() !== picker.dataset.devices) {
      picker.replaceChildren(...devices.map(d => new Option(d.label || d.device_id, d.device_id)));
      picker.dataset.devices = devices.map(d => d.device_id + d.label).join();
      picker.value = devices.some(d => d.device_id === selected) ? selected :
        (devices.find(d => d.connected && d.approved) || devices[0])?.device_id || "";
    }
    const key = picker.value;
    device = devices.find(d => d.device_id === key);
    showDevice(status);
    if (key !== profileId) {
      profile = null;
      logCursor = null;
      logs = [];
      controls();
      showLogs();
    }
    const [nextProfile, nextLogs] = key ? await Promise.all([
      key === profileId ? profile : request(`/api/echo/${encodeURIComponent(key)}/ring`),
      logCursor === null && !paging ? fetchLogs(key) : null,
    ]) : [null, []];
    if (currentSession !== session || key !== picker.value) return;
    if (key !== profileId) {
      profileId = key;
      profile = nextProfile;
      if (profile) editor.load(profile);
    }
    if (nextLogs && logCursor === null && !paging) logs = nextLogs;
    showLogs();
    controls();
    byId("connection-error").hidden = true;
    byId("loading").hidden = true;
  } catch (error) {
    if (currentSession !== session) return;
    if (error.status === 401) showLogin();
    else {
      reachable = false;
      controls();
      byId("loading").hidden = true;
      byId("connection-error").hidden = false;
      feedback("connection-error", `Could not refresh. ${error.message}`);
    }
  } finally {
    refreshing = false;
  }
}

async function openWorkspace(userRole, signInRequired = true) {
  session++;
  role = userRole;
  login.hidden = true;
  signout.hidden = !signInRequired;
  workspace.hidden = false;
  await refresh();
}

login.addEventListener("submit", async event => {
  event.preventDefault();
  const button = login.querySelector("button");
  button.disabled = true;
  try {
    const { token, role: userRole } = await request("/api/auth/login", {
      method: "POST", body: Object.fromEntries(new FormData(login)),
    });
    if (token) localStorage.setItem("em_token", token);
    login.reset();
    feedback("login-error");
    await openWorkspace(userRole);
  } catch (error) {
    feedback("login-error", error.message);
  } finally {
    button.disabled = false;
  }
});

signout.addEventListener("click", async () => {
  try {
    await request("/api/auth/logout", { method: "POST" });
  } catch (error) {
    if (error.status !== 401) {
      feedback("connection-error", `Sign out failed. ${error.message}`);
      byId("connection-error").hidden = false;
      return;
    }
  }
  localStorage.removeItem("em_token");
  localStorage.removeItem("em_role");
  showLogin();
});

function action(target, resultId, run, eventType = "click") {
  byId(target).addEventListener(eventType, async event => {
    event.preventDefault();
    if (busy || device?.device_id !== picker.value) return;
    busy = true;
    controls();
    const current = session;
    feedback(resultId, "Sending…");
    try {
      const message = await run(encodeURIComponent(device.device_id));
      if (current === session) feedback(resultId, message);
    } catch (error) {
      if (current === session) feedback(resultId, error.message, true);
    } finally {
      busy = false;
      controls();
    }
  });
}

action("volume-form", "volume-result", async key => {
  await request(`/api/echo/${key}/volume`, {
    method: "PUT", body: { percent: byId("volume-input").valueAsNumber },
  });
  return "Volume command sent.";
}, "submit");
action("identify", "identify-result", async key => {
  await request(`/api/devices/${key}/identify`, { method: "POST" });
  return "Identify command sent.";
});
action("preview", "ring-result", async key => {
  await request(`/api/echo/${key}/preview`, { method: "POST", body: { colors: editor.colors() } });
  return "Preview sent for 3 seconds.";
});

for (const [button, getColors] of [["save", editor.colors], ["reset", () => null]]) {
  action(button, "ring-result", async key => {
    const { colors } = await request(`/api/echo/${key}/ring/${byId("phase").value}`, {
      method: "PUT", body: { colors: getColors() },
    });
    editor.saved(colors);
    return colors ? "Color saved." : "Default color restored.";
  });
}

function fetchLogs(key, before = null) {
  const query = new URLSearchParams({ limit: logLimit });
  if (before !== null) query.set("before", before);
  return request(`/api/devices/${encodeURIComponent(key)}/logs?${query}`);
}

async function pageLogs(older) {
  if (!picker.value || paging) return;
  const key = picker.value;
  const current = session;
  const before = older ? logs.at(-1)?.ts : null;
  if (before === undefined) return;
  paging = true;
  byId("older-logs").disabled = true;
  byId("latest-logs").disabled = true;
  feedback("log-result");
  try {
    const rows = await fetchLogs(key, before);
    if (session !== current || picker.value !== key) return;
    logCursor = before;
    logs = rows;
    showLogs();
    byId("activity-heading").scrollIntoView({ block: "start" });
  } catch (error) {
    feedback("log-result", error.message, true);
  } finally {
    paging = false;
    byId("older-logs").disabled = false;
    byId("latest-logs").disabled = false;
  }
}

byId("older-logs").addEventListener("click", () => pageLogs(true));
byId("latest-logs").addEventListener("click", () => pageLogs(false));

picker.addEventListener("change", () => {
  profile = null;
  profileId = null;
  device = null;
  controls();
  feedback("ring-result");
  feedback("identify-result");
  feedback("volume-result");
  feedback("log-result");
  refresh();
});
function showPage() {
  const pages = ["activity", "settings"];
  if (!voiceLink.hidden) pages.push("voice");
  const target = location.hash.slice(1);
  const page = pages.includes(target) ? target : "activity";
  for (const link of workspace.querySelectorAll("nav a")) {
    if (link.hash === `#${page}`) link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  }
  for (const id of ["activity", "settings", "voice"]) byId(id).hidden = page !== id;
  showVoiceSettings(page === "voice");
}

window.addEventListener("hashchange", showPage);
showPage();

try {
  const { role: userRole, signInRequired } = await request("/api/auth/me");
  await openWorkspace(userRole, signInRequired);
} catch (error) {
  if (error.status === 401) showLogin();
  else byId("loading").textContent = "Could not connect to the controller. Reload to try again.";
}
setInterval(refresh, 2500);
