/** Text of a statement as the editor writes it, with the references put back.
 *
 * The editor escapes every bracket of the plain text, so `[[REQ-0001]]` would
 * be saved as `\[\[REQ-0001\]\]`, which is no longer a reference. */
export function keepRefs(md: string): string {
  return md.replace(/\\?\[\\?\[((?:[A-Za-z0-9.:-]|\\?_)+)\\?\]\\?\]/g, (_, id: string) => `[[${id.replace(/\\_/g, "_")}]]`);
}
