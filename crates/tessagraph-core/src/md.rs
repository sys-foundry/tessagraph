// ANSSI 0.1.2: `indexing_slicing` is deny at workspace level. This
// parser of the historical 2021 core relies end to end on
// slices derived from `find` on ASCII markers (bounded by
// construction): the systematic `.get()` rewrite is deferred work
// for 0.2.0 — exception limited TO THIS FILE, the rest of the crate is
// sous gate stricte.
#![allow(
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]
//! Minimal, dependency-free Markdown -> Typst markup converter.
//!
//! Requirement bodies are written in Markdown so they stay readable in git and
//! on GitHub; the renderer emits Typst markup for the printed document.
//! Supported: paragraphs consisting of plain text, `**bold**`, `*italic*`,
//! `` `code` ``, `[text](url)`, `[[ITEM-ID]]` cross references, `#` headings,
//! `-` / `1.` lists, fenced code blocks and `>` quotes.

use std::collections::HashSet;

/// Convert an item body to Typst markup.
///
/// `known` is the set of item ids rendered in the same document; cross
/// references to those become links, the others stay plain chips.
/// Numbering context for captions: `prefix` is the section number
/// (`1.1`), and the counters run per section, so a section restarts at 1.
#[derive(Debug, Clone, Default)]
pub struct Captions {
    pub prefix: String,
    pub tables: u32,
    pub figures: u32,
}

impl Captions {
    /// Captions follow the heading number (`Table 1-1`, `Table 1.1-2`): the
    /// outline prefix belongs to objects, and mixing the two makes tables
    /// impossible to cite by section.
    pub fn for_section(number: &str) -> Self {
        Captions {
            prefix: number.to_string(),
            tables: 0,
            figures: 0,
        }
    }

    fn table(&mut self) -> String {
        self.tables += 1;
        self.label("Table", self.tables)
    }

    fn figure(&mut self) -> String {
        self.figures += 1;
        self.label("Figure", self.figures)
    }

    fn label(&self, kind: &str, n: u32) -> String {
        if self.prefix.is_empty() {
            format!("{kind} {n}")
        } else {
            format!("{kind} {}-{n}", self.prefix)
        }
    }
}

pub fn to_typst(md: &str, known: &HashSet<String>) -> String {
    let mut caps = Captions::default();
    to_typst_numbered(md, known, &mut caps)
}

/// Same as `to_typst`, but table and figure captions carry the section-scoped
/// number (`Table 1.1-2`), and the counters are shared across the items of one
/// section so numbering never restarts per artefact.
pub fn to_typst_numbered(md: &str, known: &HashSet<String>, caps: &mut Captions) -> String {
    let lines: Vec<&str> = md.lines().collect();
    let mut out = String::new();
    let mut i = 0usize;

    while i < lines.len() {
        let raw = lines[i];
        let line = raw.trim_end();
        if line.trim().is_empty() {
            i += 1;
            continue;
        }

        // Fenced code block.
        if let Some(fence) = fence_open(line) {
            i += 1;
            let mut buf = String::new();
            while i < lines.len() && !fence_closes(lines[i], fence) {
                buf.push_str(lines[i]);
                buf.push('\n');
                i += 1;
            }
            i += 1;
            out.push_str(&format!(
                "#block(width: 100%, fill: luma(245), radius: 2pt, inset: 7pt, stroke: 0.5pt + luma(214))[#raw({}, block: true, lang: \"text\")]\n\n",
                typst_str(&buf)
            ));
            continue;
        }

        // Horizontal rule.
        let t = line.trim();
        if t == "---" || t == "***" || t == "___" {
            out.push_str("#v(2pt)\n#rect(width: 100%, height: 0.6pt, fill: luma(200))\n#v(2pt)\n\n");
            i += 1;
            continue;
        }

        // Heading.
        if let Some((level, text)) = heading(line) {
            let lvl = (level + 1).min(4);
            out.push_str(&format!(
                "#heading(level: {lvl}, outlined: false, numbering: none)[{}]\n\n",
                inline(text, known)
            ));
            i += 1;
            continue;
        }

        // Pipe table -> numbered, captioned figure (feeds the table of tables).
        if line.trim_start().starts_with('|') && i + 1 < lines.len() && is_separator(lines[i + 1]) {
            let owned: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
            let (header, rows, next) = parse_table(&owned, i);
            i = next;
            // The caption may sit after a blank line — Markdown writers (and
            // our own seed data) separate the table from its legend.
            let mut caption = String::new();
            let mut look = i;
            while look < lines.len() && lines[look].trim().is_empty() && look < i + 3 {
                look += 1;
            }
            if look < lines.len() {
                let l = lines[look].trim();
                if let Some(c) = l.strip_prefix("Table:").or_else(|| l.strip_prefix("Caption:")) {
                    caption = c.trim().to_string();
                    i = look + 1;
                }
            }
            let cols = header.len().max(1);
            let mut cells: Vec<String> = Vec::new();
            for c in &header {
                cells.push(format!("[#strong[{}]]", inline(c, known)));
            }
            for row in &rows {
                for k in 0..cols {
                    let cell = row.get(k).cloned().unwrap_or_default();
                    cells.push(format!("[{}]", inline(&cell, known)));
                }
            }
            let number = caps.table();
            let cap_text = if caption.is_empty() {
                String::new()
            } else {
                format!(" · {}", caption)
            };
            let cap = format!(", caption: [{}]", inline(&format!("{number}{cap_text}"), known));
            out.push_str(&format!(
                "#figure(table(columns: {cols}, stroke: 0.4pt + luma(205), inset: 4pt, {}){cap}, kind: table, supplement: none, numbering: none)\n\n",
                cells.join(", ")
            ));
            continue;
        }

        // Standalone image -> numbered figure (feeds the table of figures).
        if let Some((alt, src)) = standalone_image(line) {
            let number = caps.figure();
            let label = if alt.trim().is_empty() {
                number.clone()
            } else {
                format!("{number} · {}", alt.trim())
            };
            out.push_str(&format!(
                "#figure(image({}, width: 100%), caption: [{}], kind: image, supplement: none, numbering: none)\n\n",
                typst_str(&src),
                inline(&label, known)
            ));
            i += 1;
            continue;
        }

        // Block quote.
        if t.starts_with('>') {
            let mut buf = String::new();
            while i < lines.len() {
                let l = lines[i].trim();
                if let Some(rest) = l.strip_prefix('>') {
                    if !buf.is_empty() {
                        buf.push(' ');
                    }
                    buf.push_str(rest.trim());
                    i += 1;
                } else {
                    break;
                }
            }
            out.push_str(&format!(
                "#block(width: 100%, inset: (left: 10pt), stroke: (left: 1.2pt + luma(190)))[#emph[{}]]\n\n",
                inline(&buf, known)
            ));
            continue;
        }

        // Bullet list.
        if line.trim_start().starts_with("- ") || line.trim_start().starts_with("* ") {
            let mut items = Vec::new();
            while i < lines.len() {
                let l = lines[i].trim_start();
                let bullet = l.strip_prefix("- ").or_else(|| l.strip_prefix("* "));
                match bullet {
                    Some(rest) => {
                        items.push(format!("[{}]", inline(rest.trim(), known)));
                        i += 1;
                    }
                    None => break,
                }
            }
            out.push_str(&format!("#list(tight: true, {})\n\n", items.join(", ")));
            continue;
        }

        // Ordered list.
        if let Some(first) = ordered_marker(line) {
            let start: u32 = first.trim_end_matches('.').parse().unwrap_or(1);
            let mut items = Vec::new();
            while i < lines.len() {
                match ordered_marker(lines[i]) {
                    Some(_) => {
                        let l = lines[i].trim_start();
                        let rest = l.split_once(". ").map(|(_, r)| r).unwrap_or("");
                        items.push(format!("[{}]", inline(rest.trim(), known)));
                        i += 1;
                    }
                    None => break,
                }
            }
            let start_arg = if start > 1 {
                format!("start: {start}, ")
            } else {
                String::new()
            };
            out.push_str(&format!(
                "#enum(tight: true, {start_arg}{})\n\n",
                items.join(", ")
            ));
            continue;
        }

        // Paragraph: consecutive plain lines.
        let mut buf = String::new();
        while i < lines.len() {
            let l = lines[i];
            let lt = l.trim();
            if lt.is_empty() {
                break;
            }
            let starts_block = heading(l).is_some()
                || fence_open(lt).is_some()
                || lt.starts_with("- ")
                || lt.starts_with("* ")
                || lt.starts_with('>')
                || ordered_marker(l).is_some();
            if starts_block && !buf.is_empty() {
                break;
            }
            if starts_block && buf.is_empty() {
                // A single stray marker: treat as text to avoid an infinite loop.
                buf.push_str(lt);
                i += 1;
                continue;
            }
            if !buf.is_empty() {
                buf.push(' ');
            }
            buf.push_str(lt);
            i += 1;
        }
        if !buf.is_empty() {
            out.push_str(&format!("#par[{}]\n\n", inline(&buf, known)));
        } else {
            i += 1;
        }
    }

    out.trim_end().to_string()
}

/// Opening code fence: its character and its length.
pub(crate) fn fence_open(line: &str) -> Option<(char, usize)> {
    let t = line.trim();
    let mark = t.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let len = t.chars().take_while(|c| *c == mark).count();
    // "```a``` text" is inline code, not a fence.
    let inline = mark == '`' && t[len..].contains('`');
    (len >= 3 && !inline).then_some((mark, len))
}

/// Closes a fence: same character, at least as long, nothing after it.
pub(crate) fn fence_closes(line: &str, (mark, len): (char, usize)) -> bool {
    let t = line.trim();
    t.chars().all(|c| c == mark) && t.chars().count() >= len
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let t = line.trim_start();
    let level = t.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&level) {
        let rest = &t[level..];
        if rest.starts_with(' ') {
            return Some((level, rest.trim()));
        }
    }
    None
}

fn ordered_marker(line: &str) -> Option<&str> {
    let t = line.trim_start();
    let digits: String = t.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    let rest = &t[digits.len()..];
    if rest.starts_with(". ") {
        Some(&t[..digits.len() + 1])
    } else {
        None
    }
}

/// Inline conversion.
fn inline(text: &str, known: &HashSet<String>) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;

    while i < chars.len() {
        let c = chars[i];

        // Escaped character from the source Markdown.
        if c == '\\' && i + 1 < chars.len() {
            out.push_str(&escape(chars[i + 1]));
            i += 2;
            continue;
        }

        // Cross reference [[REQ-0001]]
        if c == '[' && i + 1 < chars.len() && chars[i + 1] == '[' {
            if let Some(close) = find_seq(&chars, i + 2, &[']', ']']) {
                let id: String = chars[i + 2..close].iter().collect();
                let id = id.trim().to_string();
                if known.contains(&id) {
                    out.push_str(&format!(
                        "#link(label({}))[#chip({})]",
                        typst_str(&label_name(&id)),
                        typst_str(&id)
                    ));
                } else {
                    out.push_str(&format!("#chip({})", typst_str(&id)));
                }
                i = close + 2;
                continue;
            }
        }

        // Link [text](url)
        if c == '[' {
            if let Some(close) = find_char(&chars, i + 1, ']') {
                if close + 1 < chars.len() && chars[close + 1] == '(' {
                    if let Some(paren) = find_char(&chars, close + 2, ')') {
                        let label: String = chars[i + 1..close].iter().collect();
                        let url: String = chars[close + 2..paren].iter().collect();
                        out.push_str(&format!(
                            "#link({})[{}]",
                            typst_str(url.trim()),
                            inline(label.trim(), known)
                        ));
                        i = paren + 1;
                        continue;
                    }
                }
            }
            out.push_str("\\[");
            i += 1;
            continue;
        }

        // Bold **text**
        if c == '*' && i + 1 < chars.len() && chars[i + 1] == '*' {
            if let Some(close) = find_seq(&chars, i + 2, &['*', '*']) {
                let inner: String = chars[i + 2..close].iter().collect();
                out.push_str(&format!("*{}*", inline(&inner, known)));
                i = close + 2;
                continue;
            }
            out.push_str("\\*");
            i += 1;
            continue;
        }

        // Italic *text*
        if c == '*' {
            if let Some(close) = find_char(&chars, i + 1, '*') {
                let inner: String = chars[i + 1..close].iter().collect();
                out.push('_');
                out.push_str(&inline(&inner, known));
                out.push('_');
                i = close + 1;
                continue;
            }
            out.push_str("\\*");
            i += 1;
            continue;
        }

        // Inline code `code`
        if c == '`' {
            if let Some(close) = find_char(&chars, i + 1, '`') {
                let inner: String = chars[i + 1..close].iter().collect();
                out.push_str(&format!("#raw({})", typst_str(&inner)));
                i = close + 1;
                continue;
            }
            out.push_str("\\`");
            i += 1;
            continue;
        }

        // `//` and `/*` open a comment, except in the `://` of an address; a
        // mark followed by a space opens a list or a heading at the start.
        let next = chars.get(i + 1);
        let comment = c == '/' && matches!(next, Some('/' | '*')) && !out.ends_with(':');
        let block =
            out.is_empty() && matches!(c, '-' | '+' | '=' | '/') && matches!(next, None | Some(' ' | '='));
        if comment || block {
            out.push('\\');
        }
        out.push_str(&escape(c));
        i += 1;
    }

    out
}

fn escape(c: char) -> String {
    match c {
        '#' | '$' | '@' | '~' | '\\' | '<' | '>' | '[' | ']' | '_' | '*' | '`' => format!("\\{c}"),
        _ => c.to_string(),
    }
}

fn find_char(chars: &[char], from: usize, needle: char) -> Option<usize> {
    (from..chars.len()).find(|&k| chars[k] == needle)
}

fn find_seq(chars: &[char], from: usize, needle: &[char]) -> Option<usize> {
    if chars.len() < needle.len() {
        return None;
    }
    (from..=chars.len() - needle.len()).find(|&k| chars[k..k + needle.len()] == *needle)
}

fn label_name(id: &str) -> String {
    id.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

/// Typst string literal.
pub fn typst_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_fence_closes_only_on_its_own_marker() {
        let src = "````\n```\ninner\n```not-a-close\n````\n\nafter\n";
        let out = to_typst(src, &known(&[]));
        assert_eq!(out.matches("#raw(").count(), 1, "{out}");
        assert!(out.contains("#par[after]"), "{out}");
        let html = to_html(src);
        assert!(html.contains("<p>after</p>"), "{html}");
        assert!(html.contains("```not-a-close"), "{html}");
        assert_eq!(fence_open("```a``` text"), None);
    }

    #[test]
    fn literal_marks_do_not_become_typst_syntax() {
        let k = known(&[]);
        assert_eq!(to_typst("\\*literal\\*", &k), "#par[\\*literal\\*]");
        assert_eq!(to_typst("a // b", &k), "#par[a \\// b]");
        assert_eq!(to_typst("https://x.tld", &k), "#par[https://x.tld]");
        assert_eq!(to_typst("= 4 V", &k), "#par[\\= 4 V]");
    }

    #[test]
    fn html_keeps_the_list_start_and_drops_script_links() {
        assert!(to_html("3. third\n4. fourth").starts_with("<ol start=\"3\">"));
        assert!(to_html("1. first").starts_with("<ol>"));
        for bad in ["javascript:alert(1)", " JaVaScript:x", "data:text/html,x"] {
            let out = to_html(&format!("[click]({bad})"));
            assert!(!out.contains("href"), "{out}");
        }
        assert!(to_html("[doc](a/b.md#x:y)").contains("href"));
    }

    #[test]
    fn escapes_markup_specials() {
        let out = to_typst("Cost is 10$ per #unit", &known(&[]));
        assert!(out.contains("\\$"));
        assert!(out.contains("\\#"));
    }

    #[test]
    fn converts_emphasis_and_code() {
        let out = to_typst("A **bold** and *soft* and `x=1` word.", &known(&[]));
        assert!(out.contains("*bold*"));
        assert!(out.contains("_soft_"));
        assert!(out.contains("#raw(\"x=1\")"));
    }

    #[test]
    fn hostile_cross_reference_stays_inside_its_string() {
        let out = to_typst("See [[a\"b]]", &known(&[]));
        assert!(!out.contains("a\"b"), "{out}");
    }

    #[test]
    fn cross_reference_becomes_link_when_known() {
        let out = to_typst("See [[TC-0001]] and [[TC-9999]].", &known(&["TC-0001"]));
        assert!(out.contains("#link(label(\"TC_0001\"))[#chip(\"TC-0001\")]"));
        assert!(out.contains("#chip(\"TC-9999\")"));
    }

    #[test]
    fn lists_and_headings() {
        let src = "## Sub heading\n\n- one\n- two\n\n1. first\n2. second\n";
        let out = to_typst(src, &known(&[]));
        assert!(out.contains("#heading(level: 3"));
        assert!(out.contains("#list(tight: true, [one], [two])"));
        assert!(out.contains("#enum(tight: true, [first], [second])"));
    }

    #[test]
    fn fenced_code_is_raw_block() {
        let out = to_typst("```\nlet x = 1;\n```\n", &known(&[]));
        assert!(out.contains("#raw("));
        assert!(out.contains("block: true"));
    }

    // -- added coverage: hr, quote, enum starting at N, captioned tables, images --

    #[test]
    fn filet_citation_et_enum_numerotee() {
        let src = "para\n\n---\n\n> a quote\n> on two lines\n\n3. third\n4. fourth\n";
        let out = to_typst(src, &known(&[]));
        assert!(
            out.contains("#rect(width: 100%, height: 0.6pt"),
            "horizontal rule: {out}"
        );
        assert!(
            out.contains("#block(width: 100%, inset: (left: 10pt)"),
            "quote: {out}"
        );
        assert!(out.contains("quote on two lines"));
        assert!(
            out.contains("#enum(tight: true, start: 3, [third], [fourth])"),
            "enum: {out}"
        );
    }

    #[test]
    fn tableau_legende_et_numerotation_de_section() {
        let mut caps = Captions::for_section("2.1");
        let src = "| a | b |\n|---|---|\n| 1 | 2 |\n\nTable: my caption\n";
        let out = to_typst_numbered(src, &known(&[]), &mut caps);
        assert!(out.contains("#figure(table(columns: 2"), "table: {out}");
        assert!(out.contains("Table 2.1-1 · my caption"), "caption: {out}");
        assert_eq!(caps.tables, 1);
        // without a prefix: simple numbering, and a "Caption:" caption accepted
        let mut caps2 = Captions::default();
        let src2 = "| x |\n|---|\n| 1 |\n\nCaption: note\n";
        let out2 = to_typst_numbered(src2, &known(&[]), &mut caps2);
        assert!(out2.contains("Table 1 · note"), "simple caption: {out2}");
    }

    #[test]
    fn image_seule_devient_une_figure_numerotee() {
        let out = to_typst("![Braking diagram](img/brake.png)", &known(&[]));
        assert!(
            out.contains("#figure(image(\"/img/brake.png\", width: 100%)"),
            "image: {out}"
        );
        assert!(out.contains("Figure 1 · Braking diagram"));
        // image without a caption
        let out2 = to_typst("![](img/x.png)", &known(&[]));
        assert!(out2.contains("caption: [Figure 1]"), "{out2}");
        // source with a space: not a standalone image, falls back to a paragraph (link)
        let out3 = to_typst("![a](my image.png)", &known(&[]));
        assert!(out3.contains("#par["), "{out3}");
        assert!(out3.contains("#link(\"my image.png\")"), "{out3}");
        // level-6 heading: capped at render level 4
        let out4 = to_typst("###### very deep", &known(&[]));
        assert!(out4.contains("#heading(level: 4"), "{out4}");
    }

    #[test]
    fn inline_defend_les_constructions_ouvertes() {
        let k = known(&[]);
        // bold then italic unclosed: asterisks escaped
        assert!(to_typst("a **b", &k).contains("a \\*\\*b"));
        assert!(to_typst("a *b", &k).contains("a \\*b"));
        // code and lone bracket
        assert!(to_typst("a `b", &k).contains("a \\`b"));
        assert!(to_typst("a [b", &k).contains("a \\[b"));
        // escaping backslash: the next character stays literal
        assert!(to_typst("a \\*b", &k).contains("a \\*b"));
        // lien markdown simple
        assert!(
            to_typst("see [the docs](https://example.tld)", &k)
                .contains("#link(\"https://example.tld\")[the docs]"),
            "lien markdown"
        );
        // typst special characters
        let out = to_typst("a@b c~d <e> _f_", &k);
        assert!(
            out.contains("\\@") && out.contains("\\~") && out.contains("\\<") && out.contains("\\_"),
            "{out}"
        );
    }

    #[test]
    fn typst_str_echappe_guillemets_et_sauts() {
        assert_eq!(typst_str("a\"b\\c\nd"), "\"a\\\"b\\\\c\\nd\"");
        assert_eq!(typst_str(""), "\"\"");
    }
}

// ---------------------------------------------------------------------------
// HTML rendering (editor views). Same subset as the Typst path so the two
// surfaces never disagree about what the prose says.
// ---------------------------------------------------------------------------

pub fn to_html(md: &str) -> String {
    let lines: Vec<&str> = md.lines().collect();
    let mut out = String::new();
    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i].trim_end();
        if line.trim().is_empty() {
            i += 1;
            continue;
        }
        // Pipe table -> real HTML table. Must be tested before every other
        // branch: a row starts with '|' and would otherwise fall through to the
        // paragraph path, printing the pipes verbatim (the annexe B defect).
        if line.trim_start().starts_with('|') && i + 1 < lines.len() && is_separator(lines[i + 1]) {
            let owned: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
            let (header, rows, next) = parse_table(&owned, i);
            i = next;
            // The caption may sit after a blank line — Markdown writers (and
            // our own seed data) separate the table from its legend.
            let mut caption = String::new();
            let mut look = i;
            while look < lines.len() && lines[look].trim().is_empty() && look < i + 3 {
                look += 1;
            }
            if look < lines.len() {
                let l = lines[look].trim();
                if let Some(c) = l.strip_prefix("Table:").or_else(|| l.strip_prefix("Caption:")) {
                    caption = c.trim().to_string();
                    i = look + 1;
                }
            }
            let cols = header.len().max(1);
            out.push_str("<table class=\"mdtable\"><thead><tr>");
            for c in &header {
                out.push_str(&format!("<th>{}</th>", inline_html(c)));
            }
            out.push_str("</tr></thead><tbody>");
            for row in &rows {
                out.push_str("<tr>");
                for k in 0..cols {
                    out.push_str(&format!(
                        "<td>{}</td>",
                        inline_html(row.get(k).cloned().unwrap_or_default().as_str())
                    ));
                }
                out.push_str("</tr>");
            }
            out.push_str("</tbody></table>");
            if !caption.is_empty() {
                out.push_str(&format!(
                    "<div class=\"mdcaption\">{}</div>",
                    inline_html(&caption)
                ));
            }
            continue;
        }

        if let Some(fence) = fence_open(line) {
            i += 1;
            let mut buf = String::new();
            while i < lines.len() && !fence_closes(lines[i], fence) {
                buf.push_str(&html_escape(lines[i]));
                buf.push('\n');
                i += 1;
            }
            i += 1;
            out.push_str(&format!("<pre><code>{}</code></pre>", buf));
            continue;
        }
        let t = line.trim();
        if t == "---" || t == "***" {
            out.push_str("<hr>");
            i += 1;
            continue;
        }
        if let Some((level, text)) = heading(line) {
            out.push_str(&format!(
                "<h{}>{}</h{}>",
                (level + 2).min(6),
                inline_html(text),
                (level + 2).min(6)
            ));
            i += 1;
            continue;
        }
        if t.starts_with('>') {
            let mut buf = String::new();
            while i < lines.len() {
                match lines[i].trim().strip_prefix('>') {
                    Some(rest) => {
                        if !buf.is_empty() {
                            buf.push(' ');
                        }
                        buf.push_str(rest.trim());
                        i += 1;
                    }
                    None => break,
                }
            }
            out.push_str(&format!("<blockquote>{}</blockquote>", inline_html(&buf)));
            continue;
        }
        if line.trim_start().starts_with("- ") || line.trim_start().starts_with("* ") {
            out.push_str("<ul>");
            while i < lines.len() {
                let l = lines[i].trim_start();
                match l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")) {
                    Some(rest) => {
                        out.push_str(&format!("<li>{}</li>", inline_html(rest.trim())));
                        i += 1;
                    }
                    None => break,
                }
            }
            out.push_str("</ul>");
            continue;
        }
        if let Some(first) = ordered_marker(line) {
            match first.trim_end_matches('.').parse::<u32>() {
                Ok(start) if start != 1 => out.push_str(&format!("<ol start=\"{start}\">")),
                _ => out.push_str("<ol>"),
            }
            while i < lines.len() {
                if ordered_marker(lines[i]).is_none() {
                    break;
                }
                let l = lines[i].trim_start();
                let rest = l.split_once(". ").map(|(_, r)| r).unwrap_or("");
                out.push_str(&format!("<li>{}</li>", inline_html(rest.trim())));
                i += 1;
            }
            out.push_str("</ol>");
            continue;
        }
        let mut buf = String::new();
        while i < lines.len() {
            let l = lines[i];
            let lt = l.trim();
            if lt.is_empty() {
                break;
            }
            let block = heading(l).is_some()
                || fence_open(lt).is_some()
                || lt.starts_with("- ")
                || lt.starts_with("* ")
                || lt.starts_with('>')
                || ordered_marker(l).is_some();
            if block && !buf.is_empty() {
                break;
            }
            if !buf.is_empty() {
                buf.push(' ');
            }
            buf.push_str(lt);
            i += 1;
        }
        if !buf.is_empty() {
            out.push_str(&format!("<p>{}</p>", inline_html(&buf)));
        }
    }
    out
}

fn inline_html(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() {
            out.push_str(&html_escape(&chars[i + 1].to_string()));
            i += 2;
            continue;
        }
        if c == '!' && i + 1 < chars.len() && chars[i + 1] == '[' {
            if let Some(cb) = find_seq(&chars, i + 2, &[']', '(']) {
                if let Some(ce) = find_seq(&chars, cb + 1, &[')']) {
                    let alt: String = chars[i + 2..cb].iter().collect();
                    let src: String = chars[cb + 2..ce].iter().collect();
                    let src = src.trim();
                    if !src.is_empty() && !src.contains('"') {
                        out.push_str(&format!(
                            "<img class=\"mdimg\" src=\"{}\" alt=\"{}\" loading=\"lazy\">",
                            html_escape(src),
                            html_escape(alt.trim())
                        ));
                        i = ce + 1;
                        continue;
                    }
                }
            }
        }
        if c == '[' && i + 1 < chars.len() && chars[i + 1] == '[' {
            if let Some(close) = find_seq(&chars, i + 2, &[']', ']']) {
                let id: String = chars[i + 2..close].iter().collect();
                let id = id.trim().to_string();
                out.push_str(&format!(
                    "<span class=\"xref\" data-id=\"{}\">{}</span>",
                    html_escape(&id),
                    html_escape(&id)
                ));
                i = close + 2;
                continue;
            }
        }
        if c == '[' {
            if let Some(close) = find_char(&chars, i + 1, ']') {
                if close + 1 < chars.len() && chars[close + 1] == '(' {
                    if let Some(paren) = find_char(&chars, close + 2, ')') {
                        let label: String = chars[i + 1..close].iter().collect();
                        let url: String = chars[close + 2..paren].iter().collect();
                        if safe_url(url.trim()) {
                            out.push_str(&format!(
                                "<a href=\"{}\" target=\"_blank\" rel=\"noopener\">{}</a>",
                                html_escape(url.trim()),
                                inline_html(label.trim())
                            ));
                        } else {
                            out.push_str(&inline_html(label.trim()));
                        }
                        i = paren + 1;
                        continue;
                    }
                }
            }
            out.push('[');
            i += 1;
            continue;
        }
        if c == '*' && i + 1 < chars.len() && chars[i + 1] == '*' {
            if let Some(close) = find_seq(&chars, i + 2, &['*', '*']) {
                let inner: String = chars[i + 2..close].iter().collect();
                out.push_str(&format!("<strong>{}</strong>", inline_html(&inner)));
                i = close + 2;
                continue;
            }
            out.push('*');
            i += 1;
            continue;
        }
        if c == '*' {
            if let Some(close) = find_char(&chars, i + 1, '*') {
                let inner: String = chars[i + 1..close].iter().collect();
                out.push_str(&format!("<em>{}</em>", inline_html(&inner)));
                i = close + 1;
                continue;
            }
            out.push('*');
            i += 1;
            continue;
        }
        if c == '`' {
            if let Some(close) = find_char(&chars, i + 1, '`') {
                let inner: String = chars[i + 1..close].iter().collect();
                out.push_str(&format!("<code>{}</code>", html_escape(&inner)));
                i = close + 1;
                continue;
            }
            out.push('`');
            i += 1;
            continue;
        }
        out.push_str(&html_escape(&c.to_string()));
        i += 1;
    }
    out
}

/// Links the editor may open: relative ones and the usual schemes. Anything
/// else (`javascript:`…) would run in the page.
fn safe_url(url: &str) -> bool {
    let scheme: String = url
        .chars()
        .take_while(|c| !matches!(c, '/' | '?' | '#' | ':'))
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .collect();
    let has_scheme = url
        .find(':')
        .is_some_and(|at| !url[..at].contains(['/', '?', '#']));
    !has_scheme || matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https" | "mailto")
}

pub fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod html_tests {
    use super::*;

    #[test]
    fn html_escapes_and_marks_up() {
        let out = to_html("A **b** and `x<y` with [[REQ-0001]]");
        assert!(out.contains("<strong>b</strong>"));
        assert!(out.contains("<code>x&lt;y</code>"));
        assert!(out.contains("class=\"xref\""));
    }

    // -- added coverage: captioned table, hr, quote, lists, image, link, escaping --

    #[test]
    fn html_traite_tableaux_images_citations_et_listes() {
        let src = "| a | b |\n|---|---|\n| 1 | 2 |\n\nTable: caption\n\n***\n\n> quote\n\n1. one\n2. two\n\n![alt](img.png) and [site](https://x.tld) et <b>&</b>\n";
        let out = to_html(src);
        assert!(out.contains("<table class=\"mdtable\">"), "{out}");
        assert!(out.contains("<div class=\"mdcaption\">caption</div>"), "{out}");
        assert!(out.contains("<hr>"), "{out}");
        assert!(out.contains("<blockquote>quote</blockquote>"), "{out}");
        assert!(out.contains("<ol>"), "{out}");
        assert!(out.contains("<img class=\"mdimg\" src=\"img.png\""), "{out}");
        assert!(out.contains("<a href=\"https://x.tld\""), "{out}");
        assert!(out.contains("&lt;b&gt;&amp;&lt;/b&gt;"), "{out}");
    }

    #[test]
    fn html_image_cassree_et_code_non_ferme_reposent_en_texte() {
        // empty image source: no img tag, the brackets stay
        let out = to_html("![alt]");
        assert!(out.contains("<p>"), "{out}");
        assert!(!out.contains("<img"), "{out}");
        // lone code delimiter: rendered as plain text
        let out2 = to_html("a ` lone");
        assert!(out2.contains("`"), "{out2}");
        assert!(!out2.contains("<code>"), "{out2}");
    }
}

fn is_separator(line: &str) -> bool {
    let t = line.trim();
    if !t.starts_with('|') && !t.starts_with('+') && !t.starts_with('-') {
        return false;
    }
    t.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ' | '+')) && t.chars().any(|c| c == '-')
}

fn split_row(line: &str) -> Vec<String> {
    let t = line.trim().trim_start_matches('|').trim_end_matches('|');
    t.split('|').map(|c| c.trim().to_string()).collect()
}

fn parse_table(lines: &[String], start: usize) -> (Vec<String>, Vec<Vec<String>>, usize) {
    let header = split_row(&lines[start]);
    let mut rows = Vec::new();
    let mut i = start + 2;
    while i < lines.len() {
        let t = lines[i].trim();
        if !t.starts_with('|') {
            break;
        }
        rows.push(split_row(t));
        i += 1;
    }
    (header, rows, i)
}

/// `![alt](path)` on its own line.
fn standalone_image(line: &str) -> Option<(String, String)> {
    let t = line.trim();
    let rest = t.strip_prefix("![")?;
    let (alt, after) = rest.split_once("](")?;
    let src = after.strip_suffix(')')?;
    if src.contains(' ') && !src.starts_with('/') {
        return None;
    }
    let src = if src.starts_with('/') {
        src.to_string()
    } else {
        format!("/{src}")
    };
    Some((alt.to_string(), src))
}
