# Roadmap

Tessagraph aims to cover, in time, what teams use in Polarion. This page orders
the missing parts by version, without dates.
[Comparison with Polarion](docs/polarion-comparison.md) gives the detail behind
it, feature by feature.

Only the next version is firm. The order of the others can change; to discuss it,
open an [issue](https://github.com/sys-foundry/tessagraph/issues).

## What guides every version

- **About 100 people at once, on a million objects**, with search and navigation
  that stay fluid. Each version is measured against this target, and a technical
  choice that cannot reach it is refused.
- **Little to learn.** Someone who knows a word processor and a spreadsheet can
  start without training.
- **The files stay the source of truth.** What a database holds is either an
  index that can be rebuilt, or data that has no place in the files, such as
  accounts.
- **Cryptography follows CNSA 2.0**, in hybrid form where relevant: see
  [Cryptography](#cryptography).

## 0.2.0: work as a team

- **Accounts, rights and audit trail.** Sign-in through an existing identity
  provider rather than a home-made one, roles for each project, and a record of
  who did what. Comments and approvals carry the name of the signed-in person.
- **Access tokens** for scripts and other tools, with the rights of their owner.
- **Administration pages** in the web interface: people and roles, then object
  types, attributes, workflow, document types and templates. The server already
  has the routes for the project settings; the interface does not use them yet.
- **An icon for each object type**, chosen with a search among the Tabler Icons
  built into the application, and stored with the project.
- **A server ready for large projects.** Today the server and the page load every
  object of a project. They must ask the index for what is on screen.
- **A container image** with each release.
- **Inventory of the cryptography**, done with this version because accounts add
  passwords, sessions and tokens.

Three defects of 0.1.0 come first, because reviews and traceability rely on them:

- A decision taken in the web interface (reviewed, approved, rejected) is stored
  as an attribute of the object. It is missing from the approvals and from the
  sealed review file.
- The sealed review file leaves out the replies to comments, and stops without a
  message after 500 objects and 200 entries of the audit trail.
- An object is suspect when the *file* of its target was changed on a later day. A
  change on the same day goes unnoticed, and a `git clone` resets the dates, so
  the warning disappears. The link must record the revision that was accepted.

## 0.3.0: write as in a word processor

- One continuous page to type in, instead of one editor for each object, with
  free text between objects.
- Pictures and attached files, added by paste or by drag and drop.
- Every attribute editable in the interface, and rows of tables too.
- Comments on a passage of text, and mentions of a person.
- See who is on the same document, and work on it together without conflicts.
- Import of a Word document, with its headings turned into sections and its
  paragraphs into objects.

## 0.4.0: draw and approve

- **System architectures drawn by hand**, over several A3 or A4 sheets. Today the
  program places the blocks itself. What is missing:
  - an editor in the web interface to place, nest and connect the blocks, and to
    name what travels on a connection;
  - blocks that are objects of the project, linked to their requirements;
  - cross-references between sheets that follow each change, and lead to the
    other sheet with a click;
  - one small text file for each sheet, so that git shows what moved.
- **Links made in two clicks**, in a document or in a table: click the padlock in
  the margin of an object, then the padlock of another one, even in another
  document. A menu asks for the type of link when several are possible. A list
  shows the links of each object, and those to check again.
- **Contents frozen by the workflow.** An object that is in review, or further, no
  longer accepts a change of its text or of its links; it must go back to draft
  first. The states that allow changes are set for each object type, and the
  server and the command line apply them too. Today nothing is frozen.
- Review campaigns for a document or a baseline: reviewers, due date, progress.
- Statuses of your own, and conditions on a transition, such as "all links are
  checked" or "two approvals".
- Electronic signature: the person signs in again to sign a given revision, and
  the meaning of the signature is kept.
- Notifications by e-mail for the objects and documents that you follow.
- **Collections of documents.** A baseline says what the project was at one
  moment. A collection says what goes together for a purpose: the specification,
  the test plan and the risk file of a release or of an audit, each at the
  baseline chosen for it. Today a collection only lists objects, on the command
  line. What is missing:
  - documents as members, each at a given baseline or in its current state;
  - pages in the web interface to create, fill, compare and print a collection;
  - a closed state that holds: today, a released collection can still gain or
    lose objects, and a new release replaces the former one without a trace;
  - a check that shows the links leaving the collection, before it is closed;
  - a review campaign on a whole collection, and a new collection started from
    a former one for the next release.

## 0.5.0: test

- Test steps and expected results as real fields, edited in the interface.
- Test runs executed in the browser, step by step, with evidence attached and a
  defect created from a failure.
- Import of automated results in the JUnit XML format.

## 0.6.0: trace and reuse

- Coverage matrix, impact analysis, and the list of suspect objects in the web
  interface. They exist today on the command line or in the API.
- Saved searches, shared with the project, and filters on any attribute.
- Dashboards: coverage, progress and open risks, on screen and as PDF.
- Links between objects of different projects.
- Reuse of a document in another project, with the changes of the original
  proposed later.
- Branches of a document, compared and merged in the interface.

## 0.7.0: exchange with other tools

- ReqIF import and export, which is also the way out of Polarion, Codebeamer or
  DOORS.
- Editing an exported Excel file and importing it back over the same objects.
  The same for Word comes after.
- A documented and stable HTTP API, with webhooks.
- Tools behind the automation entry point (`tessagraph mcp`), so that an AI
  assistant can search, read and propose changes with the rights of its user. A
  few tools for real tasks, with a preview before each write.
- Links to tickets and commits of a forge, then OSLC.

## 1.0

- File formats and API that no longer change without a migration.
- The target of 100 people and a million objects reached and published in
  [Benchmark](docs/benchmark.md).
- Cryptography aligned with CNSA 2.0.
- A tested upgrade, backup and restore procedure.

## Later

- Product variants, chosen by features.
- An idea, not decided: icons for the statuses and for the values of a field.
- Risk analysis tables such as FMEA, with their computed levels.
- Faster or optional engines for search and storage. The current search engine,
  Tantivy, is a solid base; no change is planned.

## Not planned

- Time sheets, resource planning, Gantt charts and build management: other tools
  do this well, and a link to them is enough.
- A wiki or a language for scripted pages: documents, dashboards and Typst
  templates cover the need.
- The Polarion API, or its file formats.

## Cryptography

The inventory covers TLS, passwords, tokens, the review seal and the audit trail.
The code is then brought in line with the CNSA 2.0 algorithms and their
recommended parameters:

- encryption: AES-256;
- key establishment: ML-KEM-1024;
- signatures: ML-DSA-87, or LMS/XMSS for software signing;
- hashing: SHA-384 or SHA-512.

Hybrid schemes, which combine a post-quantum and a classical algorithm, are
preferred wherever relevant: for key establishment (for example ML-KEM-1024 with
ECDH P-384) and for signatures (for example ML-DSA-87 with ECDSA P-384). These
pairs are examples; the final choice comes with the inventory.
