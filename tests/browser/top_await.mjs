// Drives top_await.pi: JavaScript runs while its top level awaits (with JSPI), and settles
// the promise it waits for. `init` resolves once the top level has finished.
import init from "./top_await.js";

let ticks = 0;
const iv = setInterval(() => ticks++, 5);
setTimeout(() => globalThis.pikocSettle(), 100);
const app = await init();
clearInterval(iv);
console.log("JavaScript ran meanwhile:", ticks >= 5);
console.log("exit", await app.done);
