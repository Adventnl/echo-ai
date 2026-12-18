import { request } from "./controller.js";
import { configNavigation, configPanel } from "./echo-config.js";
import { echoNetwork } from "./echo-network.js";
import { byId, element, feedback, properties } from "./view.js";

function panel(title, body) {
  const section = element("section", "", "panel");
  const header = element("header", "", "panel-header");
  header.append(element("h2", title));
  section.append(header, body);
  return section;
}

function turnTable(days) {
  const wrapper = element("div", "", "table-wrap");
  const table = element("table");
  table.setAttribute("aria-label", "Voice turns by day");
  const header = table.createTHead().insertRow();
  for (const title of ["Day", "Turns", "Successful", "Median reply"]) {
    const cell = element("th", title);
    cell.scope = "col";
    header.append(cell);
  }
  const body = table.createTBody();
  const dates = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric" });
  for (const day of [...days].reverse()) {
    const row = body.insertRow();
    const when = new Date(`${day.date}T12:00:00`);
    for (const text of [Number.isNaN(+when) ? day.date || "—" : dates.format(when),
      day.turns, day.ok, day.total_ms_p50 == null ? "—" : `${(day.total_ms_p50 / 1000).toFixed(1)} s`]) {
      row.insertCell().textContent = text;
    }
  }
  wrapper.append(table);
  return wrapper;
}

function updatePanel(refresh) {
  const buttons = element("div", "", "actions panel-body");
  const check = element("button", "Check for updates");
  const update = element("button", "Update firmware", "primary");
  const rollback = element("button", "Roll back firmware");
  const os = element("button", "Update emOS");
  const details = element("dl", "", "properties");
  details.id = "release-details";
  const result = element("p", "", "panel-body feedback");
  result.id = "update-result";
  result.setAttribute("role", "status");
  const tools = element("a", "More EchoMuse tools", "back-link");
  tools.href = "/dashboard";
  buttons.append(check, update, rollback, os, tools);
  const body = element("div");
  body.append(details, buttons, result);
  byId("updates").append(panel("Software versions", body));
  let view = {};
  let visit = 0;
  let busy = false;
  let release;

  function render() {
    const { device, admin, reachable } = view;
    if (!device) return;
    const updating = device.update_in_progress || device.update_queued ||
      device.emos_update_in_progress || device.emos_update_queued;
    const writable = admin && reachable && !busy;
    check.disabled = !writable;
    update.disabled = !writable || !device.connected || updating || !device.firmware_update;
    rollback.disabled = !writable || !device.connected || updating || !device.firmware_previous;
    os.hidden = !device.emosVersion;
    os.disabled = !writable || !device.connected || updating || !device.emosUpdateAvailable;
    properties("release-details", [
      ["Installed firmware", device.firmware_ver], ["Available firmware", release?.version],
      ["Previous firmware", device.firmware_previous], ["emOS", device.emosVersion],
      ["Status", device.emos_update_error || device.update_error ||
        (updating ? device.emos_update_stage || "Update in progress" :
          device.firmware_update || device.emosUpdateAvailable ? "Update available" : "Idle")],
    ]);
  }

  async function run(path, options, message) {
    const current = visit;
    busy = true;
    render();
    feedback("update-result", "Working…");
    try {
      const data = await request(path, options);
      if (current !== visit) return;
      if (path.startsWith("/api/releases/")) release = data;
      feedback("update-result", message);
      refresh();
    } catch (error) {
      if (current === visit) feedback("update-result", error.message, true);
    } finally {
      if (current === visit) {
        busy = false;
        render();
      }
    }
  }

  check.addEventListener("click", () => run("/api/releases/check", { method: "POST", timeout: 30000 }, "Release information refreshed."));
  for (const [button, command] of [[update, "update"], [rollback, "rollback"], [os, "emos_update"]]) {
    button.addEventListener("click", () => {
      if (!window.confirm(`${button.textContent} for ${view.device.label || view.device.device_id}?`)) return;
      run(`/api/devices/${encodeURIComponent(view.device.device_id)}/${command}`, { method: "POST" },
        "Request accepted. This Echo may restart.");
    });
  }

  return next => {
    const old = view.device?.device_id;
    view = next;
    if (old !== next.device?.device_id) {
      visit++;
      release = undefined;
      busy = false;
      feedback("update-result");
      if (next.device) run("/api/releases/latest", {}, "");
    }
    render();
  };
}

export function echoMuseView(refresh) {
  const network = echoNetwork(refresh);
  const updates = updatePanel(refresh);
  const summary = byId("turn-summary");
  let navigation;
  let configuration;
  let activity;

  async function loadTurns(key) {
    summary.hidden = false;
    const body = element("dl", "", "properties");
    body.id = "turn-details";
    summary.replaceChildren(panel("Voice turns · Last 7 days", body));
    summary.firstElementChild.classList.remove("panel");
    const panelBody = body.parentElement;
    properties(body.id, [["Status", "Loading…"]]);
    try {
      const { days } = await request(`/api/devices/${encodeURIComponent(key)}/activity?days=7`);
      if (activity !== key || !body.isConnected) return;
      const total = days.reduce((sum, day) => sum + day.turns, 0);
      const succeeded = days.reduce((sum, day) => sum + day.ok, 0);
      const underruns = days.reduce((sum, day) => sum + day.underruns, 0);
      properties(body.id, [["Turns", total], ["Success rate", total ? `${Math.round(succeeded * 100 / total)}%` : "—"],
        ["Playback underruns", underruns]]);
      if (days.length) panelBody.append(turnTable(days));
    } catch (error) {
      if (activity === key && body.isConnected) properties(body.id, [["Status", error.message]]);
    }
  }

  return view => {
    const { page, device, category, section, sections, admin, reachable } = view;
    const key = device?.device_id;
    const fleet = page === "fleet-settings";
    const fleetSection = Object.hasOwn(sections || {}, section) ? section : Object.keys(sections || {})[0];
    const nextNav = JSON.stringify([page, key, category, fleetSection, Object.keys(sections || {})]);
    if (nextNav !== navigation) {
      navigation = nextNav;
      configNavigation(page, key, sections, category, fleetSection);
    }
    const group = fleet ? fleetSection : category;
    const configPath = fleet ? "/api/global/config" : key && `/api/devices/${encodeURIComponent(key)}/config`;
    const showConfig = configPath && Object.hasOwn(sections || {}, group);
    const nextConfig = showConfig ? JSON.stringify([configPath, group, admin]) : undefined;
    if (nextConfig !== configuration) {
      const host = byId(fleet ? "fleet-config" : "setting-upstream");
      configuration = nextConfig;
      if (showConfig) configPanel(host, configPath, group, sections[group], { admin, fleet });
    }
    network(view);
    updates({ device: sections && page === "updates" ? device : null, admin, reachable });
    const nextActivity = sections && page === "activity" ? key : undefined;
    if (nextActivity !== activity) {
      activity = nextActivity;
      summary.hidden = !activity;
      if (activity) loadTurns(activity);
    }
  };
}
