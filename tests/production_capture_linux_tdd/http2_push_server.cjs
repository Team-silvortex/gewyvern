"use strict";
const h2 = require("node:http2");
const assert = require("node:assert/strict");
const server = h2.createServer({ paddingStrategy: h2.constants.PADDING_STRATEGY_MAX });
server.on("session", session => {
  const settings = [];
  if (process.argv[1] === "push-settings") {
    session.on("remoteSettings", value => settings.push(value.enablePush));
  }
  session.once("ping", () => session.goaway(0, 1));
  session.once("stream", (parent, headers) => {
    assert.equal(headers[":path"], "/parent");
    if (process.argv[1] === "push-settings") assert.deepEqual(settings, [true, false, false, true]);
    parent.pushStream({ ":path": "/declined" }, (err, declined) => {
      assert.ifError(err);
      // No response is sent on this promised stream, even an empty one.
      declined.once("close", () => {
        assert.equal(declined.rstCode, h2.constants.NGHTTP2_CANCEL);
        parent.pushStream({ ":path": "/accepted", "x-fixture": "private-h2-" + "X".repeat(24000) },
          (err, accepted) => {
            assert.ifError(err);
            accepted.respond({ ":status": 200 });
            accepted.end(Buffer.from("private-h2-child\0\xff", "latin1"));
            parent.respond({ ":status": 200 });
            parent.end("private-h2-parent");
          });
      });
    });
  });
});
server.listen(0, "127.0.0.1", () => console.log(server.address().port));
