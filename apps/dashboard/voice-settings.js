import { request } from "./controller.js";

export function voiceSettings(byId) {
  const path = "/api/echo/chatgpt-model";
  const form = byId("model-form");
  const input = byId("chatgpt-model");
  const save = byId("model-save");
  const retry = byId("model-retry");
  const status = byId("model-result");
  let active = false;
  let visit = 0;
  let pendingSave;

  function feedback(message, error = false) {
    status.textContent = message;
    status.dataset.error = error;
  }

  async function load() {
    const current = ++visit;
    form.hidden = true;
    retry.hidden = true;
    feedback("Loading model…");
    try {
      await pendingSave?.catch(() => {});
      if (current !== visit) return;
      const { model } = await request(path);
      if (current !== visit) return;
      input.value = model;
      input.readOnly = false;
      save.disabled = false;
      form.hidden = false;
      feedback("");
    } catch (error) {
      if (current !== visit) return;
      feedback(error.message, true);
      retry.hidden = false;
    }
  }

  retry.addEventListener("click", load);
  form.addEventListener("submit", async event => {
    event.preventDefault();
    if (save.disabled) return;
    const current = visit;
    save.disabled = true;
    input.readOnly = true;
    feedback("Saving model…");
    pendingSave = request(path, { method: "PUT", body: { model: input.value.trim() } });
    try {
      const { model } = await pendingSave;
      if (current !== visit) return;
      input.value = model;
      feedback("Model saved.");
    } catch (error) {
      if (current === visit) feedback(error.message, true);
    } finally {
      pendingSave = undefined;
      if (current === visit) {
        save.disabled = false;
        input.readOnly = false;
      }
    }
  });

  return visible => {
    if (visible === active) return;
    active = visible;
    if (active) load();
    else visit++;
  };
}
