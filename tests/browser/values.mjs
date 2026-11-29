// Drives values.pi's `@export("js")` functions: JSON-crossed values, exceptions, promises.
import init from "./values.js";

const app = await init();
console.log(app.total([1, 2, 3, 4]), JSON.stringify(app.squares(4)));
console.log(app.area("Dot"), app.area({ Circle: { r: 2 } }), app.area({ Rect: { w: 2, h: 5 } }));
console.log(JSON.stringify(app.shapes()));
console.log(JSON.stringify(app.tagged({ name: "pen", tags: ["blue"], price: 1.25 })));
console.log(JSON.stringify(app.tagged({ name: "cap", tags: [], price: null })));
console.log(app.half(9), app.half(null), app.shout("hey"), app.shout(null));
console.log(app.label(null), app.label(app.maybeBox(true)), app.maybeBox(false));
console.log(app.parsePositive("12"));
for (const bad of ["-3", "x"]) {
  try {
    app.parsePositive(bad);
  } catch (e) {
    console.log(`caught ${e.name}: ${e.message}`);
  }
}
try {
  app.total([1, "two"]);
} catch (e) {
  console.log(`caught ${e.name}: ${e.message}`);
}
console.log(await app.slowDouble(21));
try {
  await app.slowFail("nope");
} catch (e) {
  console.log(`rejected ${e.message}`);
}
console.log(JSON.stringify(await app.names(3)));
console.log(JSON.stringify(await Promise.all([app.slowDouble(1), app.slowDouble(2)])));
const acct = app.open("ann", false);
console.log(acct.deposit(5), acct.deposit(7), JSON.stringify(acct.moves()), acct.balance);
acct.name = "bo";
console.log(acct.name, acct.describe(), acct.partner().describe(), typeof acct.secret);
try {
  acct.deposit(-1);
} catch (e) {
  console.log(`caught ${e.name}: ${e.message}`);
}
console.log(await acct.later(), app.open("cy", true).describe(), app.open("cy", true) instanceof app.Account);
const b = app.bag();
console.log(b === app.bag(), Array.isArray(b), b.length, JSON.stringify(b));
b.push(3);
b[0] = 10;
console.log(app.bagSum());
app.bagAdd(4);
console.log(JSON.stringify(b), [...b].join("+"), b.map((x) => x * 2).join(","), b.includes(4));
app.addTo(b, 5);
b.length = 3;
console.log(JSON.stringify(app.bag()), app.bagSum());
const plain = [1.5, 2];
app.doubleAll(plain);
console.log(JSON.stringify(plain));
const g = app.theGrid();
g[1].push(4);
g[0][0] = 9;
console.log(app.gridText());
const bs = app.boxes();
console.log(bs.length, app.label(bs[1]), bs[0] instanceof app.Box);
try {
  b[10] = 1;
} catch (e) {
  console.log(`caught ${e.name}: ${e.message}`);
}
const later = await app.laterBag();
console.log(later === app.bag(), JSON.stringify(later));
console.log(app.maybeNaN(1), app.maybeNaN(null));
const h = app.held();
console.log(Object.keys(h).join(), h.Some.items === app.bag(), app.label(h.Some.box));
console.log(app.heldCount(h), app.heldCount("Nothing"), app.heldCount({ Some: { items: [1, 2, 3, 4, 5, 6, 7], box: h.Some.box } }));
console.log(app.nextChar("a"), app.nextChar("é"));
try {
  app.heldCount("Maybe");
} catch (e) {
  console.log(`caught ${e.name}: ${e.message}`);
}
console.log("exit", await app.done);
