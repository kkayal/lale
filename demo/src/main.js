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

// Create (or truncate) a file in the in-memory filesystem and write `contents`.
function writeFile(fs, path, contents) {
  const file = fs.open(path, {
    read: true,
    write: true,
    create: true,
    truncate: true,
  });
  file.writeString(contents);
}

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
    writeFile(fs, "/lale/lib/std/src/" + name, source);
  }
}

/**
 * Compile and run a Lale program entirely in the browser.
 *
 * The source is written to a file in the in-memory filesystem and passed to
 * `lale run`, which leaves WASI stdin free for the program's `read`
 * statements. `input` supplies that console input, and the program's output is
 * captured from WASI stdout/stderr. No server-side execution happens anywhere
 * — the compiler runs inside this wasm module.
 *
 * @param {string} source Lale source code.
 * @param {string} [input=""] Console input for the program's `read` statements.
 * @returns {Promise<{ stdout: string, stderr: string, exitCode: number }>}
 */
export async function runLale(source, input = "") {
  // Load @wasmer/wasi's runtime (its wasm is embedded in the bundle).
  await init();
  const fs = new MemFS();
  seedFilesystem(fs);

  // Pass the source as a file, not through stdin: the interpreted program
  // shares this WASI stdin, and feeding the source through it would leave
  // `read` statements with an already-consumed stream (immediate EOF).
  const sourcePath = "/sandbox/main.lale";
  writeFile(fs, sourcePath, source);

  const wasi = new WASI({
    args: ["lale", "run", sourcePath, "--no-color", "--redirect-diagnostics-to-stdout"],
    env: { LALE_HOME: "/lale", PWD: "/" },
    preopens: { "/": "/" },
    fs,
  });

  // A console user presses Enter after each line, so give each line a
  // trailing newline too (read_line consumes it).
  const stdin = input === "" || input.endsWith("\n") ? input : input + "\n";
  wasi.setStdinString(stdin);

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
const stdinDialog = document.getElementById("stdin-dialog");
const stdinLabel = document.getElementById("stdin-label");
const stdinInput = document.getElementById("stdin-input");
const stdinCancel = document.getElementById("stdin-cancel");

// Values typed for earlier runs, reused as defaults on the next run.
const lastInputs = [];

// `read <name> as text` is the only statement that consumes console input.
// Comment lines are ignored so a commented-out `read` does not prompt.
function countReadStatements(source) {
  const code = source
    .split("\n")
    .filter((line) => !line.trimStart().startsWith("//"))
    .join("\n");
  const matches = code.match(/\bread\s+\S+\s+as\s+text\b/g);
  return matches ? matches.length : 0;
}

stdinCancel.addEventListener("click", () => {
  stdinDialog.returnValue = "cancel";
  stdinDialog.close();
});

// Pressing Enter in the single-line input submits the form; make sure that is
// treated as confirming the input rather than as a cancel.
stdinDialog.querySelector("form").addEventListener("submit", () => {
  stdinDialog.returnValue = "run";
});

// Prompt for one single-line value (one `read` statement). Resolves with the
// typed line, or null if the user cancelled.
function promptForInput(index, total) {
  return new Promise((resolve) => {
    stdinLabel.textContent =
      total === 1
        ? "Enter one line for the read statement."
        : `Enter one line for read statement ${index + 1} of ${total}.`;
    stdinInput.value = lastInputs[index] ?? "";
    stdinDialog.returnValue = "";
    stdinDialog.addEventListener(
      "close",
      () => {
        if (stdinDialog.returnValue === "run") {
          lastInputs[index] = stdinInput.value;
          resolve(stdinInput.value);
        } else {
          resolve(null);
        }
      },
      { once: true },
    );
    stdinDialog.showModal();
    stdinInput.focus();
    stdinInput.select();
  });
}

async function run() {
  if (runButton.disabled) return;
  runButton.disabled = true;

  // Programs with `read` statements need console input before they run, since
  // the WASI program executes to completion synchronously. Prompt for one line
  // per `read` statement, in source order, with no joining of lines.
  const readCount = countReadStatements(sourceEl.value);
  const lines = [];
  for (let i = 0; i < readCount; i++) {
    statusEl.textContent =
      readCount > 1 ? `waiting for input (${i + 1}/${readCount})…` : "waiting for input…";
    const answer = await promptForInput(i, readCount);
    if (answer === null) {
      statusEl.textContent = "";
      runButton.disabled = false;
      return;
    }
    lines.push(answer);
  }
  const input = lines.map((line) => line + "\n").join("");

  statusEl.textContent = "compiling…";
  outputEl.value = "";

  try {
    const { stdout, stderr, exitCode } = await runLale(sourceEl.value, input);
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
