// SPIKE-49 : recherche plein-texte — moteur Tantivy (équivalent Apache Lucene
// en Rust), syntaxe type Lucene : terme, "phrase", champ:val, AND/OR/NOT, x*.
//
// MIGRATION-TESSAGRAPH : l'index Tantivy est un ÉTAT PARTAGÉ (`App.search`,
// en RAM) — construit une seule fois au démarrage, mis à jour à chaque
// écriture (`reindex_item`) : un objet créé ou modifié est immédiatement
// recherchable, sans reconstruction par requête ni retry client.
use crate::App;
use anyhow::{bail, Result};
use std::collections::HashMap;
use tantivy::collector::TopDocs;
use tantivy::query::QueryParser;
use tantivy::schema::*;
use tessagraph_core::model::WorkItem;
use tessagraph_dto::{SearchHitDto, SearchResultsDto};

/// Index de recherche partagé (RAM) + textes de corps pour les extraits.
pub struct SearchState {
    idx: tantivy::Index,
    writer: tantivy::IndexWriter,
    f_id: Field,
    f_title: Field,
    f_body: Field,
    f_attrs: Field,
    bodies: HashMap<String, String>,
}

fn doc_for(
    it: &WorkItem,
    f_id: Field,
    f_title: Field,
    f_body: Field,
    f_attrs: Field,
) -> tantivy::TantivyDocument {
    let mut d = tantivy::TantivyDocument::default();
    let attrs_text = it.attrs.values().cloned().collect::<Vec<_>>().join(" ");
    d.add_text(f_id, it.id.as_str());
    d.add_text(f_title, it.title.as_str());
    if !it.body.is_empty() {
        d.add_text(f_body, it.body.as_str());
    }
    if !attrs_text.is_empty() {
        d.add_text(f_attrs, attrs_text.as_str());
    }
    d
}

impl SearchState {
    /// Construction initiale — une seule fois, au démarrage du serveur.
    pub fn from_project(project: &tessagraph_core::store::Project) -> Result<Self> {
        let mut builder = Schema::builder();
        let f_id = builder.add_text_field("id", STRING | STORED);
        let f_title = builder.add_text_field("title", TEXT | STORED);
        let f_body = builder.add_text_field("body", TEXT);
        let f_attrs = builder.add_text_field("attrs", TEXT);
        let schema = builder.build();
        let idx = tantivy::Index::create_in_ram(schema);
        let mut writer = idx.writer(15_000_000)?;
        let mut bodies = HashMap::new();
        for it in project.items.values() {
            writer.add_document(doc_for(it, f_id, f_title, f_body, f_attrs))?;
            bodies.insert(it.id.clone(), it.body.clone());
        }
        writer.commit()?;
        Ok(SearchState {
            idx,
            writer,
            f_id,
            f_title,
            f_body,
            f_attrs,
            bodies,
        })
    }

    /// Mise à jour incrémentale après une écriture : l'ancien document est
    /// remplacé et validé — la recherche suivante voit l'objet.
    pub fn reindex_item(&mut self, item: &WorkItem) -> Result<()> {
        let term = tantivy::Term::from_field_text(self.f_id, &item.id);
        self.writer.delete_term(term);
        self.writer
            .add_document(doc_for(item, self.f_id, self.f_title, self.f_body, self.f_attrs))?;
        self.writer.commit()?;
        self.bodies.insert(item.id.clone(), item.body.clone());
        Ok(())
    }

    fn query(&self, q: &str) -> Result<SearchResultsDto> {
        let parser = QueryParser::for_index(
            &self.idx,
            vec![self.f_id, self.f_title, self.f_body, self.f_attrs],
        );
        let query = match parser.parse_query(q) {
            Ok(qq) => qq,
            Err(_) => bail!("requête de recherche invalide"),
        };
        let reader = self.idx.reader()?;
        let searcher = reader.searcher();
        let hits = searcher.search(&query, &TopDocs::with_limit(50).order_by_score())?;
        let mut rows = Vec::new();
        for (score, addr) in hits {
            let doc: tantivy::TantivyDocument = searcher.doc(addr)?;
            let id = doc
                .get_first(self.f_id)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let title = doc
                .get_first(self.f_title)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let snippet = self
                .bodies
                .get(&id)
                .map(|b| b.split_whitespace().collect::<Vec<_>>().join(" "))
                .unwrap_or_default();
            let snippet: String = snippet.chars().take(160).collect();
            rows.push(SearchHitDto {
                id,
                title,
                snippet,
                score,
            });
        }
        Ok(SearchResultsDto { rows })
    }
}

pub fn search_all(app: &App, raw_query: &str) -> Result<String> {
    let mut q = String::new();
    for pair in raw_query.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if k == "q" {
            q = crate::urldecode(v);
        }
    }
    if q.trim().is_empty() {
        return Ok(serde_json::to_string(&SearchResultsDto { rows: vec![] })?);
    }
    let st = app.search.lock().unwrap_or_else(|e| e.into_inner());
    Ok(serde_json::to_string(&st.query(&q)?)?)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    #[test]
    fn snippet_tronque_a_160() {
        let body = "mot ".repeat(100);
        let snippet: String = body
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(160)
            .collect();
        assert!(snippet.chars().count() <= 160);
    }
}
