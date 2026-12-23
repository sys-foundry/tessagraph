//! Traceability matrix construction (rows = source kind, columns = target kind).

use anyhow::{bail, Result};

use crate::model::{Kind, Status, WorkItem};
use crate::store::Project;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellState {
    /// Target exists, is verified.
    Verified,
    /// Target exists and is approved/implemented but not yet verified.
    Covered,
    /// Target exists in draft/review.
    Planned,
    None,
}

impl CellState {
    pub fn as_str(self) -> &'static str {
        match self {
            CellState::Verified => "verified",
            CellState::Covered => "covered",
            CellState::Planned => "planned",
            CellState::None => "none",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Column {
    pub id: String,
    pub title: String,
    pub status: Status,
}

#[derive(Debug, Clone)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub status: Status,
    pub cells: Vec<CellState>,
}

#[derive(Debug, Clone)]
pub struct Matrix {
    pub relation: String,
    pub from: Kind,
    pub to: Kind,
    pub columns: Vec<Column>,
    pub rows: Vec<Row>,
}

impl Matrix {
    pub fn cell_count(&self, state: CellState) -> usize {
        self.rows
            .iter()
            .flat_map(|r| r.cells.iter())
            .filter(|c| **c == state)
            .count()
    }

    pub fn row_state(&self, row: &Row) -> CellState {
        if row.cells.contains(&CellState::Verified) {
            CellState::Verified
        } else if row.cells.contains(&CellState::Covered) {
            CellState::Covered
        } else if row.cells.contains(&CellState::Planned) {
            CellState::Planned
        } else {
            CellState::None
        }
    }

    pub fn to_csv(&self) -> String {
        let mut out = String::new();
        out.push_str("id,title,status");
        for col in &self.columns {
            out.push(',');
            out.push_str(&csv_field(&col.id));
        }
        out.push('\n');
        for row in &self.rows {
            out.push_str(&csv_field(&row.id));
            out.push(',');
            out.push_str(&csv_field(&row.title));
            out.push(',');
            out.push_str(row.status.as_str());
            for cell in &row.cells {
                out.push(',');
                out.push_str(cell.as_str());
            }
            out.push('\n');
        }
        out
    }
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

pub fn build(p: &Project, from: Kind, to: Kind) -> Result<Matrix> {
    let relation = p
        .config
        .preferred_rel(from, to)
        .map(|s| s.to_string())
        .unwrap_or_else(|| "link".to_string());

    let mut columns: Vec<Column> = p
        .by_kind(to)
        .into_iter()
        .filter(|i| i.status != Status::Obsolete)
        .map(|i| Column {
            id: i.id.clone(),
            title: i.title.clone(),
            status: i.status,
        })
        .collect();
    columns.sort_by(|a, b| a.id.cmp(&b.id));

    if columns.is_empty() {
        bail!(
            "no {} in the repository — nothing to trace against",
            to.label().to_lowercase()
        );
    }

    let forward = p.config.rels_between(from, to);
    let backward = p.config.rels_between(to, from);

    let mut rows: Vec<Row> = Vec::new();
    let mut sources: Vec<&WorkItem> = p
        .by_kind(from)
        .into_iter()
        .filter(|i| i.status != Status::Obsolete)
        .collect();
    sources.sort_by(|a, b| a.id.cmp(&b.id));

    for source in sources {
        let mut cells = Vec::with_capacity(columns.len());
        for column in &columns {
            let linked_directly = forward.iter().any(|rel| source.has_link(rel, &column.id));
            let linked_reverse = backward.iter().any(|rel| {
                p.items
                    .get(&column.id)
                    .map(|c| c.has_link(rel, &source.id))
                    .unwrap_or(false)
            });
            let state = if linked_directly || linked_reverse {
                match column.status {
                    Status::Verified => CellState::Verified,
                    Status::Approved | Status::Implemented => CellState::Covered,
                    Status::Obsolete => CellState::None,
                    _ => CellState::Planned,
                }
            } else {
                CellState::None
            };
            cells.push(state);
        }
        rows.push(Row {
            id: source.id.clone(),
            title: source.title.clone(),
            status: source.status,
            cells,
        });
    }

    Ok(Matrix {
        relation,
        from,
        to,
        columns,
        rows,
    })
}
