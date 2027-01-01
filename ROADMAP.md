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

## Delivered

- **0.2.0, work as a team** (1 January 2027): accounts, roles, access tokens and a
  journal; administration pages and an icon for each object type; a server that
  answers a hundred people on a million objects; a `Dockerfile`; signed releases; the
  inventory of the cryptography. Reviews and suspect links were made reliable, and
  the printed sheets follow ISO 5457 and ISO 7200 more closely.
- **0.1.0, first public version** (31 December 2026): objects, links, documents,
  baselines, reviews and the release gate.

The [changelog](CHANGELOG.md) gives the detail.

## 0.3.0: write as in a word processor

- One continuous page to type in, instead of one editor for each object, with
  free text between objects.
- Pictures and attached files, added by paste or by drag and drop.
- Every attribute editable in the interface, and rows of tables too.
- Comments on a passage of text, replies in the interface, and mentions of a
  person.
- See who is on the same document, and work on it together without conflicts.
- Import of a Word document, with its headings turned into sections and its
  paragraphs into objects.

## 0.4.0: draw and compare

**Diagrams generated from the data.** A diagram is a view of the objects of the
project, placed automatically, not a drawing kept beside them. Today it can only
show the objects of one document. What is missing:

- **Objects taken from several documents**, so that the same project has a functional
  view of its systems and a view of its equipment, with the function (`=`), product
  (`-`) and location (`+`) aspects of IEC 81346.
- **Frames** around the blocks, by redundant division or by location, side by side in
  bands, with one level of nesting.
- **Interfaces as objects**: an interface joins two blocks, holds the table of its
  signals, and follows a typical that gives its look. The line on the sheet stays
  single; the signals are in the table.
- **Sheets kept in git**: one small text file says what a sheet shows, another keeps
  the place of each block and the route of each link. Adding a block leaves the
  others where they are. The direction of reading is a choice, downwards at first.
- **A palette with a search**: drag an object onto the sheet and it takes its place
  with the links it already has, or create it if it does not exist. Each gesture
  answers at once, with the mouse or the keyboard.
- **Links made in two clicks**, in a document, a table or a diagram: click the padlock
  of an object, then the padlock of another one, even in another document. A menu asks
  for the type of link when several are possible.
- **Two versions compared on the sheet itself**, on screen and as PDF, with what was
  added, removed or changed marked. Blocks and links that did not change keep their
  place and their route, so that only the real differences stand out.
- Cross-references that follow each change, and lead to the other sheet with a click.

## 0.5.0: approve and assemble

- **Links reviewed apart from the text.** A link is proposed by one person and
  approved by another, one by one or many at once, without a new revision of the
  objects it joins. The approval records who, when, and the exact content at both
  ends; a change at either end asks for a new check. The text of an approved object
  no longer changes unless the object goes back to draft. Today nothing prevents
  it, and a new link raises the revision of the object.
- Review campaigns for a document or a baseline: reviewers, due date, progress.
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

## 0.6.0: complete diagrams

- Blocks arranged in a matrix of two by two, for redundant divisions.
- Security zones and conduits, in the sense of IEC 62443, apart from the divisions.
- Closed boxes: a block that stands for its content, with a sheet for the detail.
- The look of a block chosen by a rule on its properties.

## 0.7.0: test and keep safe

- Test steps and expected results as real fields, edited in the interface.
- Test runs executed in the browser, step by step, with evidence attached and a
  defect created from a failure.
- Tests with parameters: the same test played with several sets of values, and a
  result kept for each.
- Tests away from the network: a run goes out as an Excel file, is filled on site,
  and comes back. A result for a test that changed meanwhile is reported, not
  imported in silence.
- Import of automated results in the JUnit XML format.
- **Backup, restore and upgrade that you can rehearse.** One command saves all that
  a server needs, the accounts and the journal included; another restores it
  elsewhere and checks it. An upgrade is tried on a copy first, with a documented
  way back.

## 0.8.0: trace

- **A sheet that follows the links.** Needs, requirements, design and tests stand
  side by side, one level of links after the other, and are edited in place as in a
  spreadsheet:
  - create an object, or link an existing one, from its cell: the type and the link
    are known from the column, and only what the project allows is offered;
  - choose the levels, the columns and the filters, and save them as a view, shared
    and versioned with the project;
  - start from a document, a collection or a search, at the current state or at a
    baseline;
  - rows loaded as you scroll, so that a large project stays fluid.
- **Requirements traceability matrices (RTM)**, as ready-made views of this sheet:
  coverage gaps and suspect links stand out, and the matrix comes out in Excel and
  PDF. It lists the links that exist, not one cell for each possible pair: that is
  what slows down `tessagraph matrix` today.
- Impact analysis in the web interface, and **a change tried before it is saved**:
  see which objects would become suspect. Then the list of suspect objects, handled
  one by one or many at once.
- Saved searches, shared with the project, and filters on any attribute.
- **Checks on the wording of requirements**: vague words, several requirements in
  one, a value without a unit. The project chooses the rules; no AI is involved.
- A warning when a new object looks like an existing one, while its title is typed.

## 0.9.0: approve and prove

- Statuses of your own, and conditions on a transition, such as "all links are
  checked" or "two approvals".
- Electronic signature: the person signs in again to sign a given revision, and
  the meaning of the signature is kept.
- Checklists for a review: each reviewer answers the same questions, and the
  answers stay with the approval.
- Notifications by e-mail for the objects and documents that you follow.
- **Risk analysis** such as FMEA, as a view of the sheet of 0.8.0: computed levels,
  and links to the requirements that reduce the risk and the tests that prove it.
- **An audit file in one export**: the chain from the requirement and the risk to
  the test and its evidence, with the approvals, for one baseline or collection.
- Dashboards: coverage, progress and open risks, on screen and as PDF.
- **A first tool qualification file**, for teams that have to justify their tools
  under ISO 26262, EN 50128 or IEC 61508: what Tessagraph is meant to do, how each
  function is tested, and its known limits. It helps such a case; it is not a
  certificate.

## 0.10.0: exchange with other tools

- **Move a project from Polarion, and back to it**, so that trying Tessagraph
  commits nobody:
  - through the Polarion REST API, by a command that can be run again: documents,
    objects, fields, links, attached files, comments, test cases and their results;
  - a trial run first, then a report of what was moved, changed or left out;
  - the Polarion identifier kept on each object, to follow old references and to
    find the same object on the way back;
  - the past kept as an archive, not replayed: the Polarion API writes neither old
    revisions nor the date of a former approval.

  MCP is not the channel for the bulk of the data: an AI assistant would read each
  object, at a cost, without a guarantee that nothing is missing. It can help before
  and after, to match fields and statuses, or to question the result.
- ReqIF import and export, for Codebeamer, DOORS and exchanges with a partner. It
  carries requirements and their links, not test results or reviews.
- Editing an exported Excel file and importing it back over the same objects.
  The same for Word comes after.
- A documented and stable HTTP API, with webhooks.
- Tools behind the automation entry point (`tessagraph mcp`), so that an AI
  assistant can search, read and propose changes with the rights of its user. A
  few tools for real tasks, with a preview before each write.
- Links to tickets and commits of a forge, then OSLC.
- **Code next to the requirements**: the files changed for a requirement, and the
  commits that name none.

## 0.11.0: reuse

- Links between objects of different projects.
- Reuse of a document in another project, with the changes of the original
  proposed later.
- Branches of a document, compared and merged in the interface.
- **Project templates**, to start from a model, with some arranged for a standard:
  ISO 26262, ISO 14971, IEC 62304 and IEC 61511. They give a structure and rules, not
  the text of the standard.

## 0.12.0: make it last

- File formats and API that no longer change without a migration.
- The target of 100 people and a million objects still met with all the functions
  above, and measured again in [Benchmark](docs/benchmark.md).
- Cryptography aligned with CNSA 2.0.
- The tool qualification file complete, and produced again for each version.
- Upgrade, backup and restore rehearsed from every version since 0.7.0.

## Later

- Product variants, chosen by features.
- An idea, not decided: icons for the statuses and for the values of a field.
- Ideas for instrumentation and control, not decided: lists of inputs and outputs,
  cables and terminals; cause and effect matrices; safety attributes of IEC 61511;
  equipment models of ISA-88; exchange with PLCopen XML, AutomationML, DEXPI and
  electrical CAD.
- Faster or optional engines for search and storage. The current search engine,
  Tantivy, is a solid base; no change is planned.

## Not planned

- Time sheets, resource planning, Gantt charts and build management: other tools
  do this well, and a link to them is enough.
- A wiki or a language for scripted pages: documents, dashboards and Typst
  templates cover the need.
- Answering as a Polarion server, with its API or its file formats. Calling the
  Polarion API to move a project is another matter, planned in 0.10.0.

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

[Cryptography](docs/cryptography.md) holds the inventory: what is aligned, and
what is left.
