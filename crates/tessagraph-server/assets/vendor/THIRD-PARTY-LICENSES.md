# Third-party components of the web interface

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
| AG Grid Community | Grid, stored in `assets/aggrid` | MIT | <https://github.com/ag-grid/ag-grid> |
| typst.ts | Typst preview, stored in `assets/ui` | Apache-2.0 | <https://github.com/Myriad-Dreamin/typst.ts> |

The server also embeds a copy of
[tiny_http](https://github.com/tiny-http/tiny-http), under MIT or Apache-2.0, in
`crates/tiny_http`. The licences of the Rust dependencies are checked in the CI
against the list in `deny.toml`.
