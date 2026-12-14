const date = new Intl.DateTimeFormat(undefined, { dateStyle: "medium" });
const hour = new Intl.DateTimeFormat(undefined, { hour: "numeric" });
const clock = new Intl.DateTimeFormat(undefined, { timeStyle: "medium" });
const shortDate = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric" });
const warnings = new Set(["warn", "warning", "error", "critical"]);

function bucket(timestamp, unit) {
  const value = new Date(timestamp);
  if (unit === "day") return value.setHours(0, 0, 0, 0);
  // Subtract elapsed minutes so repeated local hours remain distinct.
  return timestamp - value.getMinutes() * 60_000 - value.getSeconds() * 1000 - value.getMilliseconds();
}

function previous(timestamp, unit) {
  if (unit === "hour") return timestamp - 3_600_000;
  const value = new Date(timestamp);
  return value.setDate(value.getDate() - 1);
}

function describe(timestamp, unit) {
  return unit === "day" ? date.format(timestamp) : `${date.format(timestamp)} · ${hour.format(timestamp)}`;
}

function isVoice(entry) {
  return ["echo-ai", "voice-reply", "voice-transcript"].includes(entry.source) ||
    /wake[ -]?word/i.test(entry.message);
}

function eventRow(entry) {
  const row = document.createElement("li");
  const stamp = document.createElement("time");
  const source = document.createElement("span");
  const message = document.createElement("p");
  const reply = entry.source === "voice-reply";
  const transcript = entry.source === "voice-transcript";
  const level = entry.level.toLowerCase();
  row.className = "event";
  row.dataset.kind = transcript ? "transcript" : reply ? "reply" : warnings.has(level) ? level : "info";
  stamp.dateTime = new Date(entry.ts).toISOString();
  stamp.textContent = clock.format(entry.ts);
  source.textContent = transcript ? "You said" : reply ? "ChatGPT reply" :
    level === "error" || level === "critical" ? "Error" :
    warnings.has(level) ? "Warning" : isVoice(entry) ? "Voice" : entry.source;
  message.textContent = entry.message;
  row.append(stamp, source, message);
  return row;
}

export function activityView(byId) {
  const chart = byId("log-chart");
  let selected = null;
  let anchor = null;
  let earlier;
  let later;
  let entries = [];
  let view;
  let signature;

  function render() {
    const unit = byId("log-period").value;
    const filter = byId("log-filter").value;
    const visible = entries.filter(entry => Number.isFinite(entry.ts) &&
      (filter === "all" || (filter === "voice" ? isVoice(entry) : warnings.has(entry.level.toLowerCase()))));
    const groups = new Map();
    for (const entry of visible) {
      const period = bucket(entry.ts, unit);
      if (!groups.has(period)) groups.set(period, []);
      groups.get(period).push(entry);
    }
    const keys = [...groups.keys()].sort((a, b) => a - b);
    const newest = keys.at(-1);
    if (anchor !== null && !groups.has(anchor)) anchor = null;
    const end = anchor ?? newest;
    const periods = [];
    const length = unit === "day" ? 7 : 12;
    if (groups.size) {
      for (let cursor = end, index = 0; index < length; index++, cursor = previous(cursor, unit)) {
        periods.unshift(cursor);
      }
    }
    earlier = keys.findLast(period => period < periods[0]);
    const next = keys.findIndex(period => period > end);
    const after = keys.slice(next);
    later = next < 0 ? undefined : after.findLast(period => {
      let start = period;
      for (let index = 1; index < length; index++) start = previous(start, unit);
      return start <= after[0];
    });
    if (!periods.includes(selected)) selected = null;
    const largest = Math.max(1, ...periods.map(period => groups.get(period)?.length || 0));
    const focus = chart.contains(document.activeElement) ? document.activeElement.dataset.period : null;
    chart.replaceChildren(...periods.map((period, index) => {
      const count = groups.get(period)?.length || 0;
      const button = document.createElement("button");
      const label = document.createElement("span");
      const bar = document.createElement("span");
      button.dataset.period = period;
      button.title = `${describe(period, unit)} · ${count} ${count === 1 ? "event" : "events"}`;
      button.setAttribute("aria-label", button.title);
      button.setAttribute("aria-pressed", String(period === selected));
      button.disabled = count === 0;
      bar.className = "chart-bar";
      bar.style.setProperty("--height", `${100 * count / largest}%`);
      label.className = "chart-label";
      if (unit === "day" || index % 2 === 0) label.textContent = unit === "day" ? shortDate.format(period) : hour.format(period);
      button.append(bar, label);
      button.addEventListener("click", () => {
        selected = selected === period ? null : period;
        render();
      });
      return button;
    }));
    if (focus !== null) chart.querySelector(`[data-period="${focus}"]`)?.focus();
    chart.hidden = !periods.length;
    byId("earlier-chart").hidden = earlier === undefined;
    byId("later-chart").hidden = later === undefined;
    byId("chart-range").textContent = periods.length ? `${describe(periods[0], unit)} – ${describe(end, unit)}` : "";
    byId("clear-period").hidden = selected === null;
    byId("event-heading").textContent = selected === null ? "Events" : describe(selected, unit);
    byId("log-message").textContent = visible.length ? "" :
      view[0] ? "No events match this view." : "Select a device to see its activity.";
    const sections = [...groups].filter(([period]) => selected === null || selected === period);
    byId("logs").replaceChildren(...sections.map(([period, rows]) => {
      const section = document.createElement("section");
      const title = document.createElement("h3");
      const list = document.createElement("ul");
      title.textContent = `${describe(period, unit)} · ${rows.length}`;
      title.hidden = selected !== null;
      list.append(...rows.map(eventRow));
      section.append(title, list);
      return section;
    }));
  }

  for (const control of ["log-period", "log-filter", "clear-period"]) {
    byId(control).addEventListener(control === "clear-period" ? "click" : "change", () => {
      selected = null;
      if (control !== "clear-period") anchor = null;
      render();
      if (control === "clear-period") byId("log-period").focus();
    });
  }

  for (const [id, getAnchor] of [["earlier-chart", () => earlier], ["later-chart", () => later]]) {
    const button = byId(id);
    button.addEventListener("click", () => {
      anchor = getAnchor();
      selected = null;
      render();
      if (button.hidden) chart.querySelector("button:enabled")?.focus();
    });
  }

  return function update(rows, deviceId, cursor) {
    const next = JSON.stringify([deviceId, cursor, rows]);
    if (next === signature) return;
    if (view?.[0] !== deviceId || view?.[1] !== cursor) {
      selected = null;
      anchor = null;
    }
    signature = next;
    entries = rows;
    view = [deviceId, cursor];
    render();
  };
}
