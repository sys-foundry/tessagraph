/** Puts the library Tabler Icons (MIT) in `public/assets/icons`, in small files that
 * the pages read on demand: `<first letter>.json` gives the drawing of each
 * name, `words.json` what one may look for. The server embeds them with
 * the rest of the interface. */
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const at = (path) => fileURLToPath(new URL(path, import.meta.url));
const read = (name) => JSON.parse(readFileSync(at(`node_modules/@tabler/icons/${name}.json`), "utf8"));
const nodes = read("tabler-nodes-outline");
const about = read("icons");

const parts = {};
const words = {};
for (const [name, shapes] of Object.entries(nodes)) {
  // The fifty icons with a filled part are left out: one line, one drawing.
  if (shapes.some(([tag, given]) => tag !== "path" || given.fill)) continue;
  (parts[name[0]] ??= {})[name] = shapes.map(([, given]) => given.d).join("");
  words[name] = [...new Set([about[name]?.category ?? "", ...(about[name]?.tags ?? [])].map((w) => String(w).toLowerCase()))].filter(Boolean).join(" ");
}

rmSync(at("public/assets/icons"), { recursive: true, force: true });
mkdirSync(at("public/assets/icons"), { recursive: true });
for (const [name, content] of Object.entries({ ...parts, words })) writeFileSync(at(`public/assets/icons/${name}.json`), JSON.stringify(content));
