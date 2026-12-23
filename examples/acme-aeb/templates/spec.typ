// Tessagraph — requirements / architecture document.
#import "tessagraph.typ": *

#let docid = sys.inputs.at("doc", default: "SRS")
#let data = json("/.almcraft/build/" + docid + ".json")

#let byid = {
  let index = (:)
  for it in data.items {
    index.insert(it.id, it)
  }
  index
}

#show: frame.with(
  docid: docid,
  doctitle: data.doc.title,
  project: data.project.name,
  key: data.project.key,
)

#cover(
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

#pagebreak()
#outline(title: [Contents], indent: 1.15em, depth: 2)
#pagebreak()

#for section in data.sections [
  #heading(level: 1, outlined: true)[#section.name]
  #for id in section.ids [
    #item-card(byid.at(id))
    #eval("#h(0pt)<" + id.replace("-", "_") + ">", mode: "markup")
    #v(8pt)
  ]
]
