# Acronyms (`ABR` objects)

## Why an object, not a Typst package

Packages exist — [`i-am-acro`](https://typst.app/universe/package/i-am-acro/),
`acrotastic`, `abbr`, `abbrev` — and they display well: expansion at first
occurrence, suffixes, multi-language.

None of them knows what a repository artifact is. Here, an acronym needs an ID,
a lifecycle, review, and a share in document coverage. That is what the Rust
engine provides; Typst only consumes it.

## Declaring an acronym

```bash
tessagraph new acronym "Engine control unit" --attr short=ECU --doc SRS --section 1.1
```

| Source | Role |
|---|---|
| type | `acronym`, prefix `ABR` |
| `attrs.short` | the short form — **the only required field**: without it the object exists but is never expanded |
| `title` (or `attrs.long`) | the expanded form |
| body | the definition, reused in the list |

## What rendering does automatically

1. **First-occurrence expansion**, once per document: `ECU` →
   `Engine control unit (ECU)`, then `ECU` alone.
2. **List at the top of the document**, restricted to acronyms **actually
   used** — no ghost list of declared-but-never-written short forms.
3. **Code protection**: a short form in backticks or a fenced block is never
   rewritten (`ECU --force` stays intact).

The mechanism lives in `crates/tessagraph-core/src/acronym.rs`, wired into
`render.rs` in two passes: one probe pass collects the short forms in use, the
second expands and inserts the list.

## Accepted limits

- **No plural handling**: `ECUs` is not matched (a rule per language would be
  needed). Write the short form in the singular.
- **No detection of undeclared acronyms**: the engine expands what is declared,
  it does not invent. An `acr check` pass (undeclared usage, unused
  declaration) is the natural extension — `Expander::unused()` already exposes
  half of the work.
- **Project scope**: the registry belongs to the repository, not to a document.
  An acronym defined for one subsystem is expanded in every document;
  `attrs.doc` does not filter yet.

## Auditing: `tessagraph acr check`

```bash
tessagraph acr check          # human-readable report, exit 1 on error
tessagraph acr check --json   # for tooling
tessagraph acr list           # declared registry
```

| Code | Severity | What it catches |
|---|---|---|
| `E-ACR-01` | error | acronym without `attrs.short`, or a short form that is not one (`too-long`) |
| `E-ACR-02` | error | the same short form declared twice with **different** expanded forms |
| `W-ACR-03` | warning | short form used at least twice without a declaration, with the command to create it |
| `W-ACR-04` | warning | declared short form never used in the repository |

Findings also surface in `tessagraph check`, the UI dashboard and
`tessagraph gate` — a quality rule that only applies to a command nobody runs
is not a rule.

**False positives**: the scan keeps 2–5 character tokens with at least two
capitals and at most one lowercase, outside code. `PDF`, `ECU`, `4x4` pass;
so do `The`, `system`, `TODO` (3 capitals) — hence the two-occurrence
threshold before W-ACR-03: a single hit may be a common English acronym, two
hits in one repository is a missing declaration.
