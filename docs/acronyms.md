# Acronyms

An acronym is an object like a requirement: it has an identifier, a status and a
review. Tessagraph expands it in printed documents and reports the ones that you
forgot to declare.

## Declare an acronym

```bash
tessagraph new acronym "Engine control unit" -a short=ECU --doc SRS --section 1.1
```

| Part | Role |
|---|---|
| Identifier | Starts with `ABR` |
| Attribute `short` | The short form. **Required**: without it, nothing is expanded |
| Title, or attribute `long` | The long form |
| Text | The definition, shown in the list |

## What happens in documents

1. The first `ECU` becomes `Engine control unit (ECU)`. The next ones stay as they
   are.
2. A list of the acronyms that the document really uses appears at its start.
3. Code is never changed: `ECU --force` between backticks stays the same.

## Audit

```bash
tessagraph acr check          # report; exit code 1 on an error
tessagraph acr check --json   # the same, for a script
tessagraph acr list           # declared acronyms
```

| Code | Severity | Meaning |
|---|---|---|
| `E-ACR-01` | Error | No short form, or an invalid one |
| `E-ACR-02` | Error | One short form declared twice, with different meanings |
| `W-ACR-03` | Warning | A short form used at least twice and not declared |
| `W-ACR-04` | Warning | A declared acronym that no object uses |

These findings also appear in `tessagraph check` and count in `tessagraph gate`.

**What counts as an acronym.** A word of 2 to 5 characters with at least two
capital letters, outside code. A word such as `TODO` matches too, which is why
`W-ACR-03` waits for the second use.

## Limits

- **No plural**: `ECUs` is not recognised. Write the short form in the singular.
- **One list for the project**: an acronym declared for one subsystem is expanded
  in every document.

[Packages for Typst](https://typst.app/universe/package/i-am-acro/) also expand
acronyms. They do not know the objects of a project, which is why Tessagraph does
this work itself.
