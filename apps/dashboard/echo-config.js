import { request } from "./controller.js";
import { byId, current, element, route } from "./view.js";

const mainKeys = new Set([
  "eqBands", "responseLevel", "duckDb", "owwModel", "owwThreshold", "owwOnDevice",
  "micGainDb", "beamformingEnabled", "aecEnabled", "ledScene", "ledListenColor", "ledThinkColor",
  "buttonSingleTapEvent", "agcEnabled", "bleProxyEnabled", "bleProxyConnections",
  "sendspinEnabled", "sendspinUnpaired",
]);
const labels = {
  eqBands: "Equalizer (8 bands, dB)", owwModel: "Wake word model",
  owwThreshold: "Detection threshold", owwOnDevice: "Detect on device", owwSpeexNs: "Speex noise reduction",
  micGainDb: "Microphone gain (dB)", aecEnabled: "Echo cancellation", agcEnabled: "Automatic gain",
  ledScene: "Ring preset", ledListenColor: "Listening color", ledThinkColor: "Thinking color",
  vadThreshold: "Speech detection threshold", vadSpeechMs: "Speech gate (ms)", vadSilenceMs: "Silence gate (ms)",
  buttonSingleTapEvent: "Send event on button tap", bleProxyEnabled: "Bluetooth proxy",
  bleProxyConnections: "Allow Bluetooth connections", sendspinEnabled: "Sendspin player",
  sendspinUnpaired: "Allow unpaired playback",
};

function heading(title) {
  const header = element("header", "", "panel-header");
  header.append(element("h2", title));
  return header;
}

function field(key, value) {
  const title = labels[key] || key.replace(/([a-z])([A-Z])/g, "$1 $2").replace(/^./, c => c.toUpperCase());
  const label = element("label", title);
  const input = element("input");
  input.name = key;
  input.type = typeof value === "boolean" ? "checkbox" : typeof value === "number" ? "number" : "text";
  if (typeof value === "boolean") input.checked = value;
  else if (Array.isArray(value)) input.value = value.join(", ");
  else input.value = value;
  if (input.type === "number") {
    input.step = "any";
    input.required = true;
  }
  label.append(input);
  return { label, input, key, value };
}

function values(fields) {
  return Object.fromEntries(fields.map(({ input, key, value }) => {
    if (typeof value === "boolean") return [key, input.checked];
    if (typeof value === "number") return [key, input.valueAsNumber];
    if (!Array.isArray(value)) return [key, input.value.trim()];
    const parts = input.value.split(",").map(part => part.trim());
    if (parts.length !== value.length || parts.some(part => !part || !Number.isFinite(Number(part)))) {
      throw new Error("Enter eight comma-separated equalizer gains.");
    }
    return [key, parts.map(Number)];
  }));
}

function relevant(key, value) {
  return !["consolePassword", "controllerEndpoints"].includes(key) &&
    (["boolean", "number", "string"].includes(typeof value) || key === "eqBands" && Array.isArray(value));
}

export function configPanel(host, path, section, definition, { admin, fleet }) {
  const header = heading(definition.label);
  const body = element("div", "", "panel-body");
  const result = element("p", "", "feedback");
  result.setAttribute("role", "status");
  const retry = element("button", "Retry");
  retry.hidden = true;
  host.replaceChildren(header, body);
  body.append(result, retry);

  function report(message, failed = false) {
    result.textContent = message;
    result.dataset.error = failed;
  }

  function formFor(config, active) {
    const form = element("form", "", "config-form");
    const main = element("div", "", "config-fields");
    const advanced = element("div", "", "config-fields");
    const more = element("details");
    more.append(element("summary", "More settings"), advanced);
    const scope = element("input");
    scope.type = "checkbox";
    scope.checked = active;
    const scopeLabel = element("label", "", "inline");
    scopeLabel.append(scope, "Override fleet defaults");
    const fields = definition.keys.filter(key => relevant(key, config[key])).map(key => field(key, config[key]));
    for (const item of fields) (mainKeys.has(item.key) ? main : advanced).append(item.label);
    const save = element("button", "Save changes", "primary");
    const updateControls = busy => {
      scope.disabled = !admin || busy;
      save.disabled = !admin || busy;
      for (const item of fields) item.input.disabled = !admin || busy || (!fleet && !scope.checked);
    };
    if (!fleet) form.append(scopeLabel);
    if (main.childElementCount) form.append(main);
    if (advanced.childElementCount) form.append(more);
    if (admin) form.append(save);
    if (definition.label === "Advanced") {
      const link = element("a", "Open EchoMuse for console and controller access", "back-link");
      link.href = "/dashboard";
      const row = element("div");
      row.append(link);
      form.append(row);
    }
    scope.addEventListener("change", () => updateControls(false));
    updateControls(false);
    form.addEventListener("submit", async event => {
      event.preventDefault();
      if (save.disabled) return;
      updateControls(true);
      report("Saving…");
      try {
        const fresh = await request(path);
        const enabled = fleet || scope.checked;
        const changes = enabled ? values(fields.filter(({ input, value }) =>
          input.type === "checkbox" ? input.checked !== value :
            input.value !== (Array.isArray(value) ? value.join(", ") : String(value)))) : {};
        const body = { ...(fleet ? fresh : fresh.config), ...changes };
        if (!fleet) {
          const overrides = new Set(fresh.config_sections);
          if (enabled) overrides.add(section);
          else overrides.delete(section);
          body.config_sections = [...overrides];
        }
        await request(path, { method: "POST", body, timeout: 30000 });
        // Reload inherited values and the controller's validated representation.
        await load("Changes saved.");
      } catch (error) {
        report(error.message, true);
        updateControls(false);
      }
    });
    return form;
  }

  async function load(message = "") {
    retry.hidden = true;
    if (!message) report("Loading settings…");
    try {
      const data = await request(path);
      const form = formFor(fleet ? data : data.config, fleet || data.config_sections.includes(section));
      body.querySelector("form")?.remove();
      body.prepend(form);
      report(message);
    } catch (error) {
      body.querySelector("form")?.remove();
      report(error.message, true);
      retry.hidden = false;
    }
  }

  load();
  retry.addEventListener("click", () => load());
}

export function configNavigation(page, key, sections, category, fleetSection) {
  const nav = byId("settings-nav");
  for (const link of nav.querySelectorAll("[data-base]")) link.remove();
  for (const link of nav.querySelectorAll("[data-category]")) {
    link.href = route("settings", key, link.dataset.category);
    current(link, link.dataset.category === category);
  }
  const fleet = byId("fleet-config-nav");
  fleet.replaceChildren();
  for (const [name, { label }] of Object.entries(sections || {})) {
    const link = element("a", label === "Ring" ? "Ring defaults" : label);
    link.href = route("settings", key, name);
    link.dataset.base = "";
    current(link, category === name);
    nav.append(link);
    const global = element("a", label);
    global.href = route("fleet-settings", null, name);
    current(global, page === "fleet-settings" && fleetSection === name);
    fleet.append(global);
  }
}
