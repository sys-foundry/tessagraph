//! State of the links of one object, and its acceptance: the reader of a changed
//! target says that the link still holds.

use anyhow::{bail, Context as _, Result};
use serde_json::json;
use std::sync::Arc;
use tessagraph_core::model::Accepted;
use tessagraph_core::suspect::{self, LinkState};
use tessagraph_dto::{AcceptLinkDto, LinkStateDto, LinkStatesDto};

use crate::state::{project_to_write, settle};
use crate::{cached_project, App, ACTOR_DEFAULT};
use tessagraph_core::store::Project;

/// `GET /api/links/state?id=`
pub(crate) fn states(app: &App, id: &str) -> Result<String> {
    let project = cached_project(app)?;
    let item = project.get(id)?;
    let rows = item
        .links
        .iter()
        .map(|l| {
            let now = project.items.get(&l.to).map(Accepted::of);
            LinkStateDto {
                rel: l.rel.clone(),
                to: l.to.clone(),
                state: suspect::link_state(&project, l).as_str().into(),
                accepted_revision: l.accepted.map(|a| a.revision),
                current: now.map(|a| a.to_string()),
            }
        })
        .collect();
    Ok(serde_json::to_string(&LinkStatesDto {
        id: id.to_string(),
        rows,
    })?)
}

/// The project, with these items as their files are now. On a large project the
/// served state can be a minute late, and a decision is about what is written.
pub(crate) fn project_with(app: &App, ids: &[&str]) -> Result<Arc<Project>> {
    let project = project_to_write(app)?;
    let known = ids.iter().filter_map(|id| project.items.get(*id));
    let files: Vec<_> = known.filter_map(|item| item.file.clone()).collect();
    settle(app, &files)?;
    cached_project(app)
}

/// `POST /api/links/accept`. The caller holds the write lock.
pub(crate) fn accept(app: &App, body: &str) -> Result<String> {
    let req: AcceptLinkDto = serde_json::from_str(body).context("invalid acceptance")?;
    let project = project_with(app, &[&req.item, &req.to])?;
    let before = project.get(&req.item)?;
    if before.table {
        bail!(
            "`{}` is declared in tables/: a table has no place for the accepted content",
            req.item
        );
    }
    let link = before
        .links
        .iter()
        .find(|l| l.is(&req.rel, &req.to))
        .with_context(|| format!("`{}` has no link {} to `{}`", req.item, req.rel, req.to))?;
    let state = suspect::link_state(&project, link);
    if matches!(state, LinkState::Missing | LinkState::Obsolete) {
        bail!("`{}` is {}: there is nothing to accept", req.to, state.as_str());
    }
    // What the person has read, and not what somebody wrote since.
    let seen: Accepted = req.seen.parse()?;
    if seen.digest != project.get(&req.to)?.content_digest() {
        bail!(
            "`{}` has changed since you read it: read it again before you accept it",
            req.to
        );
    }

    let mut item = before.clone();
    let mut revision = item.revision;
    if suspect::accept(&project, &mut item, |l| l.is(&req.rel, &req.to)) > 0 {
        item.revision += 1;
        revision = item.revision;
        project.save(&item)?;
        let path = project.item_path(&item.id);
        settle(app, &[path])?;
        let actor = if req.actor.is_empty() {
            ACTOR_DEFAULT
        } else {
            &req.actor
        };
        app.index
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .record_change(before, &item, actor)?;
        app.hub.publish(
            json!({"type": "edit", "id": item.id, "actor": actor, "revision": revision, "fields": ["links"]})
                .to_string(),
        );
    }
    Ok(json!({"ok": true, "id": req.item, "revision": revision}).to_string())
}
