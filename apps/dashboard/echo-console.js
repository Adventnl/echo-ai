// Terminal framing adapted from EchoMuse (MIT). See integrations/echomuse-controller-bridge/LICENSE-EchoMuse.
import { byId, element, feedback } from "./view.js";

const vendor = "/static/vendor/";
let terminalAssets;

function script(name) {
  return new Promise((resolve, reject) => {
    const node = element("script");
    node.src = vendor + name;
    node.onload = resolve;
    node.onerror = () => { node.remove(); reject(new Error("Could not load the terminal. Try again.")); };
    document.head.append(node);
  });
}

function loadTerminal() {
  if (!terminalAssets) {
    const styles = element("link");
    styles.rel = "stylesheet";
    styles.href = vendor + "xterm.css";
    document.head.append(styles);
    terminalAssets = Promise.all([script("xterm.js"), script("addon-fit.js")]).catch(error => {
      styles.remove();
      terminalAssets = undefined;
      throw error;
    });
  }
  return terminalAssets;
}

function openTerminal(node, id, disconnected) {
  const terminal = new window.Terminal({
    fontSize: 13, fontFamily: "ui-monospace, Menlo, monospace", scrollback: 1000,
    theme: { background: "#22201f", foreground: "#f8f5f1", cursor: "#ff9650" },
  });
  const fit = new window.FitAddon.FitAddon();
  terminal.loadAddon(fit);
  terminal.open(node);
  const address = new URL(`/api/devices/${encodeURIComponent(id)}/shell`, location.origin);
  address.protocol = location.protocol === "https:" ? "wss:" : "ws:";
  const token = localStorage.getItem("em_token");
  if (token) address.searchParams.set("token", token);
  const socket = new WebSocket(address);
  socket.binaryType = "arraybuffer";
  let pty;
  let line = "";
  let connected = false;
  const resize = () => {
    if (pty && socket.readyState === WebSocket.OPEN) {
      const frame = new DataView(new ArrayBuffer(5));
      frame.setUint8(0, 1);
      frame.setUint16(1, terminal.cols);
      frame.setUint16(3, terminal.rows);
      socket.send(frame);
    }
  };
  socket.onmessage = ({ data }) => {
    if (typeof data !== "string") return terminal.write(new Uint8Array(data));
    try {
      const metadata = JSON.parse(data);
      if (metadata.type === "shell_meta") {
        pty = metadata.pty;
        resize();
        return;
      }
    } catch { /* Terminal output is usually plain text. */ }
    terminal.write(data);
  };
  socket.onopen = () => { connected = true; };
  socket.onclose = () => disconnected(connected ? "Console disconnected." : "Could not connect. Check that the Echo is online and idle.");
  terminal.onResize(resize);
  terminal.onData(data => {
    if (socket.readyState !== WebSocket.OPEN || pty === undefined) return;
    if (pty) {
      const encoded = new TextEncoder().encode(data);
      const frame = new Uint8Array(encoded.length + 1);
      frame.set(encoded, 1);
      socket.send(frame);
      return;
    }
    for (const char of data) {
      if (char === "\r") {
        socket.send(line + "\n");
        terminal.write("\r\n");
        line = "";
      } else if (char === "\x03") {
        socket.send(char);
        terminal.write("^C\r\n");
        line = "";
      } else if (char === "\x7f" && line) {
        terminal.write("\b \b");
        line = line.slice(0, -1);
      } else if (char >= " " && line.length < 4096) {
        terminal.write(char);
        line += char;
      }
    }
  });
  const observer = new ResizeObserver(() => fit.fit());
  observer.observe(node);
  fit.fit();
  terminal.focus();
  return () => {
    observer.disconnect();
    socket.onclose = null;
    socket.close();
    terminal.dispose();
  };
}

export function echoConsole() {
  const start = byId("console-connect");
  const stop = byId("console-disconnect");
  const display = byId("console-terminal");
  let target;
  let capable = false;
  let visit = 0;
  let dispose;
  let opening = false;
  function close(message = "") {
    visit++;
    opening = false;
    dispose?.();
    dispose = undefined;
    display.hidden = true;
    stop.hidden = true;
    start.disabled = !capable;
    feedback("console-result", message, Boolean(message));
  }
  start.addEventListener("click", async () => {
    const attempt = ++visit;
    start.disabled = true;
    opening = true;
    feedback("console-result", "Connecting…");
    try {
      await loadTerminal();
      if (attempt !== visit) return;
      opening = false;
      display.hidden = false;
      stop.hidden = false;
      dispose = openTerminal(display, target, close);
      feedback("console-result");
    } catch (error) {
      if (attempt === visit) close(error.message);
    }
  });
  stop.addEventListener("click", () => { close(); start.focus(); });

  return ({ page, sections, device, admin, reachable }) => {
    const next = page === "console" && sections && admin ? device?.device_id : undefined;
    capable = Boolean(next && reachable && device.connected);
    if (next !== target || (!capable && (dispose || opening))) close();
    if (!dispose && !opening) start.disabled = !capable;
    target = next;
  };
}
