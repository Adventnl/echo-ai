import { byId, element, properties, route } from "./view.js";

const perPage = 25;
const modes = { mock: "Test tone", chatgpt: "ChatGPT", realtime: "OpenAI Realtime", custom: "Custom" };
const number = new Intl.NumberFormat();

function connection(device) {
  return !device.approved ? "pending" : device.connected ? "online" : "offline";
}

export function deviceState(device, node = element("span", "", "state")) {
  const [text, tone] = !device.approved ? ["Pending approval", "warn"] :
    !device.connected ? ["Offline", "neutral"] : device.muted ? ["Mic muted", "warn"] :
    device.speaking ? ["Speaking", "active"] : device.thinking ? ["Thinking", "active"] :
    device.listening ? ["Listening", "active"] : ["Online", "good"];
  node.textContent = text;
  node.dataset.tone = tone;
  return node;
}

function voice(device, status) {
  if (!device.connected) return "—";
  if (device.muted) return "Muted";
  if (!Object.hasOwn(status.audio, device.device_id)) return "Unassigned";
  if (!status.core) return "Unavailable";
  return status.audio[device.device_id] ? "Ready" : "Waiting";
}

function deviceRow(device, status) {
  const link = element("a", device.label || device.device_id, "device-link");
  link.href = route("device", device.device_id);
  const row = element("tr");
  for (const value of [link, deviceState(device), element("span", device.ip || "—", "mono"),
    element("span", device.firmware_ver || "—", "mono"), element("span", voice(device, status))]) {
    row.insertCell().append(value);
  }
  return row;
}

export function fleetView() {
  const search = byId("device-search");
  const filter = byId("device-filter");
  const body = byId("fleet-rows");
  let devices = [];
  let status;
  let page = 0;
  let signature;

  function render() {
    if (!status) return;
    const query = search.value.trim().toLocaleLowerCase();
    const filtered = devices.filter(device =>
      (filter.value === "all" || connection(device) === filter.value) &&
      (!query || [device.label, device.device_id, device.ip, device.firmware_ver]
        .some(value => value?.toLocaleLowerCase().includes(query))));
    page = Math.min(page, Math.max(0, Math.ceil(filtered.length / perPage) - 1));
    const start = page * perPage;
    const visible = filtered.slice(start, start + perPage);
    const next = JSON.stringify(visible.map(device => [
      device.device_id, device.label, device.ip, device.firmware_ver, device.approved,
      device.connected, device.muted, device.speaking, device.thinking, device.listening, voice(device, status),
    ]));
    if (signature !== next) {
      const focused = body.contains(document.activeElement) && document.activeElement.getAttribute("href");
      body.replaceChildren(...visible.map(device => deviceRow(device, status)));
      if (focused) [...body.querySelectorAll("a")].find(link => link.getAttribute("href") === focused)?.focus();
      signature = next;
    }
    byId("fleet-table").hidden = !visible.length;
    byId("fleet-empty").hidden = Boolean(visible.length);
    byId("fleet-empty").textContent = devices.length ? "No devices match these filters." : "No devices. Pair or import an Echo to get started.";
    byId("fleet-pagination").hidden = !visible.length;
    byId("fleet-page-actions").hidden = filtered.length <= perPage;
    byId("fleet-range").textContent = filtered.length <= perPage ?
      `${number.format(filtered.length)} ${filtered.length === 1 ? "device" : "devices"}` :
      `${number.format(start + 1)}–${number.format(start + visible.length)} of ${number.format(filtered.length)} devices`;
    byId("fleet-prev").disabled = page === 0;
    byId("fleet-next").disabled = start + perPage >= filtered.length;
  }

  for (const [control, event] of [[search, "input"], [filter, "change"]]) {
    control.addEventListener(event, () => { page = 0; render(); });
  }
  for (const [id, movement] of [["fleet-prev", -1], ["fleet-next", 1]]) {
    byId(id).addEventListener("click", () => {
      page += movement;
      render();
      if (byId(id).disabled) byId(movement > 0 ? "fleet-prev" : "fleet-next").focus();
    });
  }

  return (nextDevices, nextStatus) => {
    devices = nextDevices;
    status = nextStatus;
    const count = { online: 0, offline: 0, pending: 0 };
    for (const device of devices) count[connection(device)]++;
    byId("fleet-total").textContent = number.format(devices.length);
    byId("fleet-online").textContent = number.format(count.online);
    byId("fleet-online").dataset.tone = count.online ? "good" : "";
    byId("fleet-offline").textContent = `${number.format(count.offline)} offline`;
    byId("fleet-pending").textContent = count.pending ? `${number.format(count.pending)} pending approval` : "";
    byId("fleet-core").textContent = status.core ? "Ready" : "Unavailable";
    byId("fleet-core").dataset.tone = status.core ? "good" : "warn";
    byId("fleet-provider").textContent = modes[status.mode] || modes.custom;
    render();
  };
}

function resource(name, value, max, text) {
  const row = element("div", "", "resource-line");
  const heading = element("div");
  heading.append(element("span", name), element("span", text ?? "—", "mono"));
  row.append(heading);
  if (Number.isFinite(value) && max > 0) {
    const meter = element("meter");
    meter.max = max;
    meter.value = value;
    meter.setAttribute("aria-label", name);
    row.append(meter);
  }
  return row;
}

const unit = (value, suffix) => value == null ? null : `${value}${suffix}`;
const capacity = (value, max) => value == null || max == null ? null : `${value} / ${max} MB`;

export function renderDeviceStatus(device, status) {
  const stats = device.stats || {};
  const volume = device.volume == null ? null : Math.round(device.volume * 100);
  const signal = unit(stats.wifiRssi, " dBm");
  const wakeModel = status.wakeModels?.[device.device_id];
  properties("telemetry", [
    ["Address", device.ip], ["Firmware", device.firmware_ver], ["Volume", unit(volume, "%")],
    ["Wake word", device.wake_word == null ? null : !device.wake_word ? "Off" :
      wakeModel?.startsWith("hey_jarvis") ? "Hey Jarvis" : wakeModel || "On"],
    ["Wi-Fi", stats.wifiSsid], ["Device ID", device.device_id],
    ...[
      ["Operating system", device.baseOs === "emos" ? "emOS" : device.baseOs === "fireos" ? "Fire OS" : device.baseOs],
      ["Kernel", [device.kernelRelease, device.kernelArch].filter(Boolean).join(" ")],
      ["Flash wear", device.health?.emmc?.text],
      ["Last boot", device.health?.bootAt ? new Date(device.health.bootAt * 1000).toLocaleString() : null],
    ].filter(([, value]) => Boolean(value)),
  ]);
  properties("network", [
    ["Network", stats.wifiSsid], ["Address", device.ip], ["Signal", signal],
    ["Transport", device.connected ? (device.linkTls ? "TLS" : "WebSocket") : null],
    ["Latency", unit(device.rttMs, " ms")],
  ]);
  properties("connection", [
    ["Voice", voice(device, status)], ["Wi-Fi signal", signal], ["Latency", unit(device.rttMs, " ms")],
    ["Temperature", unit(stats.cpuTempC, " °C")],
  ]);
  byId("resources").replaceChildren(
    resource("CPU", stats.cpuPct, 100, unit(stats.cpuPct, "%")),
    resource("Memory", stats.memUsedMb, stats.memTotalMb, capacity(stats.memUsedMb, stats.memTotalMb)),
    resource("Storage", stats.storageUsedMb, stats.storageTotalMb, capacity(stats.storageUsedMb, stats.storageTotalMb)),
  );
  const help = byId("device-help");
  help.textContent = !device.approved ? "Approve this device before connecting it." :
    !device.connected ? "Check the Echo’s power and Wi-Fi to reconnect." :
    !status.core ? "Check the voice service in the launcher output." :
    voice(device, status) === "Waiting" ? "Waiting for the device audio link." : "";
  help.hidden = !help.textContent;
}
