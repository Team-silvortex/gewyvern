// No host imports. A fresh instance per run also drops the previous Wasm heap.
self.onmessage = async ({ data: { wasm, source, scenario } }) => {
  try {
    const { instance } = await WebAssembly.instantiate(wasm, {});
    const api = instance.exports;
    const bytes = new TextEncoder().encode(source);
    const start = api.prepare(bytes.length);
    if (!start) throw Error("source");
    new Uint8Array(api.memory.buffer, start, bytes.length).set(bytes);
    const result = api.replay(scenario);
    if (!result) throw Error("input");
    const text = new TextDecoder().decode(new Uint8Array(api.memory.buffer, result, api.result_length()));
    self.postMessage(JSON.parse(text));
  } catch {
    self.postMessage({ error: "Local replay stopped. Check WebAssembly support or try a smaller program." });
  }
};
