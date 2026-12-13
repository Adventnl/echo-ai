export function ringEditor(byId) {
  const diagram = byId("ring");
  const phase = byId("phase");
  const individual = byId("individual");
  const color = byId("color");
  let phases = {};
  let defaults = {};
  let draft = [];
  let selected = 0;
  let count = 12;
  let dots = [];

  function repaint() {
    dots.forEach((dot, index) => {
      dot.style.backgroundColor = individual.checked ? draft[index] : draft[0];
      dot.setAttribute("aria-pressed", String(individual.checked && selected === index));
    });
    byId("ring-center").textContent = individual.checked ? `LED ${selected + 1}` : "All LEDs";
    byId("color-label").textContent = individual.checked ? `LED ${selected + 1} color` : "Ring color";
    color.value = draft[individual.checked ? selected : 0];
  }

  function rebuild() {
    if (dots.length === count) return;
    dots.forEach(dot => dot.remove());
    dots = Array.from({ length: count }, (_, index) => {
      const angle = 2 * Math.PI * index / count;
      const dot = document.createElement("button");
      dot.style.left = `${50 + 40 * Math.sin(angle)}%`;
      dot.style.top = `${50 - 40 * Math.cos(angle)}%`;
      dot.setAttribute("aria-label", `LED ${index + 1}`);
      dot.addEventListener("click", () => {
        if (!individual.checked) draft.fill(draft[0]);
        selected = index;
        individual.checked = true;
        repaint();
        color.focus();
      });
      diagram.append(dot);
      return dot;
    });
  }

  function openPhase() {
    const stored = phases[phase.value] || defaults[phase.value] || ["#000000"];
    draft = Array.from({ length: count }, (_, index) => stored[index] ?? stored[0]);
    selected = 0;
    individual.checked = stored.length > 1;
    repaint();
  }

  phase.addEventListener("change", () => {
    byId("ring-result").textContent = "";
    openPhase();
  });
  individual.addEventListener("change", repaint);
  color.addEventListener("input", () => {
    if (individual.checked) draft[selected] = color.value;
    else draft.fill(color.value);
    repaint();
  });

  return {
    load(profile) {
      phases = profile.phases;
      defaults = profile.defaults || {};
      count = profile.count;
      rebuild();
      openPhase();
    },
    saved(colors) {
      phases[phase.value] = colors;
      if (!colors) openPhase();
    },
    colors: () => individual.checked ? draft.slice() : [draft[0]],
  };
}
