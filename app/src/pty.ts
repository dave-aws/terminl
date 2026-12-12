import { Channel, invoke } from "@tauri-apps/api/core";

/** Frame tags; must match app/src-tauri/src/pty.rs. */
const FRAME_OUTPUT = 0;
const FRAME_EXIT = 1;

/** Largest input chunk in UTF-16 code units: at most 3 UTF-8 bytes each, under the 64 KiB limit. */
const MAX_INPUT_CHUNK = 16_000;

export interface PtyCallbacks {
  /** Process output. Call `done` once it has been processed, for flow control. */
  onOutput: (data: Uint8Array, done: () => void) => void;
  /** The process exited. Always after the last output. */
  onExit: (code: number) => void;
}

/** Split text into chunks without breaking surrogate pairs. */
function chunks(text: string): string[] {
  if (text.length <= MAX_INPUT_CHUNK) return [text];
  const out: string[] = [];
  let cur = "";
  for (const ch of text) {
    if (cur.length + ch.length > MAX_INPUT_CHUNK) {
      out.push(cur);
      cur = "";
    }
    cur += ch;
  }
  if (cur) out.push(cur);
  return out;
}

/** A shell session running in a pseudo-console on the Rust side. */
export class PtySession {
  private constructor(readonly id: number) {}

  /** End sessions left over from before a page reload. Call once per page load. */
  static reset(): Promise<void> {
    return invoke("pty_reset");
  }

  static async spawn(cols: number, rows: number, cb: PtyCallbacks): Promise<PtySession> {
    let session: PtySession | undefined;
    const pendingAcks: number[] = [];
    const ack = (bytes: number) => {
      if (session) void invoke("pty_ack", { id: session.id, bytes });
      else pendingAcks.push(bytes);
    };

    const frames = new Channel<ArrayBuffer | number[]>();
    frames.onmessage = (m) => {
      const buf = m instanceof ArrayBuffer ? new Uint8Array(m) : Uint8Array.from(m);
      if (buf[0] === FRAME_OUTPUT) {
        const data = buf.subarray(1);
        cb.onOutput(data, () => ack(data.length));
      } else if (buf[0] === FRAME_EXIT) {
        cb.onExit(new DataView(buf.buffer, buf.byteOffset + 1, 4).getUint32(0, true));
      }
    };

    const id = await invoke<number>("pty_spawn", { cols, rows, frames });
    session = new PtySession(id);
    for (const bytes of pendingAcks.splice(0)) ack(bytes);
    return session;
  }

  /** Send text input. Lone surrogates become U+FFFD instead of failing the call. */
  async write(text: string): Promise<void> {
    for (const part of chunks(text.toWellFormed())) {
      await invoke("pty_write", { id: this.id, data: part, binary: false });
    }
  }

  /** Send binary input (xterm.js legacy mouse reports): one char per byte. */
  writeBinary(data: string): Promise<void> {
    return invoke("pty_write", { id: this.id, data, binary: true });
  }

  resize(cols: number, rows: number): Promise<void> {
    return invoke("pty_resize", { id: this.id, cols, rows });
  }

  kill(): Promise<void> {
    return invoke("pty_kill", { id: this.id });
  }
}
