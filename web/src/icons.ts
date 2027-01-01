/** The icon library, Tabler Icons: read by its first letters, on demand. */
import { reactive } from "vue";

/** What a type shows before somebody chooses. */
const OF_KIND: Record<string, string> = {
  requirement: "file-description",
  arch: "sitemap",
  testcase: "checklist",
  risk: "alert-triangle",
  defect: "bug",
  change: "replace",
  sop: "book",
};
export const DEFAULT_ICON = "cube";
export const iconOf = (kind: string, chosen = ""): string => chosen || OF_KIND[kind] || DEFAULT_ICON;

type Drawings = Record<string, string>;
const parts = reactive(new Map<string, Drawings>());
const asked = new Map<string, Promise<void>>();
/** Identifiers come from the files of the project: `constructor` is no icon. */
const own = (from: Drawings | undefined, name: string): string | undefined => (from && Object.hasOwn(from, name) ? from[name] : undefined);

async function read(part: string): Promise<Drawings> {
  const reply = await fetch(`/assets/icons/${part}.json`);
  // No icon starts with this sign.
  if (reply.status === 404 && part.length === 1) return {};
  if (!reply.ok) throw new Error(`HTTP ${reply.status}`);
  return (await reply.json()) as Drawings;
}

function load(part: string): Promise<void> {
  let going = asked.get(part);
  if (!going) {
    going = read(part).then(
      (found) => void parts.set(part, found),
      // Asked again by the next page that needs it.
      () => void asked.delete(part),
    );
    asked.set(part, going);
  }
  return going;
}

/** Drawing of an icon; the default one when the name is unknown, and nothing
 * while it is being read. */
export function drawing(name: string): string {
  const part = /^[a-z0-9]/.exec(name)?.[0];
  if (part && !parts.has(part)) {
    void load(part);
    return "";
  }
  return own(parts.get(part ?? ""), name) ?? (name === DEFAULT_ICON ? "" : drawing(DEFAULT_ICON));
}

/** `false` once it is certain that the library does not hold this name. */
export function known(name: string): boolean {
  const from = parts.get(name.charAt(0));
  return !from || own(from, name) !== undefined;
}

let words: Promise<[string, string][]> | undefined;
/** The names that match every word typed, the closest first. */
export async function findIcons(typed: string): Promise<string[]> {
  words ??= read("words").then(Object.entries, (err: unknown) => {
    words = undefined;
    throw err;
  });
  const needles = typed.toLowerCase().split(/[\s-]+/).filter(Boolean);
  const rank = (name: string): number => (name === needles.join("-") ? 0 : needles.every((n) => name.split("-").includes(n)) ? 1 : needles.every((n) => name.includes(n)) ? 2 : 3);
  return (await words)
    .filter(([name, about]) => needles.every((n) => name.includes(n) || about.includes(n)))
    .map(([name]) => ({ name, at: rank(name) }))
    .sort((a, b) => a.at - b.at || a.name.length - b.name.length || a.name.localeCompare(b.name))
    .map((f) => f.name);
}
