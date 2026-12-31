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
        .rels_between(from, to)
        .first()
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

    let forward = p.rels_between(from, to);
    let backward = p.rels_between(to, from);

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::default_config;
    use crate::model::{Kind, Status, WorkItem};
    use crate::store::Project;
    use std::collections::BTreeMap;

    /// In-memory project: the matrix never touches disk, no real
    /// directory is needed.
    fn projet(items: Vec<WorkItem>) -> Project {
        let mut map = BTreeMap::new();
        for item in items {
            map.insert(item.id.clone(), item);
        }
        Project {
            schema: crate::schema::Schema::default(),
            root: std::env::temp_dir().join("tsg-matrix-tests"),
            config: default_config("Test", "TST"),
            items: map.into_iter().collect(),
        }
    }

    #[test]
    fn etat_de_cellule_affiche_son_nom() {
        assert_eq!(CellState::Verified.as_str(), "verified");
        assert_eq!(CellState::Covered.as_str(), "covered");
        assert_eq!(CellState::Planned.as_str(), "planned");
        assert_eq!(CellState::None.as_str(), "none");
    }

    #[test]
    fn row_state_priorise_verified_puis_covered_puis_planned() {
        let m = Matrix {
            relation: "verified_by".into(),
            from: Kind::Requirement(),
            to: Kind::Testcase(),
            columns: Vec::new(),
            rows: Vec::new(),
        };
        let mut row = Row {
            id: "REQ-1".into(),
            title: "t".into(),
            status: Status::Draft,
            cells: vec![CellState::None],
        };
        assert_eq!(m.row_state(&row), CellState::None);
        row.cells = vec![CellState::None, CellState::Planned];
        assert_eq!(m.row_state(&row), CellState::Planned);
        row.cells = vec![CellState::Planned, CellState::Covered];
        assert_eq!(m.row_state(&row), CellState::Covered);
        row.cells = vec![CellState::Covered, CellState::Verified];
        assert_eq!(m.row_state(&row), CellState::Verified);
    }

    #[test]
    fn cell_count_compte_par_etat() {
        let m = Matrix {
            relation: "r".into(),
            from: Kind::Requirement(),
            to: Kind::Testcase(),
            columns: Vec::new(),
            rows: vec![Row {
                id: "R1".into(),
                title: "t".into(),
                status: Status::Draft,
                cells: vec![CellState::Verified, CellState::None, CellState::Verified],
            }],
        };
        assert_eq!(m.cell_count(CellState::Verified), 2);
        assert_eq!(m.cell_count(CellState::None), 1);
        assert_eq!(m.cell_count(CellState::Planned), 0);
    }

    #[test]
    fn to_csv_quotte_les_champs_ambigus() {
        let m = Matrix {
            relation: "verified_by".into(),
            from: Kind::Requirement(),
            to: Kind::Testcase(),
            columns: vec![Column {
                id: "TC,1".into(),
                title: "title".into(),
                status: Status::Draft,
            }],
            rows: vec![Row {
                id: "R\"1".into(),
                title: "sur\ndeux lignes".into(),
                status: Status::Draft,
                cells: vec![CellState::Verified],
            }],
        };
        let csv = m.to_csv();
        assert!(csv.starts_with("id,title,status,\"TC,1\"\n"));
        assert!(csv.contains("\"R\"\"1\",\"sur\ndeux lignes\",draft,verified\n"));
    }

    #[test]
    fn build_refuse_quand_la_cible_est_absente() {
        let p = projet(vec![]);
        assert!(build(&p, Kind::Requirement(), Kind::Testcase()).is_err());
    }

    #[test]
    fn build_compte_les_liens_directs_et_inverses() {
        // direct sense: the requirement carries `verified_by` toward the verified test
        let mut req = WorkItem::new("REQ-0001", Kind::Requirement(), "Braking");
        req.add_link("verified_by", "TC-0001");
        let mut tc = WorkItem::new("TC-0001", Kind::Testcase(), "Test braking");
        tc.status = Status::Verified;
        tc.attrs.insert("method".into(), "hil".into());
        let p = projet(vec![req, tc]);
        let m = build(&p, Kind::Requirement(), Kind::Testcase()).unwrap();
        assert_eq!(m.relation, "verified_by");
        assert_eq!(m.columns.len(), 1);
        assert_eq!(m.rows.len(), 1);
        assert_eq!(m.rows[0].cells, vec![CellState::Verified]);

        // reverse sense: the test carries `covers` toward the requirement; the cell
        // then follows the column's state (here approved → covered).
        let req2 = WorkItem::new("REQ-0002", Kind::Requirement(), "Direction");
        let mut tc2 = WorkItem::new("TC-0002", Kind::Testcase(), "Test direction");
        tc2.status = Status::Approved;
        tc2.attrs.insert("method".into(), "hil".into());
        tc2.add_link("covers", "REQ-0002");
        let p2 = projet(vec![req2, tc2]);
        let m2 = build(&p2, Kind::Requirement(), Kind::Testcase()).unwrap();
        assert_eq!(m2.relation, "verified_by");
        assert_eq!(m2.rows[0].cells, vec![CellState::Covered]);
    }
}
