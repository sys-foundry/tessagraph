// SPIKE-49: full-text search — Tantivy engine (Rust equivalent of Apache
// Lucene), Lucene-like syntax: term, "phrase", field:val, AND/OR/NOT, x*.
//
// The Tantivy index is a shared state (`App.search`, in RAM): built once at
// startup, then updated with the items that change. A question reads the last
// committed version and waits for nobody.
use crate::App;
use anyhow::{bail, Result};
use std::sync::Mutex;
use tantivy::collector::TopDocs;
use tantivy::query::QueryParser;
use tantivy::schema::*;
use tantivy::{IndexReader, IndexWriter, ReloadPolicy, Searcher, TantivyDocument, Term};
use tessagraph_core::model::WorkItem;
use tessagraph_core::store::Project;
use tessagraph_dto::{SearchHitDto, SearchResultsDto};

/// Memory of the writer before it makes a segment.
const WRITER_BYTES: usize = 60_000_000;

/// Shared (RAM) search index. It finds and ranks; the titles and the texts that
/// are shown come from the project.
pub struct SearchState {
    idx: tantivy::Index,
    reader: IndexReader,
    writer: Mutex<IndexWriter>,
    f_id: Field,
    f_title: Field,
    f_body: Field,
    f_attrs: Field,
}

impl SearchState {
    /// Initial build — once, at server startup.
    pub fn from_project(project: &Project) -> Result<Self> {
        let mut builder = Schema::builder();
        let f_id = builder.add_text_field("id", STRING | STORED);
        let f_title = builder.add_text_field("title", TEXT);
        let f_body = builder.add_text_field("body", TEXT);
        let f_attrs = builder.add_text_field("attrs", TEXT);
        let idx = tantivy::Index::create_in_ram(builder.build());
        let state = SearchState {
            reader: idx
                .reader_builder()
                .reload_policy(ReloadPolicy::Manual)
                .try_into()?,
            writer: Mutex::new(idx.writer(WRITER_BYTES)?),
            idx,
            f_id,
            f_title,
            f_body,
            f_attrs,
        };
        state.write(project.items.values(), &[])?;
        Ok(state)
    }

    fn document(&self, it: &WorkItem) -> TantivyDocument {
        let mut d = TantivyDocument::default();
        d.add_text(self.f_id, &it.id);
        d.add_text(self.f_title, &it.title);
        if !it.body.is_empty() {
            d.add_text(self.f_body, &it.body);
        }
        if !it.attrs.is_empty() {
            let attrs: Vec<&str> = it.attrs.values().map(String::as_str).collect();
            d.add_text(self.f_attrs, attrs.join(" "));
        }
        d
    }

    fn write<'a>(&self, items: impl Iterator<Item = &'a WorkItem>, gone: &[&str]) -> Result<()> {
        let mut writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        for id in gone {
            writer.delete_term(Term::from_field_text(self.f_id, id));
        }
        for item in items {
            writer.add_document(self.document(item))?;
        }
        writer.commit()?;
        self.reader.reload()?;
        Ok(())
    }

    /// Replace the items that changed and forget those that are gone: the next
    /// search sees it.
    pub fn update(&self, changed: &[&WorkItem], removed: &[String]) -> Result<()> {
        let mut gone: Vec<&str> = removed.iter().map(String::as_str).collect();
        gone.extend(changed.iter().map(|item| item.id.as_str()));
        self.write(changed.iter().copied(), &gone)
    }

    /// The last committed version of the index.
    pub fn searcher(&self) -> Searcher {
        self.reader.searcher()
    }

    /// The titles and the texts of a version of the project are those that its
    /// `searcher` found.
    fn query(&self, project: &Project, searcher: &Searcher, q: &str) -> Result<SearchResultsDto> {
        let parser = QueryParser::for_index(
            &self.idx,
            vec![self.f_id, self.f_title, self.f_body, self.f_attrs],
        );
        let query = match parser.parse_query(q) {
            Ok(qq) => qq,
            Err(_) => bail!("invalid search query"),
        };
        let hits = searcher.search(&query, &TopDocs::with_limit(50).order_by_score())?;
        let mut rows = Vec::new();
        for (score, addr) in hits {
            let doc: TantivyDocument = searcher.doc(addr)?;
            let id = doc.get_first(self.f_id).and_then(|v| v.as_str()).unwrap_or("");
            // Removed since this version of the index.
            let Some(item) = project.items.get(id) else {
                continue;
            };
            rows.push(SearchHitDto {
                id: item.id.clone(),
                title: item.title.clone(),
                snippet: snippet(&item.body),
                score,
            });
        }
        Ok(SearchResultsDto { rows })
    }
}

/// First words of a text, on one line.
fn snippet(body: &str) -> String {
    let mut out = String::new();
    // Every word that starts within the first 160 characters is there.
    for word in body.split_whitespace().take(160) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out.chars().take(160).collect()
}

pub fn search_all(app: &App, raw_query: &str) -> Result<String> {
    let q = crate::param(raw_query, "q").unwrap_or_default();
    if q.trim().is_empty() {
        return Ok(serde_json::to_string(&SearchResultsDto { rows: vec![] })?);
    }
    let view = crate::state::current(app)?;
    let state = app.search.read().unwrap_or_else(|e| e.into_inner()).clone();
    let found = state.query(&view.project, &view.searcher, &q)?;
    Ok(serde_json::to_string(&found)?)
}

/// Number of items proposed while a link target is typed.
const SUGGESTIONS: usize = 20;

/// Items whose identifier starts with what is typed, then those that a search
/// finds. The order of the items gives the first ones without reading the rest.
pub fn suggest(app: &App, raw_query: &str) -> Result<String> {
    let typed = crate::param(raw_query, "q")
        .unwrap_or_default()
        .trim()
        .to_string();
    let mut rows: Vec<SearchHitDto> = Vec::new();
    if !typed.is_empty() {
        let view = crate::state::current(app)?;
        // An identifier is written in capitals, unless the project chose its
        // prefixes otherwise.
        let mut heads = vec![
            typed.to_ascii_uppercase(),
            typed.clone(),
            typed.to_ascii_lowercase(),
        ];
        heads.sort_unstable();
        heads.dedup();
        for head in heads {
            let named = view.project.items.range(head.clone()..);
            rows.extend(
                named
                    .take_while(|(id, _)| id.starts_with(&head))
                    .take(SUGGESTIONS - rows.len())
                    .map(|(id, item)| SearchHitDto {
                        id: id.clone(),
                        title: item.title.clone(),
                        snippet: String::new(),
                        score: 0.0,
                    }),
            );
        }
        let state = app.search.read().unwrap_or_else(|e| e.into_inner()).clone();
        // What is typed may not be a complete question yet.
        if let Ok(found) = state.query(&view.project, &view.searcher, &typed) {
            for hit in found.rows {
                if rows.len() < SUGGESTIONS && !rows.iter().any(|row| row.id == hit.id) {
                    rows.push(hit);
                }
            }
        }
    }
    Ok(serde_json::to_string(&SearchResultsDto { rows })?)
}

#[cfg(test)]
mod tests {
    use super::snippet;

    #[test]
    fn a_snippet_is_one_line_of_160_characters() {
        assert_eq!(snippet("one\n\n  two\tthree "), "one two three");
        assert_eq!(snippet(&"é ".repeat(500)).chars().count(), 160);
        assert_eq!(snippet(&"x".repeat(500)).len(), 160);
    }
}
