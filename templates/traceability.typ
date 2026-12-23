// Tessagraph — bidirectional traceability matrix (requirement -> test case).
#import "tessagraph.typ": *
#import "/.tessagraph/build/cards.typ": render-card
#let is-draft = sys.inputs.at("draft", default: "0") == "1"
#let draft-at = sys.inputs.at("draft_at", default: "")

#let docid = sys.inputs.at("doc", default: "TRC")
#let data = json("/.tessagraph/build/" + docid + ".json")
#let m = data.matrix
#let cols = m.cols

// Dernier verdict d'exécution par cas de test — c'est lui qui décide de la
// couleur de la matrice, pas le seul statut de l'artefact.
#let latest-verdict = {
  let runs = data.items.filter(it => it.kind == "testrun")
  let out = (:)
  for r in runs.sorted(key: r => r.attrs.at("executed_at", default: "")) {
    for l in r.links {
      if l.rel == "executes" { out.insert(l.to, r.attrs.at("verdict", default: "")) }
    }
  }
  out
}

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

#let gaps = m.rows.filter(r => not r.cells.contains("covered") and not r.cells.contains("verified") and not r.cells.contains("planned"))
#let covered = m.rows.filter(r => r.cells.contains("covered") or r.cells.contains("verified"))
#let verified = m.rows.filter(r => r.cells.contains("verified"))

#cover(
  draft: is-draft,
  project: data.project.name,
  key: data.project.key,
  docid: docid,
  doctitle: data.doc.title,
  summary: [Bidirectional traceability between requirements and test cases (#m.relation), computed from the repository at render time.],
  meta: (
    ("Document", docid),
    ("Rows", str(m.rows.len()) + " requirements"),
    ("Columns", str(cols.len()) + " test cases"),
    ("Traced", str(covered.len()) + " / " + str(m.rows.len())),
    ("Fully verified", str(verified.len()) + " / " + str(m.rows.len())),
    ("Generated", datetime.today().display("[year]-[month]-[day]")),
  ),
)

#pagebreak()

#heading(level: 1, outlined: true)[1 Matrix]

#align(center)[#table(
  columns: (12mm, 80mm) + (17mm,) * cols.len(),
  inset: (x: 1.2pt, y: 2.4pt),
  stroke: none,
  align: (left, left) + (center,) * cols.len(),
  table.header(
    text(font: font-sans, size: 6.2pt, tracking: 0.05em, fill: ink-faint)[ID],
    text(font: font-sans, size: 6.2pt, tracking: 0.05em, fill: ink-faint)[REQUIREMENT],
    ..cols.map(c => text(font: font-mono, size: 6.2pt, fill: ink-soft, c.id.replace("TC-", ""))),
  ),
  table.hline(stroke: 0.5pt + rule),
  ..m.rows.map(r => (
    text(font: font-mono, size: 6.4pt, fill: accent, r.id),
    text(font: font-sans, size: 7.4pt, r.title),
    ..r.cells.enumerate().map(((i, state)) => {
      let v = data.matrix.verdicts.at(m.cols.at(i).id, default: "")
      let eff = if state == "none" { state } else if v == "failed" { "failed" } else { state }
      box(
        width: 14mm,
        height: 8.5mm,
        fill: cell-fill(eff),
        stroke: 0.2pt + rule.lighten(30%),
        radius: 1pt,
      )[#align(center + horizon, text(font: font-sans, size: 6pt, fill: ink-soft, cell-mark(eff)))]
    }),
  )).flatten(),
  table.hline(stroke: 0.5pt + rule),
)]

#v(3mm)
#text(font: font-sans, size: 6.8pt, fill: ink-faint)[✗ last execution failed · ● covered by a verified test   ◐ covered, test not yet verified   ○ test planned   blank: no trace.  Columns are test cases TC-0001 … TC-0008, see the test report.]

#v(6mm)

#heading(level: 1, outlined: true)[2 Coverage analysis]

#grid(
  columns: (1fr, 1fr, 1fr, 1fr),
  gutter: 6mm,
  metric("requirements", str(m.rows.len())),
  metric("traced", str(covered.len()), colour: accent),
  metric("fully verified", str(verified.len()), colour: ok),
  metric("gaps", str(gaps.len()), colour: if gaps.len() > 0 { bad } else { ok }),
)
#v(5mm)

#if gaps.len() > 0 [
  #heading(level: 2)[Untraced requirements]
  #table(
    columns: (15mm, 1fr, 22mm),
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
  )[#text(font: font-sans, size: 8.4pt, fill: ok, weight: "bold")[Every requirement is traced to at least one verification activity.]]
]
