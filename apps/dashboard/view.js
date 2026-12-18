export const byId = id => document.getElementById(id);

export function element(tag, text = "", className = "") {
  const node = document.createElement(tag);
  node.textContent = text;
  if (className) node.className = className;
  return node;
}

export function feedback(id, message = "", failed = false) {
  const node = byId(id);
  node.textContent = message;
  node.dataset.error = failed;
}

export function route(page, device, section) {
  const query = new URLSearchParams();
  if (device) query.set("device", device);
  if (section) query.set("section", section);
  return query.size ? `#${page}?${query}` : `#${page}`;
}

export function properties(id, pairs) {
  byId(id).replaceChildren(...pairs.map(([name, value]) => {
    const row = element("div");
    row.append(element("dt", name), element("dd", value ?? "—"));
    return row;
  }));
}

export function current(link, selected) {
  if (selected) link.setAttribute("aria-current", "page");
  else link.removeAttribute("aria-current");
}
