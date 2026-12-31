# Comparison with Polarion

What Tessagraph 0.1.0 does next to Polarion, and the version that should bring
what is missing. The [roadmap](../ROADMAP.md) explains the order.

The Polarion side comes from public sources: the 304 operations of its REST API,
as listed by [polarion-mcp](https://github.com/phillipboesger/polarion-mcp), its
[glossary](https://docs.plm.automation.siemens.com/content/polarion/20/help/en_US/user_and_administration_help/glossary.html)
and the [notes of release 2612](https://blogs.sw.siemens.com/polarion/polarion-alm-2612-whats-new-and-noteworthy/).
Nobody tested a Polarion server for this page. The Tessagraph side was read in
the code.

**Yes**: usable today. **Partly**: a part is missing, or it exists only on the
command line. **No**: absent.

## Objects

| Polarion | Tessagraph 0.1.0 | Planned |
|---|---|---|
| Work items with types and custom fields | **Yes**, in `schema.yaml`. The interface edits the rationale but no other attribute | 0.3.0 |
| Lists of values, for each project or for all | **Partly**: for each project | 0.2.0, in the administration pages |
| Workflow with actions, conditions and required fields | **Partly**: transitions for each type, six fixed statuses, no condition | 0.5.0 |
| Attachments | **No** | 0.3.0 |
| Comments | **Partly**: on an object. Replies exist in the API; the interface does not show them | 0.2.0 for replies, 0.3.0 for a passage of text |
| Approvals by named people | **Partly**: names are not verified. In 0.1.0, a decision taken in the interface does not reach the review file; fixed for 0.2.0 | 0.2.0 |
| Followed objects, notifications | **No** | 0.5.0 |
| History of each object | **Yes** | |
| Change of many objects at once | **Partly**: paste in the grid; status in the API | 0.3.0 |

## Documents

| Polarion | Tessagraph 0.1.0 | Planned |
|---|---|---|
| LiveDoc: free text and objects in one page | **Partly**: sections and objects, one editor for each object | 0.3.0 |
| Several people in one document | **Partly**: a conflict on a field is detected, not avoided | 0.3.0 |
| Import from Word, round trip with Word | **No** | 0.3.0 for the import, after 0.7.0 for the round trip |
| PDF export | **Yes**, with templates that you can edit | |
| Comparison of two states | **Yes**, on screen and as PDF | |
| Branch, reuse and merge of documents | **No** in the tool; git can do it on the files | 0.6.0 |
| Variants chosen by features | **No** | Later |
| Document signature | **Partly**: a seal proves that the review file is unchanged; it covers neither the text of the document nor the identity of the person | 0.5.0 |

## Traceability

| Polarion | Tessagraph 0.1.0 | Planned |
|---|---|---|
| Typed links with rules | **Yes** | |
| Coverage matrix | **Partly**: command line and PDF | 0.6.0 |
| Impact analysis | **Partly**: API only | 0.6.0 |
| Suspect links | **Partly**: command line, based on file dates | 0.2.0 for the rule and the links of the open object, 0.6.0 for the list in the interface |
| Links to another project, to a web address, to OSLC | **No** | 0.6.0, then 0.7.0 |
| Baselines | **Yes**, for the project, a document or a collection | |
| Collections: documents that go together, each at a chosen revision, open or closed | **Partly**: collections of objects, on the command line. A release does not close them | 0.4.0 |

## Tests

| Polarion | Tessagraph 0.1.0 | Planned |
|---|---|---|
| Test cases | **Yes** | |
| Test steps and their results | **Partly**: steps are lines of the attribute `steps`, results are given by step number on the command line, and the PDF joins them. The interface does not know them | 0.5.0 |
| Test runs, templates, campaigns | **Partly**: one run for each case, on the command line | 0.5.0 |
| Test parameters | **No** | 0.5.0 |
| Import of xUnit and Excel results | **No** | 0.5.0 for xUnit |
| Evidence attached to a result | **No** | 0.5.0 |

## Search and reports

| Polarion | Tessagraph 0.1.0 | Planned |
|---|---|---|
| Full-text search and query language | **Yes**, on the identifier, title, text and attributes | |
| Saved queries | **Partly**: collections made from a query, on the command line | 0.6.0 |
| Table, tree and matrix views | **Partly**: grid and diagrams | 0.6.0 |
| Pages with report widgets, dashboards | **No** | 0.6.0 |

## Planning

| Polarion | Tessagraph 0.1.0 | Planned |
|---|---|---|
| Plans, releases, iterations | **No** | A baseline or a collection covers the release scope |
| Estimates, time spent, Gantt chart | **No** | Not planned |

## Administration

| Polarion | Tessagraph 0.1.0 | Planned |
|---|---|---|
| Accounts, groups, single sign-on | **No** | 0.2.0 |
| Roles and permissions | **No** | 0.2.0 |
| Administration pages | **No**: text files, versioned with the project | 0.2.0 |
| Project templates | **No** | 0.2.0, in the administration pages |
| Licences and user slots | Not needed: free software | |

## Exchange and automation

| Polarion | Tessagraph 0.1.0 | Planned |
|---|---|---|
| Excel round trip | **Partly**: export, and import of new objects | 0.7.0 |
| ReqIF | **No** | 0.7.0 |
| REST API with personal tokens | **Partly**: an undocumented API without accounts | 0.2.0 for tokens, 0.7.0 for a stable API |
| MCP server for AI assistants | **Partly**: an entry point without tools | 0.7.0 |
| Connectors: Jira, Teamcenter, Simulink | **No** | Links to tickets in 0.7.0; no connector planned |

## Where Tessagraph differs on purpose

- **Files that you can read without the tool.** A requirement change is a
  `git diff`, and branches come from git.
- **A process under version control.** The workflow and the link rules have an
  author, a review and a history, like the content.
- **A release gate for CI**, with `tessagraph gate`.
- **One program to install**, and no licence to count.

Polarion is a trademark of its owner. Tessagraph is an independent project, with
no link to it.
