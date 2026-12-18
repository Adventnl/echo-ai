import { request } from "./controller.js";
import { ringEditor } from "./ring.js";
import { byId, feedback } from "./view.js";

export function deviceSettings(refresh) {
  const editor = ringEditor(byId);
  const volume = byId("volume-input");
  let view = {};
  let profile;
  let profileId;
  let profileRequest;
  let volumeId;
  let busy = false;
  let identity = 0;

  function controls() {
    const { device, admin, reachable, sections } = view;
    const writable = reachable && admin && !busy;
    const live = writable && Boolean(device?.connected);
    const editable = writable && device?.approved && profile?.supported;
    for (const id of ["save", "reset", "color", "individual", "phase"]) byId(id).disabled = !editable;
    for (const dot of byId("ring").querySelectorAll("button")) dot.disabled = !editable;
    byId("preview").disabled = !editable || !live || device.muted ||
      device.listening || device.thinking || device.speaking;
    byId("identify").disabled = !live || device?.identifyRingCapable === false;
    byId("approve").hidden = !sections || !admin || !device || device.approved;
    byId("approve").disabled = !writable;
    volume.disabled = byId("volume-save").disabled = !live;
  }

  function action(id, result, run, type = "click") {
    byId(id).addEventListener(type, async event => {
      event.preventDefault();
      if (busy || !view.device || !view.reachable || !view.admin) return;
      busy = true;
      const current = identity;
      const device = view.device;
      controls();
      feedback(result, "Sending…");
      try {
        const message = await run(encodeURIComponent(device.device_id), device);
        if (current === identity) feedback(result, message);
        refresh();
      } catch (error) {
        if (current === identity) feedback(result, error.message, true);
      } finally {
        busy = false;
        controls();
      }
    });
  }

  action("volume-form", "volume-result", async key => {
    await request(`/api/echo/${key}/volume`, { method: "PUT", body: { percent: volume.valueAsNumber } });
    return "Volume command sent.";
  }, "submit");
  action("identify", "identify-result", async key => {
    await request(`/api/devices/${key}/identify`, { method: "POST" });
    return "Identify command sent.";
  });
  action("approve", "identify-result", async (key, device) => {
    const label = window.prompt("Device name", device.label || device.device_id)?.trim();
    if (!label) return "";
    await request(`/api/devices/${key}/approve`, { method: "POST", body: { label } });
    return "Device approved.";
  });
  action("preview", "ring-result", async key => {
    await request(`/api/echo/${key}/preview`, { method: "POST", body: { colors: editor.colors() } });
    return "Preview sent for 3 seconds.";
  });

  for (const [button, getColors] of [["save", editor.colors], ["reset", () => null]]) {
    action(button, "ring-result", async key => {
      const current = identity;
      const { colors } = await request(`/api/echo/${key}/ring/${byId("phase").value}`, {
        method: "PUT", body: { colors: getColors() },
      });
      if (current === identity) editor.saved(colors);
      return colors ? "Color saved." : "Default color restored.";
    });
  }

  async function loadRing(key) {
    const current = identity;
    const pending = request(`/api/echo/${encodeURIComponent(key)}/ring`);
    profileRequest = pending;
    feedback("ring-result", "Loading ring settings…");
    try {
      const data = await pending;
      if (current !== identity) return;
      profile = data;
      profileId = key;
      editor.load(data);
      feedback("ring-result", data.supported ? "" : "Ring controls are unavailable for this device.");
    } catch (error) {
      if (current === identity) feedback("ring-result", error.message, true);
    } finally {
      if (pending === profileRequest) profileRequest = null;
      controls();
    }
  }

  return next => {
    const device = next.device;
    const id = device?.device_id;
    if (id !== view.device?.device_id) {
      identity++;
      profile = profileId = profileRequest = null;
      feedback("ring-result");
      feedback("identify-result");
      feedback("volume-result");
    }
    view = next;
    if (volumeId !== id || (!volume.value && device?.volume != null)) {
      volumeId = id;
      volume.value = device?.volume == null ? "" : Math.round(device.volume * 100);
    }
    if (next.category === "ring" && id && id !== profileId && !profileRequest && next.reachable) loadRing(id);
    controls();
  };
}
