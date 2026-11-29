// Drives weak.pi with Node.js's collector exposed (`globalThis.gc`, what `gc.collect()` calls
// on WasmGC).
import v8 from "node:v8";
import vm from "node:vm";

v8.setFlagsFromString("--expose-gc");
globalThis.gc = vm.runInNewContext("gc");
const { default: init } = await import("./weak.js");
const app = await init();
console.log("exit", await app.done);
