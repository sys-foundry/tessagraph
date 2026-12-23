// Tessagraph — test procedure with a printable record form.
// No results are stored here: the form is meant to be filled during execution,
// then transcribed into a test run (`tessagraph testrun record -r "2=38 ms|OK"`).
#import "tessagraph.typ": *
#import "/.tessagraph/build/cards.typ": render-card

#let is-draft = sys.inputs.at("draft", default: "0") == "1"
#let docid = sys.inputs.at("doc", default: "TPR")
#let data = json("/.tessagraph/build/" + docid + ".json")

#let cases = (if data.at("all_cases", default: ()).len() > 0 { data.all_cases } else { data.items.filter(it => it.kind == "testcase") }).sorted(key: it => it.id)
#let sections = cases.map(t => t.section).dedup()

#let steps-of(it) = {
  let raw = it.attrs.at("steps", default: "")
  if raw == "" { () } else {
    raw.split("\n").filter(l => l.trim() != "").map(l => {
      let parts = l.split("=>")
      (action: parts.at(0).trim(), expected: if parts.len() > 1 { parts.slice(1).join("=>").trim() } else { "" })
    })
  }
}

#let pre-of(it) = it.attrs.at("preconditions", default: "")

// Un champ à remplir : intitulé fin au-dessus d'une ligne.
#let field(label, width: 1fr) = box(width: width)[
  #text(font: font-sans, size: 5.9pt, tracking: 0.08em, fill: ink-faint, upper(label))
  #v(3.2pt)
  #line(length: 100%, stroke: 0.4pt + ink-faint)
  #v(4pt)
]

#let tick() = box(width: 7pt, height: 7pt, stroke: 0.5pt + ink-faint, radius: 0.6pt)[]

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
  summary: [Procedure for every test case in this document: preconditions, method, ordered steps, expected result and a record form to be filled during execution. Execution values are reported in the test run, never here.],
  meta: (
    ("Document", docid),
    ("Test cases", str(cases.len())),
    ("Steps", str(cases.map(t => steps-of(t).len()).sum(default: 0))),
    ("Scope", "procedure — no results"),
    ("Generated", datetime.today().display("[year]-[month]-[day]")),
    ("Engine", "Tessagraph 1.9 · Typst " + str(sys.version).split("(").at(0).trim()),
  ),
)

#pagebreak()

#for s in sections [
  #heading(level: 1, outlined: true, s)
  #for t in cases.filter(c => c.section == s) [
    #block(
      width: 100%,
      breakable: true,
      inset: (left: 9pt, right: 5pt, top: 6pt, bottom: 7pt),
      stroke: (left: 2pt + accent),
    )[
      #grid(
        columns: (1fr, auto),
        column-gutter: 6pt,
        align: (left + horizon, right + horizon),
        block(width: 100%)[
          #if t.outline != "" [
            #box(inset: (x: 3.4pt, y: 1.2pt), radius: 1.2pt, fill: accent-tint,
              text(font: font-mono, size: 6.6pt, weight: "bold", fill: accent, t.outline))
            #h(6pt)
          ]
          #text(font: font-mono, size: 7.4pt, weight: "bold", fill: accent, t.id)
          #if t.attrs.at("method", default: "") != "" [
            #h(6pt) #text(font: font-sans, size: 6.4pt, fill: ink-faint, "méthode : " + t.attrs.at("method"))
          ]
          #if t.attrs.at("level", default: "") != "" [
            #h(4pt) #text(font: font-sans, size: 6.4pt, fill: ink-faint, "niveau : " + t.attrs.at("level"))
          ]
        ],
        text(font: font-sans, size: 6.2pt, tracking: 0.06em, fill: ink-faint)[PROCÉDURE],
      )
      #v(2.6pt)
      #block(above: 0pt, below: 0pt)[#text(font: font-sans, size: 10.2pt, weight: "bold", fill: ink, t.title)]
      #v(1.6pt)
      #if pre-of(t) != "" [
        #text(font: font-sans, size: 6.4pt, tracking: 0.06em, fill: ink-faint)[PRÉCONDITIONS]
        #v(1pt)
        #block(above: 0pt, below: 0pt)[#text(font: font-sans, size: 8.2pt, fill: ink-soft, pre-of(t))]
        #v(4pt)
      ]
      #block(above: 0pt, below: 0pt)[#eval(t.body, mode: "markup", scope: (chip: chip))]
      #let st = steps-of(t)
      #if st.len() > 0 [
        #v(4pt)
        #text(font: font-sans, size: 6.2pt, tracking: 0.06em, fill: ink-faint)[ÉTAPES ET RELEVÉ]
        #v(2pt)
        #table(
          columns: (7mm, 1fr, 44mm, 40mm, 16mm),
          inset: (x: 4pt, y: 4pt),
          stroke: 0.3pt + rule,
          align: (center, left, left, left, center),
          table.header(
            text(font: font-sans, size: 6.1pt, tracking: 0.06em, fill: ink-faint)[N°],
            text(font: font-sans, size: 6.1pt, tracking: 0.06em, fill: ink-faint)[ACTION],
            text(font: font-sans, size: 6.1pt, tracking: 0.06em, fill: ink-faint)[RÉSULTAT ATTENDU],
            text(font: font-sans, size: 6.1pt, tracking: 0.06em, fill: ink-faint)[RELEVÉ],
            text(font: font-sans, size: 6.1pt, tracking: 0.06em, fill: ink-faint)[CONF.],
          ),
          ..st.enumerate().map(((i, step)) => (
            text(font: font-mono, size: 6.6pt, fill: ink-faint, str(i + 1)),
            text(font: font-sans, size: 7.7pt, step.action),
            text(font: font-sans, size: 7.7pt, fill: if step.expected == "" { ink-faint } else { ink-soft }, if step.expected == "" { "—" } else { step.expected }),
            v(14pt),
            grid(columns: (7pt, 7pt), column-gutter: 2pt, tick(), tick()),
          )).flatten(),
        )
      ] else [
        #v(3pt)
        #text(font: font-sans, size: 7pt, fill: ink-faint, style: "italic")[Aucune étape formalisée — voir la procédure ci-dessus.]
      ]
      #v(5pt)
      #box(width: 100%, inset: (x: 6pt, y: 5pt), fill: tint, stroke: 0.4pt + rule, radius: 2pt)[
        #text(font: font-sans, size: 6.2pt, tracking: 0.08em, fill: ink-faint)[FICHE DE RELEVÉ — À REMPLIR EN EXÉCUTION]
        #v(6pt)
        #grid(
          columns: (1fr, 1fr, 1fr, 1fr),
          column-gutter: 8pt,
          field("Date"), field("Opérateur"), field("Build / configuration"), field("Matériel / banc")
        )
        #v(2pt)
        #grid(
          columns: (1fr, 1fr),
          column-gutter: 8pt,
          field("Observations"), field("Visa")
        )
      ]
    ]
    #v(9pt)
  ]
]
