// Checks the messages the browser sends to the app over the local WebSocket
// (the way the browser integration module talks to its app on 127.0.0.1).
//
//   node test-browser-messages.mjs
//
// It needs the app to be running. It checks:
//   * a media stream the browser found is accepted,
//   * a capture with an id is only added once (the browser can report the
//     same link twice).

const PORT = 1002;
const PROTOCOL = "flowget.v1";

function fail(message) {
  console.error("FAIL: " + message);
  process.exit(1);
}

const results = [];

function check(name, condition, detail = "") {
  results.push({ name, ok: !!condition, detail });
}

const socket = new WebSocket(`ws://127.0.0.1:${PORT}/`, PROTOCOL);
let nextId = 1;
const waiting = new Map();

function ask(message) {
  return new Promise((resolve, reject) => {
    const id = nextId++;
    waiting.set(id, { resolve, reject });
    socket.send(JSON.stringify({ id, ...message }));
    setTimeout(() => {
      if (waiting.has(id)) {
        waiting.delete(id);
        reject(new Error("the app did not answer in time"));
      }
    }, 10000);
  });
}

const timer = setTimeout(() => fail("the app did not answer in time"), 20000);

socket.onopen = async () => {
  console.log("connected to ws://127.0.0.1:" + PORT + " (" + PROTOCOL + ")");
  try {
    // 1. a media stream that the browser found
    const found = await ask({
      action: "media_found",
      url: "https://example.com/video/master.m3u8",
      kind: "video",
      referrer: "https://example.com/watch"
    });
    const foundResult = found.result || {};
    check(
      "a media stream of the browser is accepted",
      foundResult.status === "ok" && foundResult.action === "media_found",
      JSON.stringify(foundResult)
    );

    // 2. a capture with an id is only added once
    const captureId = "test-capture-" + Date.now();
    const first = await ask({
      action: "download",
      url: "https://example.com/files/one.zip",
      filename: "one.zip",
      referrer: "https://example.com/",
      capture_id: captureId
    });
    const firstResult = first.result || {};
    check(
      "a capture is accepted",
      firstResult.status === "ok" && firstResult.id > 0,
      JSON.stringify(firstResult)
    );

    const second = await ask({
      action: "download",
      url: "https://example.com/files/one.zip",
      filename: "one.zip",
      referrer: "https://example.com/",
      capture_id: captureId
    });
    const secondResult = second.result || {};
    check(
      "the same capture is not added twice",
      secondResult.status === "ok" &&
        secondResult.id === firstResult.id &&
        secondResult.duplicate === true,
      JSON.stringify(secondResult)
    );

    // 3. the state of the app
    const status = await ask({ action: "status" });
    const statusResult = status.result || {};
    check(
      "the app answers the state",
      statusResult.status === "ok" && statusResult.running === true,
      JSON.stringify(statusResult)
    );
  } catch (error) {
    fail(error.message);
  }
};

socket.onmessage = (event) => {
  const message = JSON.parse(event.data);
  if (message.id !== undefined && waiting.has(message.id)) {
    const entry = waiting.get(message.id);
    waiting.delete(message.id);
    entry.resolve(message);
    return;
  }
  // A message the app pushes (the state of the downloads).
  console.log("push: " + event.data);
};

socket.onerror = () => {
  clearTimeout(timer);
  fail("the connection failed: the app is not listening on " + PORT);
};

socket.onclose = () => {
  if (waiting.size > 0) return;
};

function report() {
  let failed = 0;
  for (const result of results) {
    if (result.ok) {
      console.log("  ok   " + result.name);
    } else {
      failed++;
      console.log("  FAIL " + result.name + (result.detail ? "  " + result.detail : ""));
    }
  }
  console.log(`\n${results.length - failed}/${results.length} checks passed`);
  socket.close();
  process.exit(failed === 0 ? 0 : 1);
}

// The report is written when the last answer arrived.
const originalOnMessage = socket.onmessage;
socket.onmessage = (event) => {
  originalOnMessage(event);
  if (waiting.size === 0 && results.length >= 4) {
    clearTimeout(timer);
    report();
  }
};
