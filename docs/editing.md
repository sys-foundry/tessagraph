# Editing

You can edit a project in the web interface, on the command line or in a text
editor. All three change the same files, and the same rules apply.

## What happens when you save

```
Browser            PATCH /api/item/REQ-0002
   │               { "status": "in_review", "base_revision": 4 }
   ▼
Server             1. is the transition allowed by the workflow?
   │               2. did somebody change the same field since revision 4?
   │               3. rewrite only the lines that change
   ▼
items/REQ-0002.md  source of truth, ready for git diff
   │
   ▼
Index              this file only
```

The interface sends typed data and never asks you to write YAML.

## Your file stays yours

Tessagraph replaces the lines whose value changes and copies the others as they
are. Your comments, the order of the keys and the keys that Tessagraph does not
know survive a save from the interface:

```diff
-status: draft
-revision: 1
+status: in_review
+revision: 2
 external_ticket: JIRA-4211   # still here
```

## When two people edit the same object

The browser sends the revision it started from. The server compares field by
field:

- If you changed different fields, both changes are kept.
- If you changed the same field, the server answers `409` and leaves the file as
  it is. The interface shows the conflict, and you decide.

```json
{
  "error": "conflict",
  "message": "REQ-0001 was modified since you opened it (your base revision 1, current 2)",
  "expected_revision": 1,
  "current_revision": 2,
  "current": {
    "conflicts": [
      {
        "field": "title",
        "attempted": "Stop within 35 m",
        "current": "Stop within 38 m",
        "changed_at_revision": 2
      }
    ]
  }
}
```

Two browsers do not show each other's typing, and an object cannot be reserved.

## In a text editor

```bash
$EDITOR items/REQ-0002.md
tessagraph check                  # apply the rules to what you wrote
git commit -am "REQ-0002: shorter latency budget"
```

Increase `revision` when the meaning of the object changes. A server that is
already running reads the files that you changed outside, or that `git pull`
brought, within a second or so. Reload the page to see them. While a file cannot
be read, it keeps serving the last valid state.

## What can be edited where

| Field | Interface | File |
|---|---|---|
| Title | Side panel, grid | `title:` |
| Owner, section, context | Side panel | `owner:`, `section:`, `context:` |
| Status | Side panel, grid; only the allowed transitions | `status:` |
| Text | Document view, grid | Markdown body |
| Rationale | Document view, grid | `attrs: rationale:` |
| Other attributes | Not yet | `attrs:` |
| Links | Side panel | `links:` |
| Sections of a document | Document view, or `tessagraph doc` | `.tessagraph/docs/<DOC>.yaml` |

The document view has a rich editor for paragraphs, headings, lists, quotes,
code, links and tables. When a text holds something else, such as an image, a
check box or a footnote, its card shows the Markdown, so that saving never
removes it.

Objects that come from a [table](configuration.md#tables) are read-only in the
interface.
