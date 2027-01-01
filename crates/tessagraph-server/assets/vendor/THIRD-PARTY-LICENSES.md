# Third-party components

## Web interface

The program serves these components itself: nothing is loaded from a CDN.
Exact versions are in `web/package-lock.json`, or in the file itself for a
component that is stored in this repository.

| Component | Use | Licence | Project |
|---|---|---|---|
| Vue | Interface | MIT | <https://github.com/vuejs/core> |
| Tiptap | Document editor | MIT | <https://github.com/ueberdosis/tiptap> |
| ProseMirror | Text model under Tiptap | MIT | <https://github.com/ProseMirror> |
| Marked | Markdown reading | MIT | <https://github.com/markedjs/marked> |
| RevoGrid | Grid view | MIT | <https://github.com/revolist/revogrid> |
| Floating UI | Menu position | MIT | <https://github.com/floating-ui/floating-ui> |
| Tabler Icons | Icons of the interface, in `web/src/components/Icon.vue`, and icons of the item types | MIT | <https://github.com/tabler/tabler-icons> |
| AG Grid Community | Grid, stored in `assets/aggrid` | MIT | <https://github.com/ag-grid/ag-grid> |
| typst.ts | Typst preview, stored in `assets/ui` | Apache-2.0 | <https://github.com/Myriad-Dreamin/typst.ts> |

The server also embeds a copy of
[tiny_http](https://github.com/tiny-http/tiny-http), under MIT or Apache-2.0, in
`crates/tiny_http`. The licences of the Rust dependencies are checked in the CI
against the list in `deny.toml`.

## Diagram layout

The program contains `elk-layout` 0.12.7 and its `org-eclipse-elk-*` parts, a Rust
port of the [Eclipse Layout Kernel](https://eclipse.dev/elk/), without any change.
They are offered under EPL-2.0 or GPL-3.0-or-later; Tessagraph uses and
distributes them under the
[Eclipse Public License 2.0](https://www.eclipse.org/legal/epl-2.0/).

Their source code is available from <https://crates.io/crates/elk-layout/0.12.7>
and <https://github.com/openedges/elk-rs>. Their contributors give no warranty and
accept no liability, as the licence says. This licence covers these components
only: the code of Tessagraph stays under MIT or Apache-2.0.

## Tabler Icons

```text
MIT License

Copyright (c) 2020-2026 Paweł Kuna

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
