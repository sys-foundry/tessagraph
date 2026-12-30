# Editing: who writes what, where

The question: "do we write in a `.yaml`, or is there an abstraction?"
Answer: **neither exclusively**. Three surfaces, one model, a file format that
stays readable.

---

## 1. The write path

```
  Browser (Document or Table view)
        │  PATCH /api/item/REQ-0002   {status, owner, attrs, body_md,
        │                               expected_revision: 4}
        ▼
  Server (Rust)  ── WorkItem (typed struct)
        │            ├─ workflow check (legal transitions)
        │            ├─ optimistic lock (expected revision)
        │            └─ text::patch_preserving()
        ▼
  items/REQ-0002.md   YAML front matter + Markdown body
        │
        ▼
  Index (local SQLite / team PostgreSQL) — single-file reindex
```

There is **no** hand-written YAML in the UI. The engineer sees a form (table
view) or a document block (document view); what travels is typed JSON; what is
stored is a text file.

## 2. Why the file stays in the middle

Because it is what makes possible what a database cannot: `git diff` in a
review, an archive readable in twenty years, exact restore by checkout. The
file is not an implementation detail: it is the fallback and review surface.
In an incident, a `git checkout` is enough.

It is also what enables manual editing: the file stays editable in VS Code,
and the tool does not "break" it on the next pass.

## 3. Surgical writes (not full rewrite)

The first implementation re-read then rewrote **the whole file** via
`serde_yaml::to_string`. Consequence: a comment, an unknown key
(`external_ticket: JIRA-4211`), key order — all vanished on the first UI save.

`text::patch_preserving()` fixes that: only blocks whose value changed are
rewritten; everything else is copied verbatim. Measured on a file carrying a
comment and a foreign key:

```diff
-status: draft
-revision: 1
+status: in_review
+revision: 2
```

Two lines. The comment and `external_ticket` are still there.

## 4. Two editors, one requirement

Optimistic locking: the client sends the revision it worked on
(`expected_revision`). If it no longer matches, the server refuses and returns
the current state — never a silent overwrite.

```
PATCH /api/item/REQ-0001 {status:"in_review", expected_revision:1}
→ HTTP 200  {"ok":true,"revision":2,"status":"in_review"}

PATCH /api/item/REQ-0001 {title:"Overwritten", expected_revision:1}
→ HTTP 409  {"error":"conflict",
             "message":"REQ-0001 was modified since you opened it
                        (your base revision 1, current 2)",
             "current_revision":2,
             "current":{...}}
```

The UI then reloads the block and flags the conflict. The file was not touched
by the losing request.

## 5. What the user can edit, and how

| Field | Table view | Document view | File | Validation |
|---|---|---|---|---|
| title | cell | block click | `title:` | non-empty |
| status | dropdown | (read) | `status:` | legal transition |
| owner | cell | (read) | `owner:` | free |
| attributes | dynamic columns | (read) | `attrs:` | keys required by type |
| body (prose) | — | Markdown editor | body | valid Markdown |
| links | — | — | `links:` | typed vocabulary |
| document sections | — | `doc move` | `docs/<ID>.yaml` | existing blocks |

The body is **Markdown**, not YAML: it is prose, it must stay diff-readable.
The front matter is the structured part; that is where typing and validation
apply.

## 6. Current limits, accepted

- **Conflict at artifact level, not field level.** Two people editing two
  different fields of the same artifact block each other (409) instead of
  merging. Per-field merge requires a patch journal; real work, not done.
- **No pessimistic locking** (reserve an artifact for 30 minutes). Useful in
  formal review, absent.
- **The body has no fine-grained history** in the UI: history is the VCS's,
  consultable outside the tool.
- **No real-time collaborative editing.** Two browsers do not see each other's
  keystrokes; they see a 409.

## 7. Editing without a UI

The file is a stable API, so manual editing remains a first-class path:

```bash
vim items/REQ-0002.md          # free editing, comments allowed
tessagraph check               # rules validate what was just written
tessagraph index sync          # the index catches up
git commit -am "REQ-0002: budget tightened"
```
