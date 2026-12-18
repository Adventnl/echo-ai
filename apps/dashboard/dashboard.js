import { request } from "./controller.js";
import { deviceSettings } from "./device-settings.js";
import { deviceState, fleetView, renderDeviceStatus } from "./fleet.js";
import { historyView } from "./history.js";
import { echoConsole } from "./echo-console.js";
import { echoMuseView } from "./echomuse.js";
import { voiceSettings } from "./voice-settings.js";
import { byId, current, feedback, route } from "./view.js";

const login = byId("login");
const signout = byId("signout");
const workspace = byId("workspace");
const renderFleet = fleetView();
const renderSettings = deviceSettings(refresh);
const renderHistory = historyView();
const renderEchoMuse = echoMuseView(refresh);
const renderConsole = echoConsole();
const showVoiceSettings = voiceSettings(byId);
const devicePages = ["device", "settings", "activity", "logs", "updates", "console"];
const defaultCategories = ["speaker", "ring", "network"];
let devices = [];
let selected;
let status;
let role;
let reachable = false;
let refreshing = false;
let session = 0;
let lastStatus;

function showPage(moveFocus = false) {
  const [target, search] = location.hash.slice(1).split("?");
  if (target === "content") return;
  const query = new URLSearchParams(search);
  const key = query.get("device");
  const sections = status?.echoMuseSections;
  const voice = Boolean(status?.chatGptModelSettings);
  const valid = ["overview", "devices", ...devicePages];
  if (sections) valid.push("fleet-settings");
  if (voice) valid.push("voice");
  const allowed = target === "console" ? sections && role === "admin" : target !== "updates" || sections;
  const page = valid.includes(target) && allowed ? target : "overview";
  const scoped = devicePages.includes(page);
  const device = key ? devices.find(item => item.device_id === key) :
    devices.find(item => item.device_id === selected) ||
    devices.find(item => item.connected && item.approved) || devices[0];
  selected = device?.device_id;
  const fleet = page === "overview" || page === "devices";
  const section = query.get("section");
  const category = page === "settings" ?
    (defaultCategories.includes(section) || Object.hasOwn(sections || {}, section) ? section : "speaker") : null;

  byId("fleet").hidden = !fleet;
  byId("fleet-summary").hidden = page !== "overview";
  byId("fleet-title").textContent = page === "devices" ? "Devices" : "Overview";
  byId("inventory-heading").textContent = page === "devices" ? "Inventory" : "Devices";
  byId("device-shell").hidden = !scoped;
  byId("device-nav").hidden = !device;
  byId("voice").hidden = page !== "voice";
  byId("voice-link").hidden = !voice;
  byId("fleet-settings").hidden = page !== "fleet-settings";
  byId("fleet-settings-link").hidden = !sections;
  for (const tab of devicePages) byId(tab).hidden = !device || tab !== page;
  for (const link of byId("device-nav").querySelectorAll("a")) {
    link.hidden = (link.dataset.tab === "updates" && !sections) ||
      (link.dataset.tab === "console" && (!sections || role !== "admin"));
    link.href = route(link.dataset.tab, selected);
    current(link, page === link.dataset.tab);
  }
  for (const link of document.querySelectorAll(".sidebar a")) {
    const name = link.dataset.page;
    if (["activity", "logs"].includes(name)) link.href = route(name, selected);
    current(link, page === name || (name === "devices" && scoped && !["activity", "logs"].includes(page)));
  }

  byId("device-name").textContent = device ? device.label || device.device_id :
    page === "logs" ? "Diagnostics" : page === "activity" ? "Activity" : "Device";
  byId("device-state").hidden = !device;
  byId("identify").hidden = !device || !scoped;
  byId("device-empty").hidden = Boolean(device);
  byId("device-empty").textContent = !status ? "Loading devices…" :
    key ? "Device unavailable. Choose a device from the inventory." : "Pair or import an Echo to see device data.";
  if (device && scoped) {
    deviceState(device, byId("device-state"));
    const snapshot = JSON.stringify([device, status.core, status.audio, status.wakeModels]);
    if (snapshot !== lastStatus) {
      renderDeviceStatus(device, status);
      lastStatus = snapshot;
    }
  }
  for (const item of defaultCategories) byId(`setting-${item}`).hidden = item !== category;
  byId("setting-upstream").hidden = !category || defaultCategories.includes(category);
  renderSettings({ device: scoped ? device : null, admin: role === "admin", reachable, category, sections });
  renderEchoMuse({ page, device: scoped ? device : null, category, section, sections, admin: role === "admin", reachable });
  renderConsole({ page, device, sections, admin: role === "admin", reachable });
  renderHistory(page, scoped ? selected : null);
  showVoiceSettings(page === "voice" && Boolean(role));

  if (moveFocus) {
    const selector = fleet ? "#fleet-title" : scoped ? "#device-name" : `#${page} h1`;
    document.querySelector(selector)?.focus({ preventScroll: true });
    window.scrollTo(0, 0);
  }
}

function showLogin() {
  session++;
  role = null;
  status = null;
  devices = [];
  selected = null;
  lastStatus = null;
  workspace.hidden = true;
  signout.hidden = true;
  byId("loading").hidden = true;
  login.hidden = false;
  showPage();
}

async function refresh() {
  if (refreshing || !role) return;
  refreshing = true;
  const currentSession = session;
  try {
    const [nextDevices, nextStatus] = await Promise.all([request("/api/devices"), request("/api/echo/status")]);
    if (currentSession !== session) return;
    devices = nextDevices;
    status = nextStatus;
    reachable = true;
    renderFleet(devices, status);
    byId("connection-error").hidden = true;
  } catch (error) {
    if (currentSession !== session) return;
    if (error.status === 401) showLogin();
    else {
      reachable = false;
      byId("connection-error").hidden = false;
      feedback("connection-error", `Could not refresh the dashboard. ${error.message}`, true);
    }
  } finally {
    refreshing = false;
    if (currentSession === session) {
      byId("loading").hidden = true;
      showPage();
    } else if (role) refresh();
  }
}

function openWorkspace(userRole, signInRequired = true) {
  session++;
  role = userRole;
  login.hidden = true;
  signout.hidden = !signInRequired;
  workspace.hidden = false;
  refresh();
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
    openWorkspace(userRole);
  } catch (error) {
    feedback("login-error", error.message, true);
  } finally {
    button.disabled = false;
  }
});

signout.addEventListener("click", async () => {
  try {
    await request("/api/auth/logout", { method: "POST" });
  } catch (error) {
    if (error.status !== 401) {
      feedback("connection-error", `Sign out failed. ${error.message}`, true);
      byId("connection-error").hidden = false;
      return;
    }
  }
  localStorage.removeItem("em_token");
  localStorage.removeItem("em_role");
  showLogin();
});

document.querySelector(".skip").addEventListener("click", event => {
  event.preventDefault();
  byId("content").focus();
});
window.addEventListener("hashchange", () => showPage(true));
document.addEventListener("visibilitychange", () => { if (!document.hidden) refresh(); });

try {
  const { role: userRole, signInRequired } = await request("/api/auth/me");
  openWorkspace(userRole, signInRequired);
} catch (error) {
  if (error.status === 401) showLogin();
  else byId("loading").textContent = "Could not connect to the controller. Reload to try again.";
}
let ticks = 0;
setInterval(() => {
  ticks++;
  if (!document.hidden && (devices.length < 250 || ticks % 4 === 0)) refresh();
}, 2500);
