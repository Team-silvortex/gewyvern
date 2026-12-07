// Independent nghttp2 peers. Only the receiving client interprets HPACK fields.
"use strict";
const assert = require("node:assert/strict");
const h2 = require("node:http2");
const { NGHTTP2_CANCEL, NGHTTP2_FLAG_END_STREAM } = h2.constants;
const large = "private-h2-block-" + "X".repeat(24000);
const small = "private-h2-interim";
const body = Buffer.from("private-h2-body\0\xff", "latin1");
const timer = setTimeout(() => { throw new Error("interim peer timeout"); }, 15000);
const serverRole = process.argv[1] === "interim-server";
const scenario = process.argv[serverRole ? 2 : 3];
assert.ok(scenario === "body" || scenario === "empty");
const status = scenario === "body" ? 200 : 204;
const hint = value => ({ ":status": 103, "x-fixture-hint": value });

if (serverRole) {
  const server = h2.createServer();
  server.once("session", session => {
    let confirmCancel;
    const cancelled = new Promise(resolve => { confirmCancel = resolve; });
    session.on("stream", (stream, fields) => {
      if (fields[":path"] === "/cancel") {
        assert.equal(stream.id, 1);
        stream.once("close", () => {
          assert.equal(stream.rstCode, NGHTTP2_CANCEL);
          confirmCancel();
        });
        stream.additionalHeaders(hint(small));
        return;
      }
      assert.equal(stream.id, 3);
      assert.equal(fields[":path"], "/finish");
      cancelled.then(() => {
        stream.additionalHeaders(hint(small));
        stream.additionalHeaders(hint(large));
        stream.respond({ ":status": status }, { endStream: status === 204 });
        if (status === 200) stream.end(body);
      });
    });
    session.once("close", () => server.close(() => clearTimeout(timer)));
  });
  server.listen(0, "127.0.0.1", () => console.log(server.address().port));
} else {
  assert.equal(process.argv[1], "interim-client");
  process.stdin.once("data", () => {
    const session = h2.connect("http://127.0.0.1:" + process.argv[2]);
    const cancel = session.request({ ":path": "/cancel" });
    const finish = session.request({ ":path": "/finish" });
    const first = [], second = [], chunks = [];
    function checkHint(fields, flags, value, seen) {
      assert.equal(fields[":status"], 103);
      assert.equal(flags & NGHTTP2_FLAG_END_STREAM, 0);
      assert.equal(fields["x-fixture-hint"], value);
      seen.push(fields[":status"]);
    }
    cancel.on("headers", (fields, flags) => {
      checkHint(fields, flags, small, first);
      cancel.close(NGHTTP2_CANCEL);
    });
    cancel.on("response", () => assert.fail("unexpected final response on cancelled stream"));
    finish.on("headers", (fields, flags) => checkHint(fields, flags, second.length ? large : small, second));
    finish.once("response", fields => {
      assert.deepEqual(second, [103, 103]);
      assert.equal(fields[":status"], status);
      second.push(fields[":status"]);
    });
    finish.on("data", chunk => chunks.push(chunk));
    Promise.all([new Promise(r => cancel.once("close", r)), new Promise(r => finish.once("end", r))]).then(() => {
      assert.deepEqual(first, [103]);
      assert.equal(cancel.rstCode, NGHTTP2_CANCEL);
      assert.deepEqual(second, [103, 103, status]);
      const received = Buffer.concat(chunks);
      assert.deepEqual(received, status === 200 ? body : Buffer.alloc(0));
      console.log(JSON.stringify({
        cancelled: { stream:cancel.id, statuses:first, rst_code:cancel.rstCode },
        completed: { stream:finish.id, statuses:second, body_octets:received.length, hint_value_bytes:Buffer.byteLength(large) }
      }));
      session.close();
    });
    session.once("close", () => clearTimeout(timer));
    cancel.resume();
    cancel.end();
    finish.end();
  });
}
