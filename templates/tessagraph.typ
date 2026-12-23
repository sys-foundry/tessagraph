// Tessagraph — design system shared by every generated document.
// Typography, colour, status semantics and the reusable building blocks
// (cover, work item card, chips, traceability footer).

#let ink = rgb("#15181c")
#let ink-soft = rgb("#464e56")
#let ink-faint = rgb("#79828b")
#let rule = rgb("#d8dde2")
#let tint = rgb("#f4f6f7")
#let accent = rgb("#0e4d5c")
#let accent-tint = rgb("#e9f1f2")
#let brass = rgb("#a97a30")
#let ok = rgb("#2c6a46")
#let warn = rgb("#8a5a10")
#let bad = rgb("#93302f")

#let font-body = ("Libertinus Serif", "Liberation Serif", "DejaVu Serif")
#let font-sans = ("Carlito", "Liberation Sans", "DejaVu Sans")
#let font-mono = ("DejaVu Sans Mono", "Liberation Mono")

#let status-map = (
  draft: ("DRAFT", ink-faint),
  in_review: ("IN REVIEW", warn),
  approved: ("APPROVED", accent),
  implemented: ("IMPLEMENTED", brass),
  verified: ("VERIFIED", ok),
  obsolete: ("OBSOLETE", bad),
)

#let status-tag(s) = {
  let entry = status-map.at(s, default: (upper(s), ink-faint))
  let c = entry.at(1)
  box(
    inset: (x: 3.6pt, y: 1.4pt),
    radius: 1.2pt,
    stroke: 0.45pt + c.lighten(52%),
    fill: c.lighten(93%),
  )[#text(font: font-sans, size: 6.3pt, weight: "bold", tracking: 0.08em, fill: c, entry.at(0))]
}

#let chip(id) = box(
  inset: (x: 2.2pt, y: 1.1pt),
  radius: 1.2pt,
  fill: tint,
  stroke: 0.35pt + rule,
)[#text(font: font-mono, size: 6.4pt, fill: ink-soft, id)]

#let kicker(s) = text(font: font-sans, size: 7pt, weight: "bold", tracking: 0.14em, fill: accent, s)

// Branding: header/footer templates are editable from the UI (schema.yaml ->
// `branding:`), passed in as a JSON string. Tokens: {key} {doc} {title}
// {project} {page} {pages} {date} {status}.
#let bfill(tpl, t) = {
  let out = tpl
  for (k, v) in t {
    out = out.replace("{" + k + "}", v)
  }
  out
}

#let bval(key, default) = sys.inputs.at(key, default: default)

// Header/footer come from `schema.yaml -> branding`, pushed as individual
// Typst inputs (one per token) so no JSON parsing is involved at layout time.
#let brand-from-inputs() = (
  header_left: bval("b_header_left", "{key} · {doc}"),
  header_center: bval("b_header_center", ""),
  header_right: bval("b_header_right", "{title}"),
  footer_left: bval("b_footer_left", "{key} — Tessagraph controlled export"),
  footer_center: bval("b_footer_center", ""),
  footer_right: bval("b_footer_right", "p. 1 / 1"),
  paper: bval("b_paper", "a4"),
  accent: bval("b_accent", ""),
  draft_banner: bval("b_draft_banner", "BROUILLON"),
)


// Which part of the document is this page in? Parts drop an <tessagraph-mark>
// at their first page; the end of the document drops <tessagraph-end>. From the
// two, the header prints "PAGE A3 / A4" — the appendix letter included.
// Where each part starts, read from the document itself: parts drop an
// <tessagraph-mark> on their first page, so the header never guesses and never
// drifts when the content above it grows.
#let part-map() = {
  let marks = query(<tessagraph-mark>)
  let total = counter(page).final().first()
  marks.enumerate().map(((i, m)) => {
    let start = m.location().page()
    let stop = if i + 1 < marks.len() { marks.at(i + 1).location().page() - 1 } else { total }
    (prefix: m.value.at("prefix", default: ""), kind: m.value.at("kind", default: "body"), start: start, stop: stop)
  })
}

#let page-offset = int(sys.inputs.at("page_offset", default: "1"))
#let page-total-offset = int(sys.inputs.at("page_total_offset", default: "0"))

// Label of a page: `2`, `A3`, or "" when the part carries no numbering.
// Page label. Everything before the first appendix shares one counter that
// starts on the first page of the PDF (shifted by `page_offset`, so an
// externally produced cover does not break the arithmetic); each appendix then
// restarts with its own letter.
// Page label. Everything before the first appendix shares one counter that
// starts on the first page of the PDF (shifted by `page_offset`); each appendix
// restarts with its own letter. Front matter keeps this page counter even when
// its headings are unnumbered.
#let page-label(parts, pg) = {
  let body-total = 0
  for part in parts {
    if part.kind != "appendix" { body-total = part.stop }
  }
  let shown-total = body-total + page-offset - 1 + page-total-offset
  let shown-total = if shown-total <= 0 { counter(page).final().first() } else { shown-total }
  if parts.len() == 0 or pg < parts.at(0).start {
    let n = pg + page-offset - 1
    return (text: str(n) + " / " + str(shown-total), prefix: "", n: n)
  }
  let p = parts.at(0)
  for part in parts {
    if part.start <= pg { p = part }
  }
  let n = pg - p.start + 1
  let total = p.stop - p.start + 1
  if p.kind == "appendix" {
    let prefix = if p.prefix == "" { "A" } else { p.prefix }
    return (text: prefix + str(n) + " / " + prefix + str(total), prefix: prefix, n: n)
  }
  let n = pg + page-offset - 1
  (text: str(n) + " / " + str(shown-total), prefix: "", n: n)
}

// Page frame: margins, running head/foot, base typography.
#let frame(
  docid: "",
  doctitle: "",
  project: "",
  key: "",
  landscape: false,
  draft: false,
  branding: (:),
  body,
) = {
  let b = if branding.len() == 0 { brand-from-inputs() } else { branding }
  let stamp = (
    key: key, doc: docid, title: doctitle, project: project,
    date: datetime.today().display("[year]-[month]-[day]"),
  )
  let logo-path = sys.inputs.at("logo", default: "")
  let doc-code = sys.inputs.at("doc_code", default: docid)
  // SPIKE-28 : numero de document et reference de revision (attributs du document).
  let doc-number = sys.inputs.at("doc_number", default: "")
  // SPIKE-30 : instant de la generation PDF, horodate par le serveur
  // (datetime.today() ne porte pas d'heure sur tous les moteurs Typst).
  let gen-dt = sys.inputs.at("gen_datetime", default: datetime.today().display("[year]-[month]-[day]"))
  let doc-rev = sys.inputs.at("doc_rev", default: "")
  let export-control = sys.inputs.at("export_control", default: "")
  let confidentiality = sys.inputs.at("confidentiality", default: "")
  let footer-free = sys.inputs.at("footer_free", default: "")
  set page(
    paper: b.paper,
    flipped: landscape,
    background: if draft {
      place(center + horizon, rotate(-30deg,
        text(font: font-sans, size: 78pt, weight: "bold", tracking: 0.10em,
          fill: rgb("#93302f").transparentize(92%))[BROUILLON]))
    } else { none },
    margin: if landscape {
      (x: 15mm, top: 23mm, bottom: 17mm)
    } else {
      // SPIKE-28 : marges standard — 15 en bas (pied de page inclus),
      // 30 gauche/droite, 99 en haut (en-tete inclus).
      // SPIKE-28/29 : marges en px (1 px = 25,4/96 mm) — exprimees via un
      // multiplicateur car le suffixe px n'est pas accepte par toutes les
      // versions de Typst (echec du test acronym_titles).
      (x: 30 * 25.4 / 96 * 1mm, top: 99 * 25.4 / 96 * 1mm, bottom: 40 * 25.4 / 96 * 1mm)
    },
    header: context {
      let cur = counter(page).get().first()
      let info = page-label(part-map(), cur)
      set text(font: font-sans, size: 6.6pt, fill: ink-faint)
      grid(
        columns: (auto, 1fr, auto),
        align: (left, bottom, right),
        column-gutter: 10pt,
        if logo-path != "" {
          image("/" + logo-path, height: 21pt)
        } else {
          text(font: font-sans, size: 9pt, weight: "bold", fill: ink, tracking: 0.02em)[#key]
        },
        [],
        align(right, {
          set text(font: font-sans, size: 6.5pt, fill: ink-faint)
          text(weight: "bold", fill: ink-soft, tracking: 0.05em)[#doc-code]
          linebreak()
          // SPIKE-28 : numero de document au-dessus de PAGE x / y, aligne a
          // droite ; REV Z a gauche de PAGE — x et y sur 3 chiffres.
          if doc-number != "" {
            text(tracking: 0.06em)[#doc-number]
            linebreak()
          }
          let total = counter(page).final().first()
          let pp = if cur < 10 { "00" + str(cur) } else if cur < 100 { "0" + str(cur) } else { str(cur) }
          let tt = if total < 10 { "00" + str(total) } else if total < 100 { "0" + str(total) } else { str(total) }
          if doc-rev != "" {
            text(tracking: 0.08em)[REV #doc-rev]
            h(14pt)
          }
          text(tracking: 0.08em)[PAGE #pp / #tt]
        }),
      )
      v(3pt)
      line(length: 100%, stroke: 0.45pt + rule)
    },
    footer: context {
      set text(font: font-sans, size: 6.1pt, fill: ink-faint)
      // SPIKE-30 : barre de separation EN HAUT du pied de page (bloc
      // bottom-aligne : la ligne restait sinon sous le texte), puis
      // export control | info de controle | date-heure de generation.
      block(width: 100%, above: 0pt, below: 0pt)[#line(length: 100%, stroke: 0.45pt + rule)]
      v(3pt)
      grid(
        columns: (1fr, 1fr, 1fr),
        align: (left, center, right),
        [#export-control],
        [#confidentiality],
        [#gen-dt],
      )
      // SPIKE-31 : remontee de l'ensemble pied de page (barre incluse) pour
      // la marge non imprimable de l'imprimante.
      v(40pt)
    },
  )

  set text(font: font-body, size: 10.2pt, fill: ink, lang: "en")
  set par(justify: true, leading: 0.72em)
  set heading(numbering: none)

  show heading.where(level: 1): it => block(above: 15pt, below: 6pt, sticky: true)[
    #text(font: font-sans, size: 12.4pt, weight: "bold", fill: accent, it.body)
    #v(2.4pt)
    #line(length: 100%, stroke: 0.7pt + accent.lighten(40%))
  ]
  show heading.where(level: 2): it => block(above: 9pt, below: 3pt)[
    #text(font: font-sans, size: 9.8pt, weight: "bold", fill: ink, it.body)
  ]
  show heading.where(level: 3): it => block(above: 7pt, below: 2pt)[
    #text(font: font-sans, size: 8.6pt, weight: "bold", fill: ink-soft, it.body)
  ]
  show heading.where(level: 4): it => block(above: 6pt, below: 1.5pt)[
    #text(size: 8.4pt, weight: "bold", fill: ink-soft, it.body)
  ]
  show heading.where(level: 5): it => block(above: 5pt, below: 1pt)[
    #text(size: 8.1pt, weight: "regular", style: "italic", fill: ink-soft, it.body)
  ]
  show heading.where(level: 6): it => block(above: 4pt, below: 1pt)[
    #text(size: 7.9pt, weight: "semibold", fill: ink-faint, it.body)
  ]

  show heading.where(level: 4): it => block(above: 6pt, below: 2pt)[
    #text(font: font-sans, size: 8pt, weight: "bold", fill: ink-soft, it.body)
  ]

  show link: it => text(fill: accent, it)
  show raw: it => text(font: font-mono, size: 8.2pt, fill: ink-soft, it)

  body
}

// Cover page. `meta` is an array of (label, value) pairs.
#let cover(
  draft: false,
  branding: (:),
  project: "",
  key: "",
  docid: "",
  doctitle: "",
  summary: none,
  meta: (),
) = block(width: 100%, height: 100%, breakable: false)[
  #v(2mm)
  #kicker(key + " · " + docid + " · " + if draft [DRAFT — NOT CONTROLLED] else [CONTROLLED DOCUMENT])
  #v(6mm)
  #text(font: font-sans, size: 24pt, weight: "bold", fill: ink, doctitle)
  #v(5mm)
  #line(length: 100%, stroke: 1.1pt + ink)
  #v(3.5mm)
  #text(font: font-body, size: 11.5pt, fill: ink-soft, project)
  #v(3mm)
  #if summary != none [
    #text(font: font-body, size: 9pt, fill: ink-faint, summary)
  ]
  #v(1fr)
  #for (label, value) in meta [
    #grid(
      columns: (36mm, 1fr),
      inset: (y: 2.8pt),
      stroke: (bottom: 0.4pt + rule),
      text(font: font-sans, size: 6.8pt, tracking: 0.06em, fill: ink-faint, upper(label)),
      text(font: font-sans, size: 8.2pt, fill: ink, value),
    )
  ]
  #v(4mm)
]

// Attribute line: `PRIORITY must   VERIFICATION test   …`
#let attr-line(attrs) = {
  if attrs.len() == 0 {
    return none
  }
  // ignore-list : attributs de procédure, rendus dans leur propre tableau
  let ignore-list = ("steps", "preconditions", "rationale", "revision")
  let parts = ()
  for (k, v) in attrs {
    if k in ignore-list or v.contains("\n") or v.len() > 60 { continue }
    parts.push(text(font: font-sans, size: 6.8pt, tracking: 0.05em, fill: ink-faint, upper(k)))
    parts.push(h(2.4pt))
    parts.push(text(font: font-sans, size: 7.8pt, weight: "bold", fill: ink-soft, v))
    parts.push(h(10pt))
  }
  block(above: 1pt, below: 1pt)[#parts.join()]
}

// Traceability footer of a work item.
#let status-dot(s) = {
  let col = if s == "verified" { ok } else if s == "approved" { accent }
    else if s == "implemented" { brass } else if s == "obsolete" { bad } else { ink-faint }
  box(radius: 50%, width: 3.4pt, height: 3.4pt, fill: col)
}

#let tchip(label, status: "") = box(
  inset: (x: 2.6pt, y: 1.3pt),
  radius: 1.2pt,
  fill: tint,
  stroke: 0.35pt + rule,
)[
  #text(font: font-mono, size: 6.8pt, fill: ink-soft, label)
  #if status != "" [#h(2.6pt)#status-dot(status)]
]

#let link-row(it) = {
  let out = it.links
  let back = it.backlinks
  if out.len() == 0 and back.len() == 0 { return none }
  block(above: 7pt, below: 0pt, width: 100%)[
    // SPIKE-27 : trait horizontal interieur supprime
    #grid(
      columns: (52pt, 1fr),
      column-gutter: 6pt,
      row-gutter: 2.6pt,
      // SPIKE-29 : libelle et puces alignes verticalement (centrage) —
      // l'alignement par defaut en haut faisait partir le libelle plus haut.
      align: (left + horizon, left + horizon),
      ..out.map(l => (
        text(font: font-sans, size: 6.6pt, tracking: 0.06em, fill: ink-faint, upper(l.rel.replace("_", " "))),
        block(above: 0pt, below: 0pt)[
          #let id = if l.to_doc != none and l.to_doc != "" { l.to_doc } else { l.to }
          #tchip(id, status: if l.to_status != none { l.to_status } else { "" })
        ],
      )).flatten(),
      ..if back.len() > 0 { (
        text(font: font-sans, size: 6.1pt, tracking: 0.06em, fill: ink-faint, "UTILISÉ PAR"),
        block(above: 0pt, below: 0pt)[
          #back.map(b => box()[
            #let id = if b.from_doc != none and b.from_doc != "" { b.from_doc } else { b.from }
            #tchip(id, status: if b.from_status != none { b.from_status } else { "" })
            #h(7pt)
          ]).join()
        ],
      ) } else { () },
    )
  ]
}

// One work item, rendered as a LiveDoc block.
#let item-card(it) = block(
  width: 100%,
  // SPIKE-33 : fiche insecable — un objet n'est jamais tronque entre
  // deux pages ; il passe entier a la page suivante.
  breakable: false,
  inset: (left: 9pt, right: 6pt, top: 6pt, bottom: 8pt),
  stroke: (left: 1.5pt + accent),
)[
  #grid(
    columns: (1fr, auto),
    align: (left + horizon, right + horizon),
    column-gutter: 6pt,
    block(width: 100%, above: 0pt, below: 0pt, {
      if it.outline != none and it.outline != "" {
        box(inset: (x: 3.4pt, y: 1.2pt), radius: 1.2pt, fill: accent-tint,
          text(font: font-mono, size: 6.6pt, weight: "bold", fill: accent, it.outline))
        h(6pt)
      }
      text(font: font-mono, size: 7.4pt, weight: "bold", fill: accent, if it.doc_id != none and it.doc_id != "" { it.doc_id } else { it.id })
      // SPIKE-32 : revision de l'objet (contenu SEUL du champ/attribut
      // revision, souvent une lettre) entre UID et titre ; le pid (ID)
      // n'est plus affiche dans le PDF — non demande (ecart).
      if it.at("attrs", default: (:)).at("revision", default: "") != "" {
        h(5pt)
        text(font: font-mono, size: 7.4pt, weight: "bold", fill: ink-soft, it.at("attrs", default: (:)).revision)
      }
      // SPIKE-33 : titre sur la MEME ligne que l'UID et la revision.
      h(7pt)
      text(font: font-sans, size: 11pt, weight: "bold", fill: ink, it.title)
    }),
    align(right)[
      #status-tag(it.status)
      #if it.at("suspect", default: ()).len() > 0 [
        #linebreak()
        #box(inset: (x: 3.4pt, y: 1.4pt), radius: 1.2pt, fill: brass.lighten(88%),
          stroke: 0.4pt + brass.lighten(45%),
          text(font: font-sans, size: 5.9pt, weight: "bold", tracking: 0.08em, fill: brass, "SUSPECT"))
      ]
    ],
  )
  #v(1.2pt)
  #attr-line(it.attrs)
  #block(above: 3pt, below: 0pt, width: 100%)[#eval(it.body, mode: "markup", scope: (chip: chip))]
  // SPIKE-27 : Rationale APRES le statement (ordre identique a la vue document),
  // dans son bloc a interlignage propre (fin du tassement de attr-line).
  #if it.at("attrs", default: (:)).at("rationale", default: "") != "" [
    #block(above: 4.5pt, below: 0pt, width: 100%)[
      #text(font: font-sans, size: 6.8pt, tracking: 0.05em, fill: ink-faint, "RATIONALE")
      #h(3pt)
      #text(font: font-sans, size: 8.2pt, fill: ink-soft, it.at("attrs", default: (:)).rationale)
    ]
  ]
  #link-row(it)
]

// Small metric used on cover pages and summaries.
#let metric(label, value, colour: ink) = block(above: 0pt, below: 0pt)[
  #text(font: font-sans, size: 18pt, weight: "bold", fill: colour, value)
  #v(1pt)
  #text(font: font-sans, size: 6.5pt, tracking: 0.08em, fill: ink-faint, upper(label))
]
