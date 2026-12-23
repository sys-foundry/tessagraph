// Tessagraph — test plan and verification report.
#import "tessagraph.typ": *

#let docid = sys.inputs.at("doc", default: "STP")
#let data = json("/.almcraft/build/" + docid + ".json")

#let byid = {
  let index = (:)
  for it in data.items {
    index.insert(it.id, it)
  }
  index
}

#let tests = data.items.filter(it => it.kind == "testcase").sorted(key: it => it.id)

#let result-style(it) = {
  if it.status == "verified" { ("PASS", ok) }
  else if it.status == "implemented" { ("READY", brass) }
  else if it.status == "approved" { ("PLANNED", accent) }
  else { ("PENDING", ink-faint) }
}

#let result-pill(it) = {
  let style = result-style(it)
  box(
    inset: (x: 4pt, y: 1.6pt),
    radius: 1.3pt,
    fill: style.at(1).lighten(92%),
    stroke: 0.45pt + style.at(1).lighten(50%),
  )[#text(font: font-sans, size: 6.4pt, weight: "bold", tracking: 0.08em, fill: style.at(1), style.at(0))]
}

#let covered-ids(it) = {
  let ids = ()
  for b in it.backlinks {
    if b.rel == "verified_by" { ids.push(b.from) }
  }
  for l in it.links {
    if l.rel == "covers" { ids.push(l.to) }
  }
  ids.dedup()
}

#show: frame.with(
  docid: docid,
  doctitle: data.doc.title,
  project: data.project.name,
  key: data.project.key,
)

#let passed = tests.filter(t => t.status == "verified").len()
#let total = tests.len()

#cover(
  project: data.project.name,
  key: data.project.key,
  docid: docid,
  doctitle: data.doc.title,
  summary: [Verification status of every test case traced to a requirement, with its procedure and result.],
  meta: (
    ("Document", docid),
    ("Test cases", str(total)),
    ("Passing", str(passed) + " / " + str(total)),
    ("Must coverage", str(data.stats.coverage.verified) + " / " + str(data.stats.coverage.total)),
    ("Generated", datetime.today().display("[year]-[month]-[day]")),
    ("Engine", "Tessagraph 0.1 · Typst " + str(sys.version).split("(").at(0).trim()),
  ),
)

#pagebreak()

#heading(level: 1, outlined: true)[1 Verification summary]

#grid(
  columns: (1fr, 1fr, 1fr, 1fr),
  gutter: 6mm,
  metric("test cases", str(total)),
  metric("passing", str(passed), colour: ok),
  metric("pending", str(total - passed), colour: ink-faint),
  metric("must verified", str(data.stats.coverage.pct).slice(0, calc.min(4, str(data.stats.coverage.pct).len())) + "%", colour: accent),
)
#v(4mm)

#table(
  columns: (13mm, 1fr, 20mm, 26mm, 20mm),
  inset: (x: 4pt, y: 4pt),
  stroke: 0.35pt + rule,
  align: (left, left, left, left, right),
  table.header(
    text(font: font-sans, size: 6.6pt, tracking: 0.06em, fill: ink-faint)[ID],
    text(font: font-sans, size: 6.6pt, tracking: 0.06em, fill: ink-faint)[TEST CASE],
    text(font: font-sans, size: 6.6pt, tracking: 0.06em, fill: ink-faint)[METHOD],
    text(font: font-sans, size: 6.6pt, tracking: 0.06em, fill: ink-faint)[COVERS],
    text(font: font-sans, size: 6.6pt, tracking: 0.06em, fill: ink-faint)[RESULT],
  ),
  ..tests.map(t => (
    text(font: font-mono, size: 7pt, fill: accent, t.id),
    text(font: font-sans, size: 8pt, t.title),
    text(font: font-sans, size: 7.6pt, fill: ink-soft, t.attrs.at("method", default: "—")),
    text(font: font-mono, size: 6.6pt, fill: ink-soft, covered-ids(t).join(", ")),
    align(right, result-pill(t)),
  )).flatten(),
)

#pagebreak()

#heading(level: 1, outlined: true)[2 Test procedures and results]

#for t in tests [
  #block(
    width: 100%,
    breakable: true,
    inset: (left: 8pt, right: 5pt, top: 5pt, bottom: 6pt),
    stroke: (left: 1.5pt + if t.status == "verified" { ok } else if t.status == "implemented" { brass } else { ink-faint }),
  )[
    #grid(
      columns: (1fr, auto),
      align: (left + horizon, right + horizon),
      text(font: font-mono, size: 7.3pt, weight: "bold", fill: accent, t.id),
      result-pill(t),
    )
    #v(2.4pt)
    #block(above: 0pt, below: 0pt)[#text(font: font-sans, size: 10.1pt, weight: "bold", t.title)]
    #v(1.2pt)
    #attr-line(t.attrs)
    #v(1pt)
    #text(font: font-sans, size: 7pt, fill: ink-faint)[Covers ]#for id in covered-ids(t) [#chip(id) #h(4pt)]
    #block(above: 4pt, below: 0pt, width: 100%)[#eval(t.body, mode: "markup", scope: (chip: chip))]
    #link-row(t)
  ]
  #eval("#h(0pt)<" + t.id.replace("-", "_") + ">", mode: "markup")
  #v(7pt)
]
