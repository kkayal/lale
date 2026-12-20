import { init, WASI, MemFS } from "@wasmer/wasi";
import coreLale from "../../stdlib/src/core.lale";
import fullLale from "../../stdlib/src/full.lale";
import fileIoLale from "../../stdlib/src/file_io.lale";
import fileIoPosixLale from "../../stdlib/src/file_io_posix.lale";
import fileIoWasiLale from "../../stdlib/src/file_io_wasi.lale";
import fileIoWindowsLale from "../../stdlib/src/file_io_windows.lale";

// --- Node.js `Buffer` polyfill (browser only) -----------------------------
// @wasmer/wasi's init() decodes its embedded wasm from a base64 data URI using
// `Buffer.from(...)`, a Node.js global. Browsers don't provide `Buffer`, so we
// supply the one method it needs: decoding a base64/ascii string into a
// Uint8Array that WebAssembly.compile() can consume. This runs before init()
// is ever called.
if (typeof globalThis.Buffer === "undefined") {
  globalThis.Buffer = class {
    static from(str, encoding) {
      if (encoding === "base64") {
        const bin = atob(String(str));
        const bytes = new Uint8Array(bin.length);
        for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
        return bytes;
      }
      // "ascii" (and anything else encountered): each char becomes its low byte.
      const s = String(str);
      const bytes = new Uint8Array(s.length);
      for (let i = 0; i < s.length; i++) bytes[i] = s.charCodeAt(i) & 0xff;
      return bytes;
    }
  };
}

// The wasm filename is injected at build time (see build.sh) with a content
// hash, so every deploy gets a fresh URL that no cache has seen before.
const WASM_URL = "__WASM_URL__";

// The Lale standard library, inlined into the bundle at build time (esbuild's
// `.lale` text loader). It is written into the in-memory filesystem below so
// the compiler can load it through WASI exactly as it would read it from disk
// on a native host.
const STDLIB_FILES = {
  "core.lale": coreLale,
  "full.lale": fullLale,
  "file_io.lale": fileIoLale,
  "file_io_posix.lale": fileIoPosixLale,
  "file_io_wasi.lale": fileIoWasiLale,
  "file_io_windows.lale": fileIoWindowsLale,
};

// Seed a fresh in-memory filesystem with the standard library (under /lale,
// where LALE_HOME points) and a user-writable /sandbox directory. A fresh
// filesystem is created for every run; see `runLale` below.
function seedFilesystem(fs) {
  for (const dir of [
    "/lale",
    "/lale/lib",
    "/lale/lib/std",
    "/lale/lib/std/src",
    "/sandbox",
  ]) {
    fs.createDir(dir);
  }
  for (const [name, source] of Object.entries(STDLIB_FILES)) {
    const file = fs.open("/lale/lib/std/src/" + name, {
      read: true,
      write: true,
      create: true,
      truncate: true,
    });
    file.writeString(source);
  }
}

/**
 * Compile and run a Lale program entirely in the browser.
 *
 * The source string is fed to the compiler through WASI stdin, and the
 * program's output is captured from WASI stdout/stderr. No server-side
 * execution happens anywhere — the compiler runs inside this wasm module.
 *
 * @param {string} source Lale source code.
 * @returns {Promise<{ stdout: string, stderr: string, exitCode: number }>}
 */
export async function runLale(source) {
  // Load @wasmer/wasi's runtime (its wasm is embedded in the bundle).
  await init();
  const fs = new MemFS();
  seedFilesystem(fs);

  const wasi = new WASI({
    args: ["lale", "run", "-", "--no-color", "--redirect-diagnostics-to-stdout"],
    env: { LALE_HOME: "/lale", PWD: "/" },
    preopens: { "/": "/" },
    fs,
  });

  // Feed the program in through stdin, exactly like `lale run -`.
  wasi.setStdinString(source);

  // Fetch and compile the Lale compiler (a WASI module).
  const response = await fetch(WASM_URL);
  if (!response.ok) {
    throw new Error(`Failed to load ${WASM_URL}: HTTP ${response.status}`);
  }
  const bytes = await response.arrayBuffer();
  const module = await WebAssembly.compile(bytes);

  // Instantiate with the WASI imports, then run to completion.
  await wasi.instantiate(module, {});
  const exitCode = wasi.start();

  return {
    stdout: wasi.getStdoutString(),
    stderr: wasi.getStderrString(),
    exitCode,
  };
}

// --- UI wiring -------------------------------------------------------------

const runButton = document.getElementById("run");
const sourceEl = document.getElementById("source");
const outputEl = document.getElementById("output");
const statusEl = document.getElementById("status");

async function run() {
  if (runButton.disabled) return;
  runButton.disabled = true;
  statusEl.textContent = "compiling…";
  outputEl.value = "";

  try {
    const { stdout, stderr, exitCode } = await runLale(sourceEl.value);
    outputEl.value = stdout + stderr;
    statusEl.textContent = exitCode === 0 ? "ok" : `exit code ${exitCode}`;
  } catch (err) {
    outputEl.value = err && err.message ? err.message : String(err);
    statusEl.textContent = "error";
  } finally {
    runButton.disabled = false;
  }
}

runButton.addEventListener("click", run);

sourceEl.addEventListener("keydown", (event) => {
  const runShortcut =
    ((event.ctrlKey || event.metaKey) && event.key === "Enter") ||
    (event.ctrlKey &&
      !event.metaKey &&
      !event.altKey &&
      !event.shiftKey &&
      event.key.toLowerCase() === "r");
  if (runShortcut) {
    event.preventDefault();
    run();
  }
});
