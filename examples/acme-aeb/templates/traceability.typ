// Tessagraph — bidirectional traceability matrix (requirement -> test case).
#import "tessagraph.typ": *
#import "/.tessagraph/build/cards.typ": render-card
#let is-draft = sys.inputs.at("draft", default: "0") == "1"
#let draft-at = sys.inputs.at("draft_at", default: "")

#let docid = sys.inputs.at("doc", default: "TRC")
#let data = json("/.tessagraph/build/" + docid + ".json")
#let m = data.matrix
#let cols = m.cols

#let cell-fill(state) = {
  if state == "failed" { bad.lighten(84%) }
  else if state == "verified" { ok.lighten(78%) }
  else if state == "covered" { accent.lighten(80%) }
  else if state == "planned" { tint }
  else { white }
}

#let cell-mark(state) = {
  if state == "failed" [✗]
  else if state == "verified" [●]
  else if state == "covered" [◐]
  else if state == "planned" [○]
  else []
}

#show: frame.with(
  docid: docid,
  draft: is-draft,
  branding: brand-from-inputs(),
  doctitle: data.doc.title,
  project: data.project.name,
  key: data.project.key,
  landscape: true,
)

// What each cell is worth once the last execution is known: a test that failed
// covers nothing, whatever its own status.
#let rows = m.rows.map(r => (
  ..r,
  cells: r.cells.enumerate().map(((i, state)) => {
    if state != "none" and m.verdicts.at(cols.at(i).id, default: "") == "failed" { "failed" } else { state }
  }),
))
#let covered = rows.filter(r => r.cells.contains("covered") or r.cells.contains("verified"))
#let verified = rows.filter(r => r.cells.contains("verified"))
// Neither covered nor a gap: a test exists, and is not ready yet.
#let planned = rows.filter(r => not covered.contains(r) and r.cells.contains("planned"))
#let gaps = rows.filter(r => not covered.contains(r) and not planned.contains(r))

#cover(
  draft: is-draft,
  project: data.project.name,
  key: data.project.key,
  docid: docid,
  doctitle: data.doc.title,
  summary: [Bidirectional traceability between requirements and test cases (#m.relation), computed from the repository at render time.],
  meta: (
    ("Document", docid),
    ("Rows", str(rows.len()) + " requirements"),
    ("Columns", str(cols.len()) + " test cases"),
    ("Covered", str(covered.len()) + " / " + str(rows.len())),
    ("Fully verified", str(verified.len()) + " / " + str(rows.len())),
    ("Generated", datetime.today().display("[year]-[month]-[day]")),
  ),
)

#pagebreak()

#heading(level: 1, outlined: true)[1 Matrix]

#align(center)[#table(
  columns: (auto, 80mm) + (17mm,) * cols.len(),
  inset: (x: 1.2pt, y: 2.4pt),
  column-gutter: (4pt,) + (0pt,) * cols.len(),
  stroke: none,
  align: (left + horizon, left + horizon) + (center + horizon,) * cols.len(),
  table.header(
    text(font: font-sans, size: 6.2pt, tracking: 0.05em, fill: ink-faint)[ID],
    text(font: font-sans, size: 6.2pt, tracking: 0.05em, fill: ink-faint)[REQUIREMENT],
    ..cols.map(c => text(font: font-mono, size: 6.2pt, fill: ink-soft, c.id.replace("TC-", ""))),
  ),
  table.hline(stroke: 0.5pt + rule),
  ..rows.map(r => (
    text(font: font-mono, size: 6.4pt, fill: accent, r.id),
    text(font: font-sans, size: 7.4pt, r.title),
    ..r.cells.map(state => {
      box(
        width: 14mm,
        height: 8.5mm,
        fill: cell-fill(state),
        stroke: 0.2pt + rule.lighten(30%),
        radius: 1pt,
      )[#align(center + horizon, text(font: font-sans, size: 6pt, fill: ink-soft, cell-mark(state)))]
    }),
  )).flatten(),
  table.hline(stroke: 0.5pt + rule),
)]

#v(3mm)
#text(font: font-sans, size: 6.8pt, fill: ink-faint)[✗ last execution failed · ● covered by a verified test   ◐ covered, test not yet verified   ○ test planned   blank: no trace.#if cols.len() > 0 [  Columns are the test cases #cols.first().id#if cols.len() > 1 [ to #cols.last().id], see the test report.]]

#v(6mm)

#heading(level: 1, outlined: true)[2 Coverage analysis]

#grid(
  columns: (1fr,) * 5,
  gutter: 6mm,
  metric("requirements", str(rows.len())),
  metric("covered", str(covered.len()), colour: accent),
  metric("fully verified", str(verified.len()), colour: ok),
  metric("test planned", str(planned.len())),
  metric("gaps", str(gaps.len()), colour: if gaps.len() > 0 { bad } else { ok }),
)
#v(5mm)

#if gaps.len() > 0 [
  #heading(level: 2)[Requirements without coverage]
  #table(
    columns: (auto, 1fr, 22mm),
    inset: (x: 4pt, y: 4pt),
    stroke: 0.35pt + rule,
    table.header(
      text(font: font-sans, size: 6.4pt, fill: ink-faint)[ID],
      text(font: font-sans, size: 6.4pt, fill: ink-faint)[REQUIREMENT],
      text(font: font-sans, size: 6.4pt, fill: ink-faint)[STATE],
    ),
    ..gaps.map(g => (
      text(font: font-mono, size: 6.8pt, fill: bad, g.id),
      text(font: font-sans, size: 7.6pt, g.title),
      status-tag(g.status),
    )).flatten(),
  )
] else [
  #block(
    inset: 10pt,
    fill: ok.lighten(94%),
    stroke: 0.5pt + ok.lighten(55%),
    radius: 2pt,
  )[#text(font: font-sans, size: 8.4pt, fill: ok, weight: "bold")[#if planned.len() == 0 [Every requirement is covered by at least one test case.] else [Every requirement has a test case; #planned.len() #if planned.len() == 1 [has] else [have] only a planned test.]]]
]
