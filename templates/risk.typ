// Tessagraph — risk management file.
#import "tessagraph.typ": *
#import "/.tessagraph/build/cards.typ": render-card
#let is-draft = sys.inputs.at("draft", default: "0") == "1"
#let draft-at = sys.inputs.at("draft_at", default: "")

#let docid = sys.inputs.at("doc", default: "RMF")
#let data = json("/.tessagraph/build/" + docid + ".json")
#let byid = {
  let index = (:)
  for it in data.items {
    index.insert(it.id, it)
  }
  index
}

#let risks = data.items.filter(it => it.kind == "risk")
#let changes = data.items.filter(it => it.kind == "change")

#let severity-colour(sev) = {
  if sev == "critical" { bad }
  else if sev == "high" { bad.lighten(20%) }
  else if sev == "medium" { warn }
  else { ok }
}

#let severity-tag(sev) = {
  let c = severity-colour(sev)
  box(
    inset: (x: 3.4pt, y: 1.3pt),
    radius: 1.2pt,
    fill: c.lighten(93%),
    stroke: 0.45pt + c.lighten(50%),
  )[#text(font: font-sans, size: 6.3pt, weight: "bold", tracking: 0.07em, fill: c, upper(sev))]
}

#let mitigations(it) = {
  let ids = ()
  for b in it.backlinks {
    if b.rel == "mitigates" { ids.push(b.from) }
  }
  ids
}

#show: frame.with(
  docid: docid,
  draft: is-draft,
  branding: brand-from-inputs(),
  doctitle: data.doc.title,
  project: data.project.name,
  key: data.project.key,
)

#cover(
  draft: is-draft,
  project: data.project.name,
  key: data.project.key,
  docid: docid,
  doctitle: data.doc.title,
  summary: [Risk register and change control for the project, with the requirements that mitigate each risk.],
  meta: (
    ("Document", docid),
    ("Risks", str(risks.len())),
    ("Open", str(risks.filter(r => r.status != "obsolete" and r.status != "verified").len())),
    ("Change requests", str(changes.len())),
    ("Generated", datetime.today().display("[year]-[month]-[day]")),
    ("Engine", "Tessagraph 0.1 · Typst " + str(sys.version).split("(").at(0).trim()),
  ),
)

#pagebreak()
#heading(level: 1, outlined: true)[1 Risk register]

#table(
  columns: (14mm, 1fr, 18mm, 20mm, 30mm),
  inset: (x: 4pt, y: 4pt),
  stroke: 0.35pt + rule,
  align: (left, left, left, left, left),
  table.header(
    text(font: font-sans, size: 6.6pt, tracking: 0.06em, fill: ink-faint)[ID],
    text(font: font-sans, size: 6.6pt, tracking: 0.06em, fill: ink-faint)[RISK],
    text(font: font-sans, size: 6.6pt, tracking: 0.06em, fill: ink-faint)[SEVERITY],
    text(font: font-sans, size: 6.6pt, tracking: 0.06em, fill: ink-faint)[STATE],
    text(font: font-sans, size: 6.6pt, tracking: 0.06em, fill: ink-faint)[MITIGATED BY],
  ),
  ..risks.map(r => (
    text(font: font-mono, size: 7pt, fill: accent, r.id),
    text(font: font-sans, size: 8pt, r.title),
    severity-tag(r.attrs.at("severity", default: "low")),
    status-tag(r.status),
    text(font: font-mono, size: 6.4pt, fill: ink-soft, mitigations(r).join("  ")),
  )).flatten(),
)

#v(8mm)

#heading(level: 1, outlined: true)[2 Risk detail]

#for r in risks [
  #block(
    width: 100%,
    breakable: true,
    inset: (left: 8pt, right: 5pt, top: 5pt, bottom: 6pt),
    stroke: (left: 1.5pt + severity-colour(r.attrs.at("severity", default: "low"))),
  )[
    #grid(
      columns: (1fr, auto),
      align: (left + horizon, right + horizon),
      text(font: font-mono, size: 7.3pt, weight: "bold", fill: accent, r.id),
      severity-tag(r.attrs.at("severity", default: "low")),
    )
    #v(2.4pt)
    #block(above: 0pt, below: 0pt)[#text(font: font-sans, size: 10.1pt, weight: "bold", r.title)]
    #v(1.2pt)
    #attr-line(r.attrs)
    #block(above: 4pt, below: 0pt, width: 100%)[#eval(r.body, mode: "markup", scope: (chip: chip))]
    #if mitigations(r).len() > 0 [
      #v(3pt)
      #text(font: font-sans, size: 6.6pt, fill: ink-faint)[Mitigated by: ]
      #for id in mitigations(r) [#chip(id) #h(4pt)]
    ]
    #link-row(r)
  ]
  #eval("#h(0pt)<" + r.id.replace("-", "_") + ">", mode: "markup")
  #v(7pt)
]

#if changes.len() > 0 [
  #pagebreak()
  #heading(level: 1, outlined: true)[3 Change requests]
  #for c in changes [
    #render-card(c, doc: docid)
    #v(7pt)
  ]
]
