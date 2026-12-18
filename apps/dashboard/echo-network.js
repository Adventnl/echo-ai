import { request } from "./controller.js";
import { byId, feedback } from "./view.js";

export function echoNetwork(refresh) {
  const scan = byId("wifi-scan");
  const form = byId("wifi-form");
  const results = byId("wifi-results");
  const ssid = byId("wifi-ssid");
  const pass = byId("wifi-pass");
  let view = {};
  let version = 0;
  let busy = false;
  let networks = [];

  function controls() {
    const device = view.device;
    const available = view.sections && view.admin && device?.approved;
    byId("wifi-tools").hidden = !available;
    const disabled = !available || !view.reachable || !device?.connected || busy || Boolean(device?.wifi?.pending);
    scan.disabled = disabled;
    results.disabled = disabled;
    for (const field of form.elements) field.disabled = disabled;
    const pending = device?.wifi?.pending;
    const result = device?.wifi?.last_result;
    feedback("wifi-state", pending ? `Switching to ${pending.ssid}…` :
      result ? (result.ok ? `Connected to ${result.ssid}.` : result.error || "Could not switch networks.") : "",
    Boolean(!pending && result && !result.ok));
  }

  async function run(path, body, message, update, timeout) {
    busy = true;
    const expected = version;
    controls();
    feedback("wifi-result", message);
    try {
      const data = await request(`/api/devices/${encodeURIComponent(view.device.device_id)}/wifi${path}`,
        { method: "POST", body, timeout });
      if (expected === version) update(data);
    } catch (error) {
      if (expected === version) feedback("wifi-result", error.message, true);
    } finally {
      if (expected === version) {
        busy = false;
        controls();
      }
    }
  }

  scan.addEventListener("click", () => run("/scan", {}, "Scanning…", data => {
    networks = data.networks || [];
    results.replaceChildren(new Option("Choose a network", ""), ...networks.map((network, index) =>
      new Option(network.ssid || "Hidden network", String(index))));
    results.hidden = !networks.length;
    feedback("wifi-result", networks.length ? "" : "The Echo found no visible networks.");
  }, 23000));
  results.addEventListener("change", () => {
    ssid.value = networks[results.value]?.ssid || "";
    ssid.focus();
  });
  form.addEventListener("submit", event => {
    event.preventDefault();
    if (busy || scan.disabled) return;
    const network = networks[results.value];
    const body = { ssid: ssid.value, psk: pass.value };
    if (network?.ssid === body.ssid && network.ssid_hex) body.ssid_hex = network.ssid_hex;
    if (!window.confirm(`Switch this Echo to ${body.ssid}?`)) return;
    run("", body, "Sending…", () => {
      pass.value = "";
      feedback("wifi-result", "Network switch requested.");
      refresh();
    });
  });

  return next => {
    if (view.device?.device_id !== next.device?.device_id || view.category !== next.category) {
      version++;
      busy = false;
      networks = [];
      results.hidden = true;
      results.replaceChildren();
      form.reset();
      feedback("wifi-result");
    }
    view = next;
    controls();
  };
}
