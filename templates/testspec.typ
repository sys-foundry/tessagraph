// Tessagraph — test specification with execution runs (Polarion-style).
#import "tessagraph.typ": *
#import "/.tessagraph/build/cards.typ": render-card

#let is-draft = sys.inputs.at("draft", default: "0") == "1"
#let docid = sys.inputs.at("doc", default: "TSP")
#let data = json("/.tessagraph/build/" + docid + ".json")

#let cases = data.items.filter(it => it.kind == "testcase").sorted(key: it => it.id)
#let runs = data.items.filter(it => it.kind == "testrun")

#let runs-of(tc) = (
  runs
    .filter(r => r.links.any(l => l.rel == "executes" and l.to == tc.id))
    .sorted(key: r => r.attrs.at("executed_at", default: ""))
    .rev()
)

#let verdict-of(tc) = {
  let rs = runs-of(tc)
  if rs.len() == 0 { "NOT RUN" } else { upper(rs.first().attrs.at("verdict", default: "—")) }
}

// Valeurs relevées d'une exécution : `N=valeur|OK` par ligne.
#let results-of(run) = {
  let raw = run.attrs.at("results", default: "")
  let m = (:)
  if raw != "" {
    for l in raw.split("\n").filter(x => x.trim() != "") {
      let kv = l.split("=")
      if kv.len() >= 2 {
        let idx = kv.at(0).trim()
        let rest = kv.slice(1).join("=").trim()
        let bits = rest.split("|")
        let val = bits.at(0).trim()
        let conf = if bits.len() > 1 { upper(bits.at(1).trim()) } else { "" }
        m.insert(idx, (value: val, conf: conf))
      }
    }
  }
  m
}

// Étapes attendues d'un cas de test (`action => attendu` par ligne).
#let steps-of(it) = {
  let raw = it.attrs.at("steps", default: "")
  if raw == "" { () } else {
    raw.split("\n").filter(l => l.trim() != "").map(l => {
      let parts = l.split("=>")
      (action: parts.at(0).trim(), expected: if parts.len() > 1 { parts.slice(1).join("=>").trim() } else { "" })
    })
  }
}

#let conf-mark(c) = {
  if c == "OK" { text(fill: rgb("#2c6a46"), weight: "bold")[✓] }
  else if c == "KO" { text(fill: rgb("#93302f"), weight: "bold")[✗] }
  else { text(fill: ink-faint)[—] }
}

#let vcolour(v) = {
  if v == "PASSED" { rgb("#2c6a46") }
  else if v == "FAILED" { rgb("#93302f") }
  else if v == "BLOCKED" { rgb("#a97a30") }
  else { ink-faint }
}

#let vpill(v) = box(
  inset: (x: 4pt, y: 1.6pt),
  radius: 1.3pt,
  fill: vcolour(v).lighten(92%),
  stroke: 0.45pt + vcolour(v).lighten(50%),
)[#text(font: font-sans, size: 6.4pt, weight: "bold", tracking: 0.08em, fill: vcolour(v), v)]

#let verdicts = cases.map(verdict-of)
#let n(v) = verdicts.filter(x => x == v).len()
#let sections = cases.map(t => t.section).dedup()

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
  summary: [Test specification: procedures, expected results and the execution record of every test case in this document.],
  meta: (
    ("Document", docid),
    ("Test cases", str(cases.len())),
    ("Executions", str(runs.len())),
    ("Passing", str(n("PASSED")) + " / " + str(cases.len())),
    ("Generated", datetime.today().display("[year]-[month]-[day]")),
    ("Engine", "Tessagraph 1.8 · Typst " + str(sys.version).split("(").at(0).trim()),
  ),
)

#pagebreak()

#heading(level: 1, outlined: true)[1 Execution status]

#grid(
  columns: (1fr,) * 5,
  gutter: 5mm,
  metric("test cases", str(cases.len())),
  metric("passed", str(n("PASSED")), colour: rgb("#2c6a46")),
  metric("failed", str(n("FAILED")), colour: rgb("#93302f")),
  metric("blocked", str(n("BLOCKED")), colour: rgb("#a97a30")),
  metric("not run", str(n("NOT RUN")), colour: ink-faint),
)
#v(4mm)

#table(
  columns: (21mm, 1fr, 19mm, 20mm, 22mm),
  inset: (x: 4pt, y: 4pt),
  stroke: 0.35pt + rule,
  align: (left, left, left, left, right),
  table.header(
    text(font: font-sans, size: 6.6pt, tracking: 0.06em, fill: ink-faint)[ID],
    text(font: font-sans, size: 6.6pt, tracking: 0.06em, fill: ink-faint)[TEST CASE],
    text(font: font-sans, size: 6.6pt, tracking: 0.06em, fill: ink-faint)[METHOD],
    text(font: font-sans, size: 6.6pt, tracking: 0.06em, fill: ink-faint)[LAST RUN],
    text(font: font-sans, size: 6.6pt, tracking: 0.06em, fill: ink-faint)[VERDICT],
  ),
  ..cases.map(t => {
    let rs = runs-of(t)
    (
      text(font: font-mono, size: 7pt, fill: accent, t.id),
      text(font: font-sans, size: 8pt, t.title),
      text(font: font-sans, size: 7.6pt, fill: ink-soft, t.attrs.at("method", default: "—")),
      text(font: font-mono, size: 6.6pt, fill: ink-soft, if rs.len() == 0 { "—" } else { rs.first().attrs.at("executed_at", default: "—") }),
      align(right, vpill(verdict-of(t))),
    )
  }).flatten(),
)

#pagebreak()

#heading(level: 1, outlined: true)[2 Test specification and execution record]

#for s in sections [
  #heading(level: 2, outlined: true, s)
  #for t in cases.filter(c => c.section == s) [
    #render-card(t, doc: docid)
    #let rs = runs-of(t)
    #block(
      width: 100%,
      inset: (left: 8pt, right: 5pt, top: 4pt, bottom: 5pt),
      stroke: (left: 1.2pt + vcolour(verdict-of(t))),
    )[
      #grid(
        columns: (20mm, 1fr, 18mm),
        column-gutter: 5pt,
        align: (left + horizon, left + horizon, right + horizon),
        vpill(verdict-of(t)),
        if rs.len() == 0 [
          #text(font: font-sans, size: 7pt, fill: ink-faint)[aucune exécution enregistrée]
        ] else [
          #text(font: font-sans, size: 7pt, fill: ink-soft)[
            dernière exécution #text(font: font-mono, size: 6.8pt, rs.first().attrs.at("executed_at", default: "—"))
            #text(font: font-sans, size: 6.8pt, fill: ink-faint)[ · ]#rs.first().attrs.at("executor", default: "—")
            #text(font: font-sans, size: 6.8pt, fill: ink-faint)[ · build ]#text(font: font-mono, size: 6.8pt, rs.first().attrs.at("build", default: "—"))
          ]
        ],
        text(font: font-mono, size: 6.2pt, fill: ink-faint)[#rs.len() run#(if rs.len() == 1 { "" } else { "s" })],
      )
      #if rs.len() > 0 and results-of(rs.first()).len() > 0 [
        #v(4pt)
        #text(font: font-sans, size: 6.1pt, tracking: 0.08em, fill: ink-faint)[PROCÈS-VERBAL D'EXÉCUTION]
        #v(2pt)
        #let res = results-of(rs.first())
        #let st = steps-of(t)
        #let pv = t.at("pv", default: ())
        #table(
          columns: (7mm, 1fr, 38mm, 38mm, 24mm),
          inset: (x: 4pt, y: 3.4pt),
          stroke: 0.3pt + rule,
          align: (center, left, left, left, center),
          table.header(
            text(font: font-sans, size: 5.9pt, tracking: 0.06em, fill: ink-faint)[N°],
            text(font: font-sans, size: 5.9pt, tracking: 0.06em, fill: ink-faint)[ACTION],
            text(font: font-sans, size: 5.9pt, tracking: 0.06em, fill: ink-faint)[ATTENDU],
            text(font: font-sans, size: 5.9pt, tracking: 0.06em, fill: ink-faint)[RELEVÉ],
            text(font: font-sans, size: 5.9pt, tracking: 0.06em, fill: ink-faint)[CONF.],
          ),
          ..st.enumerate().map(((i, step)) => {
            let r = res.at(str(i + 1), default: none)
            (
              text(font: font-mono, size: 6.4pt, fill: ink-faint, str(i + 1)),
              text(font: font-sans, size: 7.4pt, step.action),
              text(font: font-sans, size: 7.4pt, fill: ink-soft, if step.expected == "" { "—" } else { step.expected }),
              text(font: font-mono, size: 6.8pt, if r == none { "—" } else { r.value }),
              align(center, stack(
                dir: ltr,
                spacing: 1.2pt,
                if pv.len() > i and pv.at(i).at("auto", default: "") != "" {
                  text(font: font-sans, size: 5.4pt, fill: ink-faint)[auto #conf-mark(pv.at(i).at("auto", default: ""))]
                },
                if r != none and r.conf != "" {
                  text(font: font-sans, size: 5.4pt, fill: ink-faint)[décl. #conf-mark(r.conf)]
                } else { "" },
              )),
            )
          }).flatten(),
        )
        #v(2pt)
      ]
      #if rs.len() > 1 [
        #v(3pt)
        #line(length: 100%, stroke: 0.3pt + rule)
        #v(1.5pt)
        #for r in rs.slice(1) [
          #grid(
            columns: (20mm, 30mm, 1fr, 18mm),
            column-gutter: 5pt,
            align: (left, left, left, right),
            text(font: font-mono, size: 6.4pt, fill: ink-faint, r.attrs.at("executed_at", default: "—")),
            text(font: font-sans, size: 6.4pt, weight: "bold", fill: vcolour(upper(r.attrs.at("verdict", default: "—"))), upper(r.attrs.at("verdict", default: "—"))),
            text(font: font-sans, size: 6.4pt, fill: ink-faint, r.attrs.at("executor", default: "—")),
            text(font: font-mono, size: 6.2pt, fill: ink-faint, "build " + r.attrs.at("build", default: "—")),
          )
        ]
      ]
    ]
    #v(9pt)
  ]
]

#heading(level: 1, outlined: true)[3 Execution journal]

#if runs.len() == 0 [
  #text(font: font-sans, size: 8pt, fill: ink-faint)[Aucune exécution. `tessagraph testrun record` alimente ce journal.]
] else [
  #table(
    columns: (22mm, 17mm, 1fr, 19mm, 18mm, 22mm),
    inset: (x: 4pt, y: 3.6pt),
    stroke: 0.35pt + rule,
    align: (left, left, left, left, left, right),
    table.header(
      text(font: font-sans, size: 6.4pt, tracking: 0.06em, fill: ink-faint)[DATE],
      text(font: font-sans, size: 6.4pt, tracking: 0.06em, fill: ink-faint)[RUN],
      text(font: font-sans, size: 6.4pt, tracking: 0.06em, fill: ink-faint)[TEST CASE],
      text(font: font-sans, size: 6.4pt, tracking: 0.06em, fill: ink-faint)[EXECUTOR],
      text(font: font-sans, size: 6.4pt, tracking: 0.06em, fill: ink-faint)[BUILD],
      text(font: font-sans, size: 6.4pt, tracking: 0.06em, fill: ink-faint)[VERDICT],
    ),
    ..runs.sorted(key: r => r.attrs.at("executed_at", default: "")).map(r => {
      let target = r.links.find(l => l.rel == "executes")
      (
        text(font: font-mono, size: 6.6pt, r.attrs.at("executed_at", default: "—")),
        text(font: font-mono, size: 6.6pt, fill: accent, r.id),
        text(font: font-sans, size: 7.4pt, if target == none { "—" } else { target.to }),
        text(font: font-sans, size: 7.2pt, r.attrs.at("executor", default: "—")),
        text(font: font-mono, size: 6.6pt, r.attrs.at("build", default: "—")),
        align(right, vpill(upper(r.attrs.at("verdict", default: "—")))),
      )
    }).flatten(),
  )
]
