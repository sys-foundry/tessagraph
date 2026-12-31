//! Accounts, roles, sessions and audit journal of the web server.
//!
//! These data belong to the server, not to a project: they live in one SQLite
//! file outside every repository. Nothing here knows about HTTP requests; the
//! server decides which route needs which [`Role`].
//!
//! Hashes are SHA-384 and passwords go through PBKDF2-HMAC-SHA-512, in line with
//! the CNSA 2.0 suite. What an identity provider signs is its own choice: see
//! [`oidc`].
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects
    )
)]

pub mod journal;
pub mod oidc;
mod password;
mod secret;
mod store;

pub use store::{Accounts, ApiToken, Grant, Invitation, Session, SubjectKind, User};

use serde::{Deserialize, Serialize};

/// What someone may do in one project. Each role includes the previous ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Read, search and export.
    Reader,
    /// Comment, and change objects and documents.
    Author,
    /// Approve or reject, and create baselines.
    Reviewer,
    /// Change the process, the types, the templates and the roles.
    Admin,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Reader => "reader",
            Role::Author => "author",
            Role::Reviewer => "reviewer",
            Role::Admin => "admin",
        }
    }
}

impl std::fmt::Display for Role {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for Role {
    type Err = Refused;

    fn from_str(s: &str) -> Result<Role, Refused> {
        match s.trim().to_ascii_lowercase().as_str() {
            "reader" => Ok(Role::Reader),
            "author" => Ok(Role::Author),
            "reviewer" => Ok(Role::Reviewer),
            "admin" => Ok(Role::Admin),
            _ => Err(Refused("unknown role: use reader, author, reviewer or admin")),
        }
    }
}

/// A request that breaks a rule. The text is meant for the person who made it;
/// every other error is a fault of the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refused(pub &'static str);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Refused {}

/// Who makes a request, once proven.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub user: User,
    /// Groups given by the identity provider at sign-in.
    pub groups: Vec<String>,
    /// Set when the request carries an API token: it opens one project, up to
    /// one role, and never the administration.
    pub limit: Option<(String, Role)>,
}

impl Identity {
    pub fn login(&self) -> &str {
        &self.user.login
    }

    pub fn is_server_admin(&self) -> bool {
        self.user.server_admin && self.limit.is_none()
    }
}
