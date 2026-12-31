#!/usr/bin/env node
/** People at work on a project made by scripts/gen-users-corpus.py: each one
 * searches, opens objects and documents, reads tables, now and then saves a
 * title, and thinks in between. They all keep the live events open, as the web
 * interface does. Prints how long each action took to answer.
 *
 * usage: load-users.mjs PORT OBJECTS [people=100] [seconds=60] [think=5] [edits=0.05]
 */
import http from "node:http";

const [port, objects, people = 100, seconds = 60, think = 5, edits = 0.05] = process.argv.slice(2).map(Number);
if (!port || !objects) throw new Error("usage: load-users.mjs PORT OBJECTS [people] [seconds] [think] [edits]");

const PER_DOC = 200;
if (objects % PER_DOC) throw new Error(`OBJECTS must be a multiple of ${PER_DOC}`);
/** After this time without an answer, a request has failed. */
const PATIENCE = 60_000;
const KINDS = ["REQ", "ARC", "TC", "RSK"];
const agent = new http.Agent({ keepAlive: true, maxSockets: Infinity });
const times = new Map();
const errors = [];
let waiting = 0;

const pick = (n) => Math.floor(Math.random() * n);
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
/** Exponential, as the time between two actions of a person. */
const pause = () => sleep(-Math.log(1 - Math.random()) * think * 1000);
const anObject = () => {
  const i = pick(objects);
  return `${KINDS[Math.floor(i / PER_DOC) % 4]}-${String(i + 1).padStart(7, "0")}`;
};
const aDocument = () => `DOC-${String(pick(objects / PER_DOC)).padStart(5, "0")}`;

function call(action, method, path, body) {
  const text = body && JSON.stringify(body);
  const headers = text ? { "content-type": "application/json", "content-length": Buffer.byteLength(text) } : {};
  const start = performance.now();
  waiting++;
  return new Promise((done) => {
    const end = (status, answer) => {
      waiting--;
      if (!times.has(action)) times.set(action, []);
      times.get(action).push(performance.now() - start);
      if (status !== 200) errors.push(`${action}: ${status} ${answer.slice(0, 120)}`);
      done(status === 200 ? answer : null);
    };
    const request = http.request({ port, host: "127.0.0.1", method, path: `/api/${path}`, agent, headers }, (response) => {
      const parts = [];
      response.on("data", (part) => parts.push(part));
      response.on("end", () => end(response.statusCode, Buffer.concat(parts).toString()));
    });
    request.on("error", (error) => end(0, String(error)));
    request.setTimeout(PATIENCE, () => request.destroy(new Error("no answer")));
    request.end(text);
  });
}

/** Words to search for, from the titles of the project itself. */
async function someWords() {
  const words = new Set();
  for (let n = 0; n < 40; n++) {
    const page = JSON.parse((await call("", "GET", `items?doc=${aDocument()}&limit=200`)) ?? '{"items":[]}');
    for (const item of page.items) for (const word of item.title.split(" ")) words.add(word);
  }
  times.clear();
  return [...words];
}
const words = await someWords();
const aWord = () => words[pick(words.length)];

const actions = [
  [edits, async () => {
    const id = anObject();
    const item = JSON.parse((await call("open an object", "GET", `item/${id}`)) ?? "null");
    if (!item) return;
    await call("save", "PATCH", `item/${id}`, { actor: "load", base_revision: item.revision, title: `${item.title} x` });
  }],
  [0.35, () => call("search", "GET", `search?q=${encodeURIComponent(pick(2) ? aWord() : `${aWord()} ${aWord()}`)}`)],
  [0.3, () => call("open an object", "GET", `item/${anObject()}`)],
  [0.2, () => call("open a document", "GET", `doc/${aDocument()}`)],
  [1, () => call("rows of a table", "GET", `items?doc=${aDocument()}&limit=200`)],
];
function act() {
  let left = Math.random();
  for (const [share, action] of actions) {
    if (left < share) return action();
    left -= share;
  }
  return undefined;
}

function report() {
  const at = (sorted, share) => sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * share))].toFixed(0).padStart(8);
  console.log(`${"action".padEnd(18)}${"count".padStart(7)}${["p50", "p95", "p99", "max"].map((h) => h.padStart(8)).join("")}  (ms)`);
  for (const [action, list] of [...times].sort(([a], [b]) => a.localeCompare(b))) {
    list.sort((a, b) => a - b);
    console.log(`${action.padEnd(18)}${String(list.length).padStart(7)}${[0.5, 0.95, 0.99, 1].map((s) => at(list, s)).join("")}`);
  }
  console.log(`errors: ${errors.length}${errors.length ? ` (${errors.slice(0, 3).join(" | ")})` : ""}, unanswered: ${waiting}`);
  process.exit(errors.length || waiting ? 1 : 0);
}

for (let n = 0; n < people; n++) {
  const lost = (why) => errors.push(`live events: ${why}`);
  http.get({ port, host: "127.0.0.1", path: `/api/events?actor=person-${n}`, agent: false }, (r) => {
    if (r.statusCode !== 200) lost(r.statusCode);
    r.on("error", () => undefined).on("close", () => lost("closed")).resume();
  }).on("error", (error) => lost(error));
}
const end = Date.now() + seconds * 1000;
setTimeout(report, (seconds + 20) * 1000);
await Promise.all(
  Array.from({ length: people }, async () => {
    await sleep(Math.random() * think * 1000);
    while (Date.now() < end) {
      await act();
      await pause();
    }
  }),
);
report();
