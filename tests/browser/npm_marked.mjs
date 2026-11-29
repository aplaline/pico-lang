// Drives npm_marked.pi: a real npm package (marked 15, MIT, vendored in node_modules/marked).
import init from "./npm_marked.js";
const app = await init();
console.log("exit", await app.done);
