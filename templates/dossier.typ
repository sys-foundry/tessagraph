// Tessagraph — signed review dossier (approval centre export).
#let data = json("/.tessagraph/build/" + sys.inputs.at("data", default: "dossier") + ".json")

#let ink = rgb("#15181c")
#let soft = rgb("#464e56")
#let faint = rgb("#79828b")
#let rule = rgb("#d8dde2")
#let tint = rgb("#f4f6f7")
#let accent = rgb("#0e4d5c")
#let ok = rgb("#2c6a46")
#let brass = rgb("#a97a30")

#let font-body = ("Libertinus Serif", "Liberation Serif", "DejaVu Serif")
#let font-sans = ("Carlito", "Liberation Sans", "DejaVu Sans")
#let font-mono = ("DejaVu Sans Mono", "Liberation Mono")

#set document(title: data.title, author: data.project.name)
#set page(
  paper: "a4",
  margin: (x: 19mm, top: 17mm, bottom: 18mm),
  numbering: "1 / 1",
  header: context {
    if counter(page).get().first() > 1 {
      set text(font: font-sans, size: 7.4pt, fill: faint)
      grid(columns: (1fr, 1fr), align: (left, right),
        [Dossier de revue · #data.project.key], [#data.project.name])
      v(2pt)
      line(length: 100%, stroke: 0.4pt + rule)
    }
  },
)
#set text(font: font-body, size: 9.4pt, fill: ink)
#set par(justify: true, leading: 0.62em)
#show heading: it => block(
  above: 15pt,
  below: 7pt,
  text(font: font-sans, size: 11.6pt, weight: "bold", fill: accent)[#it.body],
)

// ------------------------------------------------------------------ cover
#v(26mm)
#text(font: font-sans, size: 7.6pt, tracking: 0.16em, fill: accent)[DOSSIER DE REVUE SIGNÉ]
#v(3mm)
#text(font: font-sans, size: 24pt, weight: "bold")[#data.title]
#v(2mm)
#text(size: 11pt, fill: soft)[#data.project.name · #data.project.key]
#v(10mm)
#table(
  columns: (40mm, 1fr),
  inset: (x: 0pt, y: 3.6pt),
  stroke: (bottom: 0.35pt + rule),
  [Émis le], [#data.generated_at],
  [Artefacts figés], [#str(data.counts.items)],
  [Décisions recensées], [#str(data.counts.decided)],
  [Messages], [#str(data.counts.messages)],
  [Signataire], [#if data.signer == "" [—] else [#data.signer]],
  [Qualité], [#if data.role == "" [—] else [#data.role]],
)
#v(9mm)
#block(fill: tint, inset: 9pt, radius: 2pt, width: 100%)[
  #text(font: font-sans, size: 7pt, tracking: 0.08em, fill: faint)[EMPREINTE SHA-256 DU CONTENU]
  #v(2.5pt)
  #text(font: font-mono, size: 7.6pt)[#data.digest]
]
#v(6mm)
#text(size: 8pt, fill: soft)[
  Ce dossier est la photographie d'un instant : chaque artefact y est figé à la
  révision indiquée. L'empreinte ci-dessus est calculée sur ces révisions, les
  échanges et le journal d'audit ; elle se recalcule à l'identique depuis le
  dépôt à l'aide de `tessagraph review --verify`.
]

#pagebreak()

// ------------------------------------------------------------------ summary
#heading(level: 1)[1 · Synthèse]
#text(size: 8.6pt, fill: soft)[
  Artefacts retenus par le centre d'approbation au moment de l'export, avec la
  décision la plus récente et le volume d'échanges.
]
#v(3mm)

#if data.rows.len() == 0 [
  #text(fill: faint)[Aucun artefact en attente de revue.]
] else [
  #table(
    columns: (17mm, 1fr, 20mm, 11mm, 26mm),
    inset: (x: 4pt, y: 3.8pt),
    stroke: 0.35pt + rule,
    align: (left, left, left, center, left),
    table.header(
      [#text(font: font-sans, size: 6.8pt, weight: "bold", fill: soft)[ID]],
      [#text(font: font-sans, size: 6.8pt, weight: "bold", fill: soft)[ARTEFACT]],
      [#text(font: font-sans, size: 6.8pt, weight: "bold", fill: soft)[ÉTAT]],
      [#text(font: font-sans, size: 6.8pt, weight: "bold", fill: soft)[RÉV.]],
      [#text(font: font-sans, size: 6.8pt, weight: "bold", fill: soft)[DÉCISION]],
    ),
    ..data.rows.map(r => (
      text(font: font-mono, size: 7.2pt)[#r.id],
      text(size: 8.3pt)[#r.title],
      text(font: font-sans, size: 7pt, fill: soft)[#upper(r.status)],
      text(font: font-mono, size: 7.2pt)[#str(r.revision)],
      if r.decisions.len() == 0 [
        #text(font: font-sans, size: 7pt, fill: faint)[en attente]
      ] else [
        #r.decisions.map(d => text(font: font-sans, size: 7pt)[#d.meaning]).join([, ])
      ],
    )).flatten()
  )
]

#v(6mm)

// ------------------------------------------------------------------ detail
#heading(level: 1)[2 · Échanges et décisions]
#if data.rows.len() == 0 [
  #text(fill: faint)[Rien à consigner.]
] else [
  #for r in data.rows [
    #block(width: 100%)[
      #text(font: font-mono, size: 7.6pt, fill: accent)[#r.id]
      #h(5pt)#text(size: 9.6pt, weight: "bold")[#r.title]
      #v(1.2mm)
      #text(font: font-sans, size: 6.9pt, fill: faint)[
        révision #str(r.revision) · #r.status · responsable : #if r.owner == "" [—] else [#r.owner]
      ]
      #if r.decisions.len() > 0 [
        #v(1.6mm)
        #for d in r.decisions [
          #text(font: font-sans, size: 7.4pt, fill: ok)[#d.meaning]
          #text(font: font-sans, size: 7.4pt)[ par #d.actor sur r#str(d.revision)]
          #if d.at != "" [#text(font: font-sans, size: 6.6pt, fill: faint)[ · #d.at]]
          #linebreak()
        ]
      ]
      #if r.messages.len() > 0 [
        #v(2mm)
        #for c in r.messages [
          #block(
            width: 100%,
            inset: (left: 7pt),
            stroke: (left: 1.1pt + rule),
          )[
            #text(font: font-sans, size: 6.9pt, weight: "bold", fill: accent)[#c.actor]
            #if c.at != "" [#text(font: font-sans, size: 6.5pt, fill: faint)[ · #c.at]]
            #linebreak()
            #text(size: 8.3pt)[#c.body]
          ]
          #v(1.6mm)
        ]
      ]
      #v(4mm)
      #line(length: 100%, stroke: 0.3pt + rule)
      #v(3mm)
    ]
  ]
]

// ------------------------------------------------------------------ audit
#heading(level: 1)[3 · Journal d'audit]
#text(size: 8.4pt, fill: soft)[
  Trace append-only des actes de gouvernance enregistrés sur ce dépôt.
]
#v(2.5mm)
#if data.audit.len() == 0 [
  #text(fill: faint)[Journal vide.]
] else [
  #table(
    columns: (22mm, 26mm, 24mm, 1fr),
    inset: (x: 4pt, y: 3pt),
    stroke: 0.3pt + rule,
    ..data.audit.map(a => (
      text(font: font-sans, size: 6.8pt, fill: soft)[#a.kind],
      text(font: font-sans, size: 6.8pt)[#a.actor],
      text(font: font-mono, size: 6.9pt)[#a.item],
      text(font: font-sans, size: 6.6pt, fill: faint)[#a.at  #a.detail],
    )).flatten()
  )
]

#pagebreak()

// ------------------------------------------------------------------ attestation
#heading(level: 1)[4 · Attestation]
#text(size: 9pt)[
  Je soussigné(e) atteste avoir examiné les artefacts listés au §1, dans les
  révisions indiquées, ainsi que les échanges et décisions consignés au §2.
  Toute modification postérieure du dépôt invalide l'empreinte ci-dessous et
  peut être détectée en recalculant l'empreinte.
]
#v(6mm)
#block(fill: tint, inset: 9pt, width: 100%)[
  #text(font: font-sans, size: 7pt, tracking: 0.08em, fill: faint)[EMPREINTE SHA-256]
  #v(2.5pt)
  #text(font: font-mono, size: 7.8pt)[#data.digest]
  #v(3pt)
  #text(font: font-sans, size: 7pt, fill: soft)[#data.generated_at · #str(data.counts.items) artefact(s) · #str(data.counts.decided) décision(s)]
]
#v(14mm)
#grid(
  columns: (1fr, 1fr),
  gutter: 12mm,
  [
    #text(font: font-sans, size: 6.8pt, tracking: 0.08em, fill: faint)[SIGNATAIRE]
    #v(7mm)
    #line(length: 100%, stroke: 0.5pt + ink)
    #v(1.5mm)
    #text(font: font-sans, size: 8pt)[#if data.signer == "" [\ ] else [#data.signer]]
    #text(font: font-sans, size: 7pt, fill: faint)[#if data.role == "" [\ ] else [#data.role]]
  ],
  [
    #text(font: font-sans, size: 6.8pt, tracking: 0.08em, fill: faint)[DATE]
    #v(7mm)
    #line(length: 100%, stroke: 0.5pt + ink)
    #v(1.5mm)
    #text(font: font-sans, size: 8pt)[#data.generated_at]
  ],
)
