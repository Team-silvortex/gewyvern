// Test-only peers: Node's nghttp2 implementation supplies its own wire framing.
"use strict";
const h2 = require("node:http2");
const assert = require("node:assert/strict");
const { NGHTTP2_CANCEL, NGHTTP2_NO_ERROR } = h2.constants;
const timeout = setTimeout(() => { throw new Error("HTTP/2 peer timed out"); }, 15000);
const body = Buffer.from("private-h2-body\0\xff", "latin1");
const upload = Buffer.from("private-h2-upload\0\xfe", "latin1");
const debug = Buffer.from("private-h2-debug");
const largeField = "private-h2-block-" + "X".repeat(24000);
function trailerFor(scenario) {
  if (scenario === "short-trailers") return "private-h2-trailer";
  if (scenario === "continued-trailers") return largeField;
}
if (process.argv[1] === "server") {
  const padded = process.argv[2] === "padded";
  const padding = { paddingStrategy: h2.constants.PADDING_STRATEGY_MAX };
  const server = h2.createServer(padded ? padding : {});
  server.on("session", session => {
    const streams = new Map();
    let uploadVerified;
    session.on("stream", (stream, headers) => {
      if (process.argv[2]?.startsWith("priority") && headers[":path"] === "/ok") {
        assert.equal(headers["x-fixture"], "private-h2-priority-request");
      }
      if (padded && headers[":path"] === "/ok") {
        assert.equal(headers[":method"], "POST");
        uploadVerified = new Promise(resolve => {
          const chunks = [];
          stream.on("data", chunk => chunks.push(chunk));
          stream.once("end", () => {
            assert.deepEqual(Buffer.concat(chunks), upload);
            resolve();
          });
        });
      }
      if (process.argv[2] === "continued-headers" && headers[":path"] === "/ok") {
        assert.equal(headers["x-fixture"], largeField);
      }
      streams.set(headers[":path"], stream);
      if (streams.size !== 2) return;
      const reset = streams.get("/cancel"), ok = streams.get("/ok");
      const completeSibling = () => {
        const trailer = trailerFor(process.argv[2]);
        if (trailer !== undefined) {
          ok.respond({ ":status": 200, "x-fixture": "private-h2-header" }, { waitForTrailers: true });
          ok.once("wantTrailers", () => ok.sendTrailers({ "x-fixture-trailer": trailer }));
          ok.end(body);
          return;
        }
        if (process.argv[2] === "continued-headers") {
          ok.respond({ ":status": 204, "x-fixture": largeField }, { endStream: true });
          return;
        }
        ok.respond({ ":status": 200, "x-fixture": "private-h2-header" });
        ok.end(body);
      };
      if (process.argv[2] === "client-reset") {
        reset.once("close", () => {
          assert.equal(reset.rstCode, NGHTTP2_CANCEL);
          completeSibling();
        });
        reset.respond({ ":status": 200 });
      } else {
        reset.close(NGHTTP2_CANCEL);
        if (padded) uploadVerified.then(completeSibling);
        else completeSibling();
      }
    });
    session.once("ping", () => {
      session.goaway(NGHTTP2_NO_ERROR, 3, debug);
      session.close();
    });
    session.once("close", () => { clearTimeout(timeout); server.close(); });
  });
  server.listen(0, "127.0.0.1", () => console.log(server.address().port));
} else if (process.argv[1] === "send-wire") {
  // The parent controls segmentation via stdin and acknowledges bytes at the receiver.
  process.stdin.once("readable", () => {
    const socket = require("node:net").connect(Number(process.argv[2]), "127.0.0.1");
    process.stdin.pipe(socket);
    socket.resume();
    socket.once("close", () => clearTimeout(timeout));
  });
} else if (process.argv[1] === "wire") {
  const net = require("node:net");
  process.stdin.once("data", async () => {
    for (let i = 0; i < Number(process.argv[3]); ++i) {
      await new Promise((resolve, reject) => {
        const socket = net.connect(Number(process.argv[2]), "127.0.0.1");
        socket.on("data", bytes => socket.write(bytes));
        socket.once("error", reject);
        socket.once("close", resolve);
      });
    }
    clearTimeout(timeout);
  });
} else {
  // The host moves this process to the private cgroup before releasing stdin.
  process.stdin.once("data", () => {
    const padded = process.argv[3] === "padded";
    const session = h2.connect("http://127.0.0.1:" + process.argv[2],
      padded ? { paddingStrategy: h2.constants.PADDING_STRATEGY_MAX } : {});
    const reset = session.request({ ":path": "/cancel" });
    const continued = process.argv[3] === "continued-headers";
    const ok = session.request({ ":path": "/ok", ...(continued && { "x-fixture": largeField }),
      ...(padded && { ":method": "POST" }) });
    if (process.argv[3] === "client-reset") {
      reset.once("response", () => reset.close(NGHTTP2_CANCEL));
    }
    const chunks = [];
    const trailer = trailerFor(process.argv[3]);
    let trailerBytes;
    let verifiedResponse;
    const done = Promise.all([
      new Promise(resolve => reset.once("close", () => {
        assert.equal(reset.id, 1);
        assert.equal(reset.rstCode, NGHTTP2_CANCEL);
        resolve();
      })),
      new Promise(resolve => {
        if (trailer !== undefined) {
          ok.once("trailers", headers => {
            assert.ok(verifiedResponse);
            assert.deepEqual(Buffer.concat(chunks), body);
            assert.equal(headers["x-fixture-trailer"], trailer);
            trailerBytes = Buffer.byteLength(headers["x-fixture-trailer"]);
          });
        }
        ok.once("response", headers => {
          assert.equal(headers[":status"], continued ? 204 : 200);
          assert.equal(headers["x-fixture"], continued ? largeField : "private-h2-header");
          verifiedResponse = { status: headers[":status"], field_bytes: Buffer.byteLength(headers["x-fixture"]) };
        });
        ok.on("data", chunk => chunks.push(chunk));
        ok.once("end", () => {
          assert.equal(ok.id, 3);
          assert.ok(verifiedResponse);
          if (trailer !== undefined) assert.equal(trailerBytes, Buffer.byteLength(trailer));
          assert.deepEqual(Buffer.concat(chunks), continued ? Buffer.alloc(0) : body);
          resolve();
        });
      }),
    ]);
    session.once("goaway", (code, last, data) => {
      assert.equal(code, NGHTTP2_NO_ERROR);
      assert.equal(last, 3);
      assert.deepEqual(data, debug);
      console.log(JSON.stringify({ reset: 1, reset_code: reset.rstCode, ended: 3, goaway_last: last, goaway_code: code, ...((continued || padded) && { verified_response: verifiedResponse }),
        ...(trailer !== undefined && { trailer_bytes: trailerBytes, response_bytes: Buffer.concat(chunks).length }),
        ...(padded && { upload_bytes: upload.length, response_bytes: Buffer.concat(chunks).length }) }));
      // The HTTP/2 oracle is complete. Let Node drain the connection rather
      // than aborting the socket while the peer is finishing its GOAWAY.
      session.once("close", () => clearTimeout(timeout));
      session.close();
    });
    done.then(() => session.ping(() => {}));
    reset.resume();
    reset.end();
    ok.end(padded ? upload : undefined);
  });
}
