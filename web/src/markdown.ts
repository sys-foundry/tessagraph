/** Text of a statement as the editor writes it, with the references put back.
 *
 * The editor escapes every bracket of the plain text, so `[[REQ-0001]]` would
 * be saved as `\[\[REQ-0001\]\]`, which is no longer a reference. */
export function keepRefs(md: string): string {
  return md.replace(/\\?\[\\?\[((?:[\w.:-]|\\_)+)\\?\]\\?\]/g, (_, id: string) => `[[${id.replace(/\\_/g, "_")}]]`);
}

/** An escaped character, a fenced block or an inline code: read as they are. */
const VERBATIM = /\\[\s\S]|^ {0,3}(`{3,}|~{3,})[^\n]*\n[\s\S]*?(?:^ {0,3}\1[`~]*[ \t]*$|(?![\s\S]))|(`+)(?!`)[\s\S]*?[^`]\2(?!`)/gm;

/** Applies `change` to the text outside of code. */
function outsideCode(md: string, change: (text: string) => string): string {
  let out = "";
  let at = 0;
  for (const m of md.matchAll(VERBATIM)) {
    out += change(md.slice(at, m.index)) + m[0];
    at = m.index + m[0].length;
  }
  return out + change(md.slice(at));
}

/** `<`, `>` and `&` as typed: the editor writes them as HTML entities, which
 * the documents would print letter by letter. */
function keepSigns(md: string): string {
  // At the start of a line, a bare `>` would open a quote.
  const quoteSafe = md.replace(/^([ \t]*)&gt;/gm, "$1\\>");
  return outsideCode(quoteSafe, (text) =>
    text.replace(/&(lt|gt|amp);/g, (_, name: string) => ({ lt: "<", gt: ">" })[name] ?? "&"),
  );
}

/** What is saved for a statement written in the rich editor. */
export function savedMarkdown(md: string): string {
  return keepSigns(keepRefs(md));
}

/** Drops what changes the layout of the Markdown but not its meaning. */
function meaning(md: string): string {
  return md
    .replace(/\\([!-/:-@[-`{-~])/g, "$1")
    .replace(/^([ \t]*)[*+] /gm, "$1- ")
    .replace(/^[ \t]*\|.*$/gm, (row) => row.replace(/-{2,}/g, "-").split("|").map((cell) => cell.trim()).join("|"))
    .replace(/\s+/g, " ")
    .trim();
}

/** Whether the rich editor gives back the statement that it was given. If not,
 * it does not know a part of it (image, check box, footnote...) and saving its
 * text would remove that part from the file. */
export function sameStatement(source: string, written: string): boolean {
  return meaning(source) === meaning(written);
}
