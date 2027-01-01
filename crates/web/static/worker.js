// Runs the tools away from the page, so a long job never freezes it.
// The version in this script's address keeps the page and the tools from the same build together.
const version = self.location.search;
const ready = (async () => {
  importScripts("./ferriskit-engine.js" + version);
  await wasm_bindgen({ module_or_path: "./ferriskit-engine_bg.wasm" + version });
  postMessage(["ready"]);
})();
ready.catch((e) => postMessage(["broken", String(e)]));

onmessage = async ({ data: [id, tool, input, contents] }) => {
  try {
    await ready;
  } catch {
    return; // Already reported as broken.
  }
  try {
    const [output, files] = wasm_bindgen.run(tool, input, contents);
    postMessage(["done", id, output, files], files.map((f) => f.buffer));
  } catch (e) {
    // Tools report their errors as text. Anything else is a crash, after which the tools need a restart.
    if (typeof e === "string") postMessage(["failed", id, e]);
    else postMessage(["crashed", String(e)]);
  }
};
