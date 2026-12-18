import { activityView, eventGroup, isVoice, warnings } from "./activity.js";
import { request } from "./controller.js";
import { byId, feedback } from "./view.js";

const date = new Intl.DateTimeFormat(undefined, { dateStyle: "full" });
const limit = 150;

export function historyView() {
  const renderActivity = activityView(byId);
  const range = byId("log-window");
  const filter = byId("log-filter");
  const newer = byId("latest-logs");
  const older = byId("older-logs");
  let view;
  let visit = 0;
  let busy = false;
  let ready = false;
  let rows = [];
  let cursors = [null];
  let dayStart;
  let weekStart;
  let more = false;

  function renderLogs() {
    const minimum = range.value === "today" ? dayStart : range.value === "week" ? weekStart : -Infinity;
    const inRange = rows.filter(entry => entry.ts >= minimum);
    const groups = Map.groupBy(inRange.filter(entry => filter.value === "all" ||
      (filter.value === "voice" ? isVoice(entry) : warnings.has(entry.level.toLowerCase()))),
    entry => date.format(entry.ts));
    byId("diagnostic-events").replaceChildren(...[...groups].map(([day, entries]) => eventGroup(day, entries)));
    byId("diagnostic-empty").textContent = !ready ? "" : groups.size ? "" :
      inRange.length ? "No matching events on this page." : "No events in this range.";
    const hasOlder = more && rows.at(-1)?.ts > minimum;
    byId("log-pages").hidden = !hasOlder && cursors.length === 1;
    byId("log-page-number").textContent = `Page ${cursors.length}`;
    newer.disabled = busy || cursors.length === 1;
    older.disabled = busy || !hasOlder;
  }

  async function load(nextCursors = cursors, reset = false) {
    if (!view) return;
    const version = ++visit;
    const { page, device } = view;
    const result = page === "logs" ? "log-result" : "activity-result";
    busy = true;
    if (reset) {
      rows = [];
      ready = false;
      more = false;
    }
    if (page === "logs") renderLogs();
    else if (reset) renderActivity([], device, null);
    if (reset || !ready) feedback(result, "Loading events…");
    const query = new URLSearchParams({ limit: limit + 1 });
    const before = nextCursors.at(-1);
    if (before !== null) query.set("before", before);
    try {
      const data = await request(`/api/devices/${encodeURIComponent(device)}/logs?${query}`);
      if (version !== visit) return;
      rows = data.filter(entry => Number.isFinite(entry.ts) && typeof entry.message === "string" &&
        typeof entry.level === "string" && typeof entry.source === "string");
      more = data.length > limit;
      rows = rows.slice(0, limit);
      ready = true;
      cursors = nextCursors;
      if (page === "activity") renderActivity(rows, device, null);
      feedback(result);
    } catch (error) {
      if (version === visit) feedback(result, error.message, true);
    } finally {
      if (version === visit) {
        busy = false;
        if (page === "logs") renderLogs();
      }
    }
  }

  function startRange() {
    const today = new Date();
    dayStart = today.setHours(0, 0, 0, 0);
    weekStart = today.setDate(today.getDate() - 6);
    cursors = [range.value === "older" ? weekStart : null];
    load(cursors, true);
  }

  range.addEventListener("change", startRange);
  filter.addEventListener("change", renderLogs);
  newer.addEventListener("click", () => { if (!busy) load(cursors.slice(0, -1)); });
  older.addEventListener("click", () => { if (!busy) load([...cursors, rows.at(-1).ts]); });
  setInterval(() => {
    if (view && !busy && cursors.length === 1 && cursors[0] === null) load();
  }, 10000);

  return (page, device) => {
    if (view?.page === page && view?.device === device) return;
    visit++;
    busy = false;
    view = device && ["activity", "logs"].includes(page) ? { page, device } : null;
    if (!view) return;
    if (page === "logs") startRange();
    else load([null], true);
  };
}
