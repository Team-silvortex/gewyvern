(() => {
  "use strict";
  const byId = id => document.getElementById(id);
  const editor = byId("source");
  const original = JSON.parse(byId("programs").textContent);
  const drafts = original.slice();
  const choices = document.querySelectorAll("[data-program]");
  const tabs = document.querySelectorAll("[data-view]");
  const inputs = document.querySelectorAll("input[name=reply]");
  const notes = [
    "The CLI demo: route resolution, no inbound reply.",
    "TCP on port 9042. Inbound byte at offset 4: 0x00.",
    "TCP on port 9042. Inbound byte at offset 4: 0x08."
  ];
  const status = byId("status");
  const opcode = /byte_at:4:0xff:(0x[0-9a-f]{2})/i;
  let program = 0, scenario = 0, view = "evidence";
  let active, timer, ready = false, wasm, workerURL;

  function syncScroll() {
    byId("lines").scrollTop = byId("paint").scrollTop = editor.scrollTop;
    byId("paint").scrollLeft = editor.scrollLeft;
  }

  function position() {
    const before = editor.value.slice(0, editor.selectionStart);
    byId("position").textContent = "Ln " + before.split("\n").length +
      "  Col " + (before.length - before.lastIndexOf("\n"));
  }

  // Presentation only. The Rust parser owns syntax, types and diagnostics.
  function paint() {
    const source = editor.value;
    // Do not tokenize oversized pasted input on the main thread.
    const oversized = new TextEncoder().encode(source).length > 16384;
    editor.classList.toggle("plain", oversized);
    byId("reset").disabled = source === original[program];
    byId("jump").disabled = oversized || !opcode.test(source);
    if (oversized) {
      byId("paint").replaceChildren();
      byId("lines").replaceChildren();
      fail({ error: "The playground accepts at most 16 KiB of source." });
      return;
    }
    const lines = source.split("\n").length;
    byId("lines").textContent = Array.from({ length: lines }, (_, i) => i + 1).join("\n");
    const fragment = document.createDocumentFragment();
    const tokens = /#[^\n]*|"(?:[^"\\\n]|\\.)*"|\|>|\b(?:fn|let|template|true|false)\b|[:$][\w.]+/g;
    let offset = 0;
    for (const match of source.matchAll(tokens)) {
      fragment.append(source.slice(offset, match.index));
      const span = document.createElement("span");
      span.textContent = match[0];
      span.className = ({ "#": "comment", '"': "literal", ":": "value", "$": "value" })[match[0][0]] || "keyword";
      fragment.append(span);
      offset = match.index + match[0].length;
    }
    fragment.append(source.slice(offset) + "\n");
    byId("paint").replaceChildren(fragment);
    position();
    syncScroll();
  }

  function setView(next) {
    view = next;
    for (const tab of tabs) {
      tab.setAttribute("aria-pressed", String(view === tab.dataset.view));
      byId(tab.dataset.view).hidden = !ready || view !== tab.dataset.view;
    }
    status.hidden = ready && view !== "evidence";
  }

  function stop() {
    clearTimeout(timer);
    active?.terminate();
    active = null;
  }

  function clear(message) {
    stop();
    ready = false;
    setView(view);
    status.dataset.tone = "";
    status.textContent = message;
    byId("location").hidden = true;
    for (const id of ["trace", "compiler", "diff", "hint", "readout"]) byId(id).replaceChildren();
  }

  function select(start, end) {
    editor.focus();
    editor.setSelectionRange(start, end);
    const style = getComputedStyle(editor);
    const prefix = editor.value.slice(0, start);
    editor.scrollTop = (prefix.split("\n").length - 1) * parseFloat(style.lineHeight) - editor.clientHeight / 3;
    const ctx = document.createElement("canvas").getContext("2d");
    ctx.font = style.fontSize + " " + style.fontFamily;
    editor.scrollLeft = ctx.measureText(prefix.slice(prefix.lastIndexOf("\n") + 1)).width - editor.clientWidth / 2;
    position();
    syncScroll();
  }

  function fail(result) {
    clear((result.code ? result.code + ": " : "") + result.error);
    status.dataset.tone = "error";
    if (result.line) {
      const link = byId("location");
      link.hidden = false;
      link.textContent = "Go to line " + result.line + (result.column ? ", column " + result.column : "");
      link.onclick = () => {
        const lines = editor.value.split("\n");
        const start = lines.slice(0, result.line - 1).reduce((n, line) => n + line.length + 1, 0);
        select(start, start + (lines[result.line - 1] || "").length);
      };
    }
  }

  function row(label, value, gap = false) {
    const item = document.createElement("div");
    if (gap) item.className = "gap";
    const key = document.createElement("small");
    key.textContent = label;
    const code = document.createElement("code");
    code.textContent = value;
    item.append(key, code);
    byId("trace").append(item);
  }

  function render(result) {
    stop();
    if (result.error !== undefined) return fail(result);
    const { stages, missing, rejected } = result;
    const matched = stages.length && !missing.length && !rejected.length;
    status.dataset.tone = matched ? "matched" : "gap";
    status.textContent = matched ? "Observed stages" : missing.length || rejected.length ? "Needs evidence" : "No matching stage";
    for (const stage of stages) row("Observed · fact " + stage.fact, stage.phase);
    for (const step of missing) row("Missing requirement", step.replaceAll("->", " → "), true);
    for (const fact of rejected) row("Rejected · fact " + fact.fact, fact.reason, true);
    byId("hint").textContent = matched
      ? "No missing core stage was reported. A rule match is not a full protocol decode."
      : "A gap in these synthetic facts does not prove a server error or a timeout.";
    byId("compiler").textContent = result.compiler;
    byId("diff").textContent = result.diff;
    byId("readout").textContent = result.template + " · " + result.facts + " facts retained";
    ready = true;
    setView(view);
  }

  function run() {
    clear("Running locally…");
    byId("input-note").textContent = notes[scenario];
    if (editor.classList.contains("plain")) {
      return fail({ error: "The playground accepts at most 16 KiB of source." });
    }
    try {
      if (!wasm) wasm = Uint8Array.from(atob(byId("wasm").textContent), c => c.charCodeAt(0));
      if (!workerURL) workerURL = URL.createObjectURL(new Blob([byId("worker").textContent], { type: "text/javascript" }));
      const worker = new Worker(workerURL);
      active = worker;
      worker.onmessage = event => { if (active === worker) render(event.data); };
      worker.onerror = () => { if (active === worker) fail({ error: "This browser blocked the local worker." }); };
      timer = setTimeout(() => fail({ error: "Replay timed out. Shorten the program and run again." }), 5000);
      worker.postMessage({ wasm, source: editor.value, scenario });
    } catch {
      fail({ error: "Local replay needs a browser with WebAssembly and Web Workers enabled." });
    }
  }

  function load(index) {
    program = index;
    for (const choice of choices) choice.setAttribute("aria-pressed", String(program === Number(choice.dataset.program)));
    editor.value = drafts[index];
    editor.setSelectionRange(0, 0);
    editor.scrollTop = editor.scrollLeft = 0;
    paint();
    run();
  }
  for (const choice of choices) choice.onclick = () => load(Number(choice.dataset.program));
  for (const tab of tabs) tab.onclick = () => setView(tab.dataset.view);
  for (const input of inputs) input.onchange = () => {
    scenario = Number(input.value);
    setView("evidence");
    run();
  };
  editor.oninput = () => {
    drafts[program] = editor.value;
    clear("Source changed. Run to update.");
    paint();
  };
  editor.onscroll = syncScroll;
  editor.onkeyup = editor.onclick = editor.onselect = position;
  editor.onkeydown = event => {
    if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
      event.preventDefault();
      run();
    }
  };
  if (/Mac/.test(navigator.platform)) document.querySelector("kbd").textContent = "⌘ ↵";
  byId("run").onclick = run;
  byId("jump").onclick = () => {
    const match = editor.value.match(opcode);
    if (match) {
      const end = match.index + match[0].length;
      select(end - match[1].length, end);
    }
  };
  byId("reset").onclick = () => { drafts[program] = original[program]; load(program); };
  byId("save").onclick = () => {
    const link = document.createElement("a");
    link.href = URL.createObjectURL(new Blob([editor.value], { type: "text/plain" }));
    link.download = program ? "result.gewy" : "error.gewy";
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 1000);
  };
  inputs[0].checked = true;
  load(0);
})();
