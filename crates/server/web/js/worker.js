const memory = {};
const loaded = WebAssembly.instantiateStreaming(fetch("/keys.wasm"), {
  env: { fill: (at, size) => crypto.getRandomValues(new Uint8Array(memory.own.buffer, at, size)) },
}).then(({ instance }) => {
  memory.own = instance.exports.memory;
  return instance.exports;
});

function run(keys, job) {
  const input = new TextEncoder().encode(JSON.stringify(job));
  const at = keys.take(input.length);
  new Uint8Array(memory.own.buffer, at, input.length).set(input);
  const done = BigInt.asUintN(64, keys.run(at, input.length));
  keys.give(at, input.length);
  const [start, size] = [Number(done >> 32n), Number(done & 0xffffffffn)];
  const text = new TextDecoder().decode(new Uint8Array(memory.own.buffer, start, size));
  keys.give(start, size);
  return JSON.parse(text);
}

onmessage = async ({ data: { id, job } }) => {
  try {
    postMessage({ id, ...run(await loaded, job) });
  } catch (error) {
    postMessage({ id, error: String(error) });
  }
};
