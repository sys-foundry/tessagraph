// Tessagraph — signed review dossier.
// review-dossier-format: 2
// Keep the line above only in a template that shows every field of the model:
// without it, Tessagraph uses its own template.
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
        [Review dossier · #data.project.key], [#data.project.name])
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
#text(font: font-sans, size: 7.6pt, tracking: 0.16em, fill: accent)[SIGNED REVIEW DOSSIER]
#v(3mm)
#text(font: font-sans, size: 24pt, weight: "bold")[#data.title]
#v(2mm)
#text(size: 11pt, fill: soft)[#data.project.name · #data.project.key]
#v(10mm)
#table(
  columns: (40mm, 1fr),
  inset: (x: 0pt, y: 3.6pt),
  stroke: (bottom: 0.35pt + rule),
  [Issued on], [#data.generated_at],
  [Artifacts], [#str(data.counts.items)],
  [With a decision], [#str(data.counts.decided)#if data.counts.outdated > 0 [, of which #str(data.counts.outdated) only on another revision]],
  [Messages], [#str(data.counts.messages), answers included],
  [Journal entries], [#str(data.counts.audit)],
  [Signatory], [#if data.signer == "" [—] else [#data.signer]],
  [Role], [#if data.role == "" [—] else [#data.role]],
)
#v(9mm)
#block(fill: tint, inset: 9pt, radius: 2pt, width: 100%)[
  #text(font: font-sans, size: 7pt, tracking: 0.08em, fill: faint)[CONTENT SHA-384 DIGEST]
  #v(2.5pt)
  #text(font: font-mono, size: 6.4pt)[#data.digest]
  #if data.at("seal", default: none) != none [
    #v(3pt)
    #text(font: font-sans, size: 7pt, tracking: 0.08em, fill: faint)[HMAC-SHA-384 SEAL · KEY #data.key_fingerprint]
    #v(2.5pt)
    #text(font: font-mono, size: 6.4pt)[#data.seal]
  ]
]
#v(6mm)
#text(size: 8pt, fill: soft)[
  This dossier is a snapshot in time: every artifact in it is frozen at the
  revision shown. It holds every comment, answer, decision and journal entry of
  the project, without a limit. The digest above is computed over all of them; it
  can be recomputed from the project with `tessagraph review --verify`.
]
#if data.attributes.len() > 0 [
  #v(4mm)
  #block(stroke: 0.6pt + brass, inset: 9pt, radius: 2pt, width: 100%)[
    #text(size: 8.4pt)[
      *Not counted as decisions.* Version 0.1.0 kept the decisions taken in the web
      interface in an attribute, without the name of the person:
      #data.attributes.map(a => [#a.id (#a.value)]).join([, ]).
    ]
  ]
]

#pagebreak()

// ------------------------------------------------------------------ summary
#heading(level: 1)[1 · Summary]
#text(size: 8.6pt, fill: soft)[
  Artifacts with at least one comment or decision, and the last decision of each
  person. A decision on another revision than the one shown carries its number.
]
#v(3mm)

#if data.rows.len() == 0 [
  #text(fill: faint)[No comment and no decision in this project.]
] else [
  #table(
    columns: (22mm, 1fr, 20mm, 11mm, 34mm),
    inset: (x: 4pt, y: 3.8pt),
    stroke: 0.35pt + rule,
    align: (left, left, left, center, left),
    table.header(
      [#text(font: font-sans, size: 6.8pt, weight: "bold", fill: soft)[ID]],
      [#text(font: font-sans, size: 6.8pt, weight: "bold", fill: soft)[ARTIFACT]],
      [#text(font: font-sans, size: 6.8pt, weight: "bold", fill: soft)[STATE]],
      [#text(font: font-sans, size: 6.8pt, weight: "bold", fill: soft)[REV.]],
      [#text(font: font-sans, size: 6.8pt, weight: "bold", fill: soft)[DECISION]],
    ),
    ..data.rows.map(r => (
      text(font: font-mono, size: 7.2pt)[#r.id],
      text(size: 8.3pt)[#r.title],
      text(font: font-sans, size: 7pt, fill: soft)[#if r.deleted [DELETED] else [#upper(r.status)]],
      text(font: font-mono, size: 7.2pt)[#if r.deleted [—] else [#str(r.revision)]],
      if r.decisions.len() == 0 [
        #text(font: font-sans, size: 7pt, fill: faint)[pending]
      ] else [
        #r.standing.map(d => text(font: font-sans, size: 7pt)[
          #d.meaning by #d.actor#if d.revision != r.revision [ (r#str(d.revision))]
        ]).join(linebreak())
      ],
    )).flatten()
  )
]

#v(6mm)

// ------------------------------------------------------------------ detail
#heading(level: 1)[2 · Exchanges and decisions]
#if data.rows.len() == 0 [
  #text(fill: faint)[Nothing to record.]
] else [
  #for r in data.rows [
    #block(width: 100%)[
      #text(font: font-mono, size: 7.6pt, fill: accent)[#r.id]
      #h(5pt)#text(size: 9.6pt, weight: "bold")[#r.title]
      #v(1.2mm)
      #text(font: font-sans, size: 6.9pt, fill: faint)[
        #if r.deleted [no longer in the project] else [
          revision #str(r.revision) · #r.status · owner: #if r.owner == "" [—] else [#r.owner]
          · open threads: #str(r.open)
        ]
      ]
      #if r.decisions.len() > 0 [
        #v(1.6mm)
        #for d in r.decisions [
          #text(font: font-sans, size: 7.4pt, fill: if d.meaning == "rejected" { brass } else { ok })[#d.meaning]
          #text(font: font-sans, size: 7.4pt)[ by #d.actor on r#str(d.revision)]
          #if d.at != "" [#text(font: font-sans, size: 6.6pt, fill: faint)[ · #d.at]]
          #if d.content != none [#linebreak()#text(font: font-mono, size: 5.6pt, fill: faint)[#d.content]]
          #linebreak()
        ]
      ]
      #if r.messages.len() > 0 [
        #v(2mm)
        #for c in r.messages [
          #pad(left: 10pt * calc.min(c.depth, 8), block(
            width: 100%,
            inset: (left: 7pt),
            stroke: (left: 1.1pt + rule),
          )[
            #text(font: font-sans, size: 6.9pt, weight: "bold", fill: accent)[#c.actor]
            #text(font: font-sans, size: 6.5pt, fill: faint)[
              #if c.depth > 0 [ · answer] · #c.at#if c.resolved [ · resolved]
            ]
            #linebreak()
            #text(size: 8.3pt)[#c.body]
          ])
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
#heading(level: 1)[3 · Audit journal]
#text(size: 8.4pt, fill: soft)[
  Every comment and decision recorded in this project, the latest first.
]
#v(2.5mm)
#if data.audit.len() == 0 [
  #text(fill: faint)[Empty journal.]
] else [
  #table(
    columns: (22mm, 26mm, 24mm, 1fr),
    inset: (x: 4pt, y: 3pt),
    stroke: 0.3pt + rule,
    table.header(
      ..([ACT], [PERSON], [ARTIFACT], [DATE]).map(h =>
        text(font: font-sans, size: 6.8pt, weight: "bold", fill: soft)[#h]),
    ),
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
  I, the undersigned, certify having reviewed the artifacts listed in §1, at
  the revisions shown, together with the exchanges and decisions recorded in
  §2. A later comment or decision, or another revision of one of these artifacts,
  gives another digest than the one below.
]
#v(6mm)
#block(fill: tint, inset: 9pt, width: 100%)[
  #text(font: font-sans, size: 7pt, tracking: 0.08em, fill: faint)[SHA-384 DIGEST]
  #v(2.5pt)
  #text(font: font-mono, size: 6.4pt)[#data.digest]
  #v(3pt)
  #text(font: font-sans, size: 7pt, fill: soft)[#data.generated_at · #str(data.counts.items) artefact(s) · #str(data.counts.decided) with a decision]
]
#v(14mm)
#grid(
  columns: (1fr, 1fr),
  gutter: 12mm,
  [
    #text(font: font-sans, size: 6.8pt, tracking: 0.08em, fill: faint)[SIGNATORY]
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
