// Checks the WebSocket link between the extension and the app — the way the
// original browser integration module talks to its app on 127.0.0.1.
// The WebSocket door is off by default: start the app with --ws first.
//
//   node test-websocket.mjs [url]
//
// It needs the app to be running.

const PORT = 1002;
const PROTOCOL = "flowget.v1";
const URL_TO_CAPTURE =
  process.argv[2] || "https://www.w3.org/WAI/ER/tests/xhtml/testfiles/resources/pdf/dummy.pdf";

function fail(message) {
  console.error("FAIL: " + message);
  process.exit(1);
}

const socket = new WebSocket(`ws://127.0.0.1:${PORT}/`, PROTOCOL);

const timer = setTimeout(() => fail("the app did not answer in time"), 15000);

socket.onopen = () => {
  console.log("connected to ws://127.0.0.1:" + PORT + " (" + PROTOCOL + ")");
  socket.send(
    JSON.stringify({
      id: 1,
      action: "download",
      url: URL_TO_CAPTURE,
      filename: "dummy.pdf",
      referrer: "https://example.com/"
    })
  );
};

socket.onmessage = (event) => {
  const message = JSON.parse(event.data);
  if (message.id === 1) {
    clearTimeout(timer);
    console.log("the app answered: " + JSON.stringify(message.result));
    const result = message.result || {};
    if (result.status === "ok") {
      console.log("OK");
      socket.close();
      process.exit(0);
    }
    fail("the app answered with an error");
  } else {
    // A message the app pushes (the state of the downloads).
    console.log("push: " + event.data);
  }
};

socket.onerror = (event) => {
  clearTimeout(timer);
  fail("the connection failed: " + (event.message || "the app is not listening on " + PORT));
};

socket.onclose = () => {
  clearTimeout(timer);
  fail("the connection was closed");
};
