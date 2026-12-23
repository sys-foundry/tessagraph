// Tessagraph — requirements / architecture document.
#import "tessagraph.typ": *
#import "/.tessagraph/build/cards.typ": render-card

#let docid = sys.inputs.at("doc", default: "SRS")
#let is-draft = sys.inputs.at("draft", default: "0") == "1"
#let draft-at = sys.inputs.at("draft_at", default: "")
#let data = json("/.tessagraph/build/" + docid + ".json")

#let byid = {
  let index = (:)
  for it in data.items {
    index.insert(it.id, it)
  }
  index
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
  summary: [Requirements and architecture items held in the Tessagraph repository, rendered from source.],
  meta: (
    ("Document", docid),
    ("Items", str(data.stats.items)),
    ("Must coverage", str(data.stats.coverage.verified) + " / " + str(data.stats.coverage.total)),
    ("Baseline", "working tree"),
    ("Generated", datetime.today().display("[year]-[month]-[day]")),
    ("Engine", "Tessagraph 0.1 · Typst " + str(sys.version).split("(").at(0).trim()),
  ),
)

#let toc-depth = int(sys.inputs.at("toc_depth", default: "3"))
#let want-tot = sys.inputs.at("table_of_tables", default: "") == "1" and int(sys.inputs.at("table_count", default: "0")) > 0
#let want-tof = sys.inputs.at("table_of_figures", default: "") == "1" and int(sys.inputs.at("figure_count", default: "0")) > 0

#pagebreak()
// Table of contents: page numbers follow the part numbering, so an appendix
// entry reads `A3`, not `9` — you can cite `Appendix A, A3` unambiguously.
#show outline.entry: it => {
  let parts = part-map()
  let lab = page-label(parts, it.element.location().page())
  let short = if lab.text == "" { "—" } else { lab.text.split(" ").at(0) }
  link(it.element.location(), box(width: 100%)[
    #h(12pt * (it.level - 1))
    #it.body()
    #box(width: 1fr, fill: none)[#h(1fr)#text(font: font-sans, size: 7.6pt, fill: ink-faint, short)]
  ])
}

#block(above: 0pt)[#heading(level: 1, outlined: false, numbering: none)[Contents]]
#outline(title: none, indent: 1.15em, depth: toc-depth)

#if want-tot [
  #pagebreak(weak: true)
  #heading(level: 1, outlined: false, numbering: none)[List of tables]
  #outline(title: none, target: figure.where(kind: table), indent: 1.15em)
]

#if want-tof [
  #pagebreak(weak: true)
  #heading(level: 1, outlined: false, numbering: none)[List of figures]
  #outline(title: none, target: figure.where(kind: image), indent: 1.15em)
]

#pagebreak()

#for part in data.parts [
  #if part.page_break and part.id != data.parts.at(0).id [
    #pagebreak()
  ]
  #metadata((prefix: part.page_prefix, kind: part.kind, id: part.id)) <tessagraph-mark>
  #if part.label != "" [
    #block(above: 4pt, below: 9pt)[
      #text(font: font-sans, size: 7pt, tracking: 0.16em, fill: accent)[#upper(part.label)]
      #v(3pt)
      #line(length: 100%, stroke: 0.7pt + rule)
    ]
  ]
  #for sec in part.sections [
    #heading(level: sec.level, outlined: true)[#if sec.number != "" [#sec.number #h(4pt)]#sec.label]
    #for id in sec.items [
      #render-card(byid.at(id), doc: docid)
      #eval("#h(0pt)<" + id + ">", mode: "markup")
      #v(9pt) // SPIKE-33 : espacement entre fiches reduit
    ]
  ]
]
#metadata(()) <tessagraph-end>
