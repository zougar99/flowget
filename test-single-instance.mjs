// Checks that a second copy of the app does not take the port of the
// running one.
//
//   node test-single-instance.mjs
//
// On Windows a socket may take a port that is already in use, so a second
// copy of the app used to steal the port of the running one: the browser
// then no longer found the app ("the desktop app is not running").

import { spawn, execSync } from "node:child_process";
import net from "node:net";
import path from "node:path";
import fs from "node:fs";

const APP_DIR = path.join(process.env.LOCALAPPDATA || "", "FlowGet");
const EXE = path.join(APP_DIR, "flowget.exe");
const IPC_PORT = 1003;

function fail(message) {
  console.error("FAIL: " + message);
  process.exit(1);
}

/// Sends a command to the app and returns its answer.
function ask(port, command) {
  return new Promise((resolve) => {
    const socket = net.connect(port, "127.0.0.1", () => {
      socket.write(JSON.stringify(command) + "\n");
    });
    let answer = "";
    socket.on("data", (data) => {
      answer += data.toString();
    });
    socket.on("error", (error) => resolve({ error: error.message }));
    socket.on("close", () => resolve({ answer: answer.trim() }));
    setTimeout(() => {
      socket.destroy();
      resolve({ answer: answer.trim(), timeout: true });
    }, 5000);
  });
}

/// The processes of the app.
function appProcesses() {
  const result = execSync(
    'powershell -NoProfile -Command "(Get-Process flowget -ErrorAction SilentlyContinue | Measure-Object).Count"',
    { encoding: "utf8" }
  );
  return parseInt(result.trim(), 10) || 0;
}

(async () => {
  if (!fs.existsSync(EXE)) {
    fail("the app is not installed at " + EXE);
  }

  const before = appProcesses();
  console.log("the app: " + before + " process(es)");

  // The app must answer on its port.
  const first = await ask(IPC_PORT, { action: "ping" });
  if (!first.answer || !first.answer.includes("pong")) {
    fail("the app does not answer on " + IPC_PORT + " (" + JSON.stringify(first) + ")");
  }
  console.log("the app answers on " + IPC_PORT);

  // A second copy is started: it must hand its request over and quit.
  const second = spawn(EXE, ["--show"], {
    stdio: "ignore",
    windowsHide: true
  });
  const code = await new Promise((resolve) => {
    second.on("exit", (c) => resolve(c));
    setTimeout(() => resolve("timeout"), 20000);
  });
  console.log("the second copy ended with: " + code);

  // The running app must still own the port.
  const after = await ask(IPC_PORT, { action: "ping" });
  if (!after.answer || !after.answer.includes("pong")) {
    fail(
      "the running app lost its port to the second copy (" + JSON.stringify(after) + ")"
    );
  }
  console.log("the app still answers on " + IPC_PORT + " after the second copy");

  const running = appProcesses();
  if (running !== before) {
    fail("the number of app processes changed: " + before + " -> " + running);
  }
  console.log("the app: " + running + " process(es)");

  console.log("\nOK");
  process.exit(0);
})().catch((error) => fail(error.message));
