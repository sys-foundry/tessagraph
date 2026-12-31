//! `tessagraph account`: accounts, roles and journal from the machine of the
//! server, and the options of `serve` about them.

use anyhow::{bail, Context as _, Result};
use clap::{Args, Subcommand};
use std::net::IpAddr;
use std::path::{Path, PathBuf};

use tessagraph_auth::journal::{self, Filter};
use tessagraph_auth::oidc::{Provider, Settings};
use tessagraph_auth::{Accounts, Invitation, Role, SubjectKind};
use tessagraph_server::{open_accounts, Access, Listen};

/// Author of these changes in the journal. No login can hold a parenthesis.
const BY: &str = "(command line)";

#[derive(Args)]
pub struct AccessArgs {
    /// Ask people to sign in. This file holds the accounts, the roles and the
    /// journal: `tessagraph account` creates it. Keep it outside the projects
    #[arg(long, value_name = "FILE", conflicts_with = "no_auth")]
    accounts: Option<PathBuf>,
    /// Let anyone who reaches the server read and edit the projects. Only
    /// behind a proxy that authenticates every user
    #[arg(long)]
    no_auth: bool,
    /// Identity provider (OpenID Connect), exactly as it names itself: Kanidm
    /// uses `https://idm.example.org/oauth2/openid/tessagraph`
    #[arg(long, value_name = "URL", requires_all = ["accounts", "oidc_client_id", "oidc_client_secret_file"])]
    oidc_issuer: Option<String>,
    /// Name of this server at the identity provider
    #[arg(long, value_name = "ID", requires = "oidc_issuer")]
    oidc_client_id: Option<String>,
    /// File that holds the secret given by the identity provider
    #[arg(long, value_name = "FILE", requires = "oidc_issuer")]
    oidc_client_secret_file: Option<PathBuf>,
    /// Asked on top of `openid` and `profile`. Repeatable
    #[arg(long = "oidc-scope", value_name = "SCOPE", requires = "oidc_issuer")]
    oidc_scopes: Vec<String>,
    /// Where the identity provider lists the groups of a person
    #[arg(
        long,
        value_name = "CLAIM",
        default_value = "groups",
        requires = "oidc_issuer"
    )]
    oidc_groups_claim: String,
}

impl AccessArgs {
    pub fn listen(self, host: IpAddr, port: u16, allowed_hosts: Vec<String>) -> Result<Listen> {
        let origin = allowed_hosts
            .first()
            .cloned()
            .unwrap_or_else(|| format!("http://localhost:{port}"));
        let secure = origin.starts_with("https://");
        let access = match &self.accounts {
            None => None,
            Some(file) => {
                // A mistyped name must not start an empty server.
                if !file.is_file() {
                    bail!(
                        "no accounts file {0}: create it with the first administrator, \
                         `tessagraph account --accounts {0} add <LOGIN> --admin`",
                        file.display()
                    );
                }
                if !host.is_loopback() && !secure {
                    eprintln!(
                        "warning: passwords travel in clear. Put the server behind an HTTPS proxy \
                         and give its address with --allow-host"
                    );
                }
                Some(Access {
                    accounts: open_accounts(file)?,
                    provider: self.provider(&origin)?,
                    secure,
                })
            }
        };
        Ok(Listen {
            host,
            port,
            allowed_hosts,
            access,
            open: self.no_auth,
        })
    }

    fn provider(&self, origin: &str) -> Result<Option<Provider>> {
        let (Some(issuer), Some(client_id), Some(secret)) = (
            &self.oidc_issuer,
            &self.oidc_client_id,
            &self.oidc_client_secret_file,
        ) else {
            return Ok(None);
        };
        let client_secret =
            std::fs::read_to_string(secret).with_context(|| format!("cannot read {}", secret.display()))?;
        let redirect_uri = format!("{origin}/api/auth/oidc/callback");
        println!("identity provider: {issuer} (redirect URI: {redirect_uri})");
        Provider::new(Settings {
            issuer: issuer.clone(),
            client_id: client_id.clone(),
            client_secret: client_secret.trim().to_string(),
            redirect_uri,
            scopes: self.oidc_scopes.clone(),
            groups_claim: self.oidc_groups_claim.clone(),
        })
        .map(Some)
    }
}

#[derive(Subcommand)]
pub enum AccountCmd {
    /// Create an account, and print the link where its owner chooses a password
    Add {
        login: String,
        /// Name shown in the interface
        #[arg(long, default_value = "")]
        name: String,
        /// May manage the accounts, the projects and the journal
        #[arg(long)]
        admin: bool,
        #[command(flatten)]
        address: Address,
    },
    /// List the accounts
    List,
    /// Print a new link to choose a password: the old password still works
    /// until then
    Invite {
        login: String,
        #[command(flatten)]
        address: Address,
    },
    /// Block an account and close its sessions
    Disable { login: String },
    /// Let a blocked account in again
    Enable { login: String },
    /// Make someone a server administrator
    Admin {
        login: String,
        /// Take it back instead
        #[arg(long)]
        remove: bool,
    },
    /// Give a role in a project to a person or a group
    Grant {
        /// Login, or name of a group of the identity provider with `--group`
        subject: String,
        /// Folder name of the project
        project: String,
        /// reader, author, reviewer or admin
        role: Role,
        #[arg(long)]
        group: bool,
    },
    /// Take a role back
    Revoke {
        subject: String,
        project: String,
        #[arg(long)]
        group: bool,
    },
    /// List the roles given in a project
    Roles { project: String },
    /// Print the journal, latest first
    Journal {
        /// Write it all as CSV
        #[arg(long)]
        csv: bool,
        /// Check that no entry was changed or removed
        #[arg(long, conflicts_with = "csv")]
        verify: bool,
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },
}

#[derive(Args)]
pub struct Address {
    /// Address of the server, for the link
    #[arg(long, value_name = "URL", default_value = "http://localhost:7801")]
    url: String,
}

impl Address {
    fn print(&self, invitation: &Invitation) {
        println!(
            "Give this link to `{}`. It works once, for 72 hours:\n{}/#invite={}",
            invitation.login,
            self.url.trim_end_matches('/'),
            invitation.secret
        );
    }
}

fn kind(group: bool) -> SubjectKind {
    if group {
        SubjectKind::Group
    } else {
        SubjectKind::User
    }
}

pub fn run(file: &Path, cmd: AccountCmd) -> Result<()> {
    let creates = matches!(cmd, AccountCmd::Add { .. });
    if !creates && !file.is_file() {
        bail!("no accounts file {}", file.display());
    }
    let accounts: Accounts = open_accounts(file)?;
    match cmd {
        AccountCmd::Add {
            login,
            name,
            admin,
            address,
        } => address.print(&accounts.add_user(BY, &login, &name, admin)?),
        AccountCmd::Invite { login, address } => address.print(&accounts.invite(BY, &login)?),
        AccountCmd::List => {
            for user in accounts.users()? {
                let mut notes = Vec::new();
                for (is, note) in [
                    (user.server_admin, "administrator"),
                    (user.external, "identity provider"),
                    (user.invited, "invited"),
                    (!user.active, "blocked"),
                ] {
                    if is {
                        notes.push(note);
                    }
                }
                println!("{}\t{}\t{}", user.login, user.name, notes.join(", "));
            }
        }
        AccountCmd::Disable { login } => accounts.set_active(BY, &login, false)?,
        AccountCmd::Enable { login } => accounts.set_active(BY, &login, true)?,
        AccountCmd::Admin { login, remove } => accounts.set_server_admin(BY, &login, !remove)?,
        AccountCmd::Grant {
            subject,
            project,
            role,
            group,
        } => accounts.set_role(BY, kind(group), &subject, &project, Some(role))?,
        AccountCmd::Revoke {
            subject,
            project,
            group,
        } => accounts.set_role(BY, kind(group), &subject, &project, None)?,
        AccountCmd::Roles { project } => {
            for grant in accounts.grants(&project)? {
                let group = if grant.kind == SubjectKind::Group {
                    " (group)"
                } else {
                    ""
                };
                println!("{}{group}\t{}", grant.subject, grant.role);
            }
        }
        AccountCmd::Journal { verify: true, .. } => {
            let result = accounts.verify_journal()?;
            if let Some(seq) = result.broken_at {
                bail!("the journal was altered: entry {seq} does not follow from the ones before");
            }
            println!(
                "{} entries, unbroken. Last fingerprint (keep it elsewhere to detect a shortened journal):\n{}",
                result.entries, result.last_hash
            );
        }
        AccountCmd::Journal { csv, limit, .. } => {
            let entries = accounts.journal(&Filter {
                limit: if csv { usize::MAX } else { limit },
                ..Filter::default()
            })?;
            print!("{}", journal::to_csv(&entries));
        }
    }
    Ok(())
}
