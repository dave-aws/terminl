import { FitAddon } from "@xterm/addon-fit";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { WebglAddon } from "@xterm/addon-webgl";
import { Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import "./style.css";
import { PtySession } from "./pty";

const container = document.getElementById("terminal")!;

const term = new Terminal({
  allowProposedApi: true, // required by the unicode11 addon
  fontFamily: '"Cascadia Code", "Cascadia Mono", Consolas, monospace',
  fontSize: 14,
  cursorBlink: true,
  scrollback: 10_000,
  theme: {
    background: "#0c0c0f",
    foreground: "#d8d8e0",
    cursor: "#e6e6ea",
    selectionBackground: "#3a3d5c",
  },
});

const fit = new FitAddon();
term.loadAddon(fit);
term.loadAddon(new Unicode11Addon());
term.unicode.activeVersion = "11";
term.open(container);

// GPU rendering; fall back to the DOM renderer if WebGL is unavailable or the context is lost.
try {
  const webgl = new WebglAddon();
  webgl.onContextLoss(() => webgl.dispose());
  term.loadAddon(webgl);
} catch (err) {
  console.warn("WebGL renderer unavailable, using DOM renderer", err);
}

fit.fit();
term.focus();

// Input is registered before the shell starts: ConPTY's startup cursor query
// can be answered by xterm.js before spawn() resolves, and that reply must not
// be lost or the shell never starts. Operations queue until the session exists
// and then run strictly in order.
type Op = (s: PtySession) => Promise<void>;
let session: PtySession | undefined;
const pending: Op[] = [];
let chain: Promise<void> = Promise.resolve();

function run(op: Op): void {
  if (!session) {
    pending.push(op);
    return;
  }
  const s = session;
  chain = chain.then(() => op(s)).catch((err) => console.error("terminal I/O failed:", err));
}

term.onData((data) => run((s) => s.write(data)));
term.onBinary((data) => run((s) => s.writeBinary(data)));
term.onResize(({ cols, rows }) => run((s) => s.resize(cols, rows)));
new ResizeObserver(() => fit.fit()).observe(container);

async function start(): Promise<void> {
  await PtySession.reset();
  session = await PtySession.spawn(term.cols, term.rows, {
    onOutput: (data, done) => term.write(data, done),
    onExit: (code) => {
      term.write(`

[2m[process exited with code ${code}][0m

`);
    },
  });
  for (const op of pending.splice(0)) run(op);
}

start().catch((err) => {
  term.write(`[31mFailed to start shell: ${String(err)}[0m

`);
});
