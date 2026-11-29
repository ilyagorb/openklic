// The engine's worker, and how the page asks it something: a message out, a promise back.

const worker = new Worker(new URL("./worker.js", import.meta.url), { type: "module" });
const waiting = new Map();
let nextId = 1;
worker.onmessage = (e) => {
  const { id, ok, result, error } = e.data;
  const w = waiting.get(id);
  waiting.delete(id);
  if (!w) return;
  if (ok) w.resolve(result);
  else w.reject(Object.assign(new Error(error.message), { kind: error.kind }));
};
worker.onerror = () => {
  for (const w of waiting.values()) w.reject(Object.assign(new Error("worker"), { kind: "wasm" }));
  waiting.clear();
};
export function ask(type, args = {}, transfer = []) {
  return new Promise((resolve, reject) => {
    const id = nextId++;
    waiting.set(id, { resolve, reject });
    worker.postMessage({ id, type, ...args }, transfer);
  });
}
