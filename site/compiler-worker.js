const encoder = new TextEncoder();
const decoder = new TextDecoder();

const compiler = (async () => {
  const response = await fetch("compiler.wasm");
  if (!response.ok) throw new Error("Could not load compiler.wasm");
  const { instance } = await WebAssembly.instantiate(await response.arrayBuffer());
  return instance.exports;
})();

self.onmessage = async ({ data }) => {
  try {
    const wasm = await compiler;
    const input = encoder.encode(JSON.stringify(data));
    const address = wasm.prepare_input(input.length);
    new Uint8Array(wasm.memory.buffer, address, input.length).set(input);
    const output = wasm.compile_input();
    const bytes = new Uint8Array(wasm.memory.buffer, output, wasm.output_len());
    self.postMessage(JSON.parse(decoder.decode(bytes)));
  } catch (error) {
    self.postMessage({ Err: error.message });
  }
};
