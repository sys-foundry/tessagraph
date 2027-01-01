#![forbid(unsafe_code)]
// v0.1.2 — ANSSI hardening: unwrap/expect/panic DENY in production,
// allowed in tests only; indexing/casts are tolerated below at crate
// level (a duplicate attribute would fail clippy::duplicated_attributes).
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
// Remaining accepted debt (outside the 0.1.2 scope): silent arithmetic
// and CLI plumbing (casts bounded by construction) — localised exception.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]
mod account;
mod mcp;
mod spell;
use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use ac::{baseline, matrix, model::Kind, store::Project, validate, Status};
use tessagraph_core as ac;
use tessagraph_index::{Index, Query as IQuery};

#[derive(Parser)]
#[command(
    name = "tessagraph",
    version,
    about = "Text-first ALM: requirements, traceability and Typst documents in a git/jj repository",
    long_about = None
)]
struct Cli {
    /// Project root (defaults to the current directory)
    #[arg(long, global = true, default_value = ".", value_name = "DIR")]
    root: PathBuf,

    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum AcrCmd {
    /// Report undeclared acronyms, unused declarations and invalid short forms.
    Check {
        /// Print the findings as JSON (for CI tooling).
        #[arg(long)]
        json: bool,
    },
    /// List the declared acronyms with their expansion.
    List,
}

#[derive(Subcommand)]
enum LinksCmd {
    /// Check pair, cardinality and obligation rules of every relation
    Check,
    /// Accept what the targets of an object say now: it is no longer suspect
    Accept {
        /// Object that holds the links
        #[arg(required_unless_present = "missing")]
        from: Option<String>,
        /// Only the links to this object
        to: Option<String>,
        /// Only the links that have no accepted content yet, in the whole
        /// project unless an object is given
        #[arg(long)]
        missing: bool,
    },
}

#[derive(Subcommand)]
enum TestrunCmd {
    /// Record the execution of one test case
    Record {
        /// Test case id (e.g. TC-0003)
        case: String,
        /// passed | failed | blocked | skipped
        #[arg(long, default_value = "passed")]
        verdict: String,
        #[arg(long, default_value = "")]
        build: String,
        #[arg(long, default_value = "")]
        executor: String,
        #[arg(long, default_value = "")]
        notes: String,
        #[arg(long, default_value = "")]
        at: String,
        /// Value recorded per step, repeatable: -r "2=38 ms|OK" (|OK / |KO = pass/fail)
        #[arg(short = 'r', long = "result", value_name = "N=VALUE[|OK|KO]")]
        results: Vec<String>,
    },
    /// List recorded runs
    List {
        #[arg(long)]
        case: Option<String>,
    },
}

#[derive(Subcommand)]
enum Cmd {
    /// Report the words of item bodies that are in no dictionary. A project
    /// adds its own words, one per line, in `.tessagraph/spell.dic`
    Spell,
    /// MCP server over stdio (experimental, no tool exposed yet)
    Mcp {
        /// Directory the automation may read (required)
        #[arg(long, value_name = "DIR")]
        automation_read_root: Option<String>,
        /// Directory the automation may write (required)
        #[arg(long, value_name = "DIR")]
        automation_write_root: Option<String>,
    },
    /// Create a new Tessagraph repository
    Init {
        /// Project name
        name: Option<String>,
        /// Short project key used in ids and file names (default: derived from the name)
        #[arg(long)]
        key: Option<String>,
    },
    /// Create a work item
    New {
        /// requirement | arch | testcase | risk | defect | change | sop | acronym,
        /// or a type of the project
        kind: String,
        /// Title
        title: String,
        #[arg(long, default_value = "")]
        doc: String,
        #[arg(long, default_value = "")]
        section: String,
        #[arg(long, default_value = "")]
        owner: String,
        /// Context trigram for the identifier (default: the document's `context` attribute)
        #[arg(long, default_value = "")]
        context: String,
        /// Attribute, repeatable: -a priority=must
        #[arg(short = 'a', long = "attr", value_name = "KEY=VALUE")]
        attrs: Vec<String>,
    },
    /// List work items
    List {
        #[arg(long)]
        kind: Option<String>,
        #[arg(long)]
        status: Option<String>,
        #[arg(long)]
        doc: Option<String>,
    },
    /// Show one item with its body and traceability
    Show { id: String },
    /// Add a traceability link
    Link { from: String, rel: String, to: String },
    /// Remove a traceability link
    Unlink { from: String, rel: String, to: String },
    /// Record or list test runs (Polarion-style execution records)
    Testrun {
        #[command(subcommand)]
        action: TestrunCmd,
    },
    /// Acronyms as repository objects: audit usage and duplicates
    Acr {
        #[command(subcommand)]
        cmd: AcrCmd,
    },
    /// Link metamodel: check declared relations against the data
    Links {
        #[command(subcommand)]
        action: LinksCmd,
    },
    /// List suspect artefacts (failed evidence, broken links, changed targets)
    Suspects {
        #[arg(long)]
        json: bool,
    },
    /// Move an item through the workflow
    #[command(name = "status")]
    SetStatus { id: String, status: String },
    /// Run the quality rules (exit code 1 on errors)
    Check {
        /// Also fail on warnings
        #[arg(long)]
        strict: bool,
    },
    /// Print the traceability matrix
    Matrix {
        #[arg(long, default_value = "requirement")]
        from: String,
        #[arg(long, default_value = "testcase")]
        to: String,
        /// table | csv
        #[arg(long, default_value = "table")]
        format: String,
    },
    /// Render a document (or all of them) to PDF with Typst
    Render {
        /// Document id, e.g. SRS
        doc: Option<String>,
        /// Render every document declared in the config
        #[arg(long)]
        all: bool,
        /// Output directory
        #[arg(short, long, default_value = "out")]
        out: PathBuf,
        /// Reinstall the bundled Typst templates
        #[arg(long)]
        repair_templates: bool,
        /// Render an uncontrolled draft: watermarked, `-draft` suffix,
        /// stamped with the moment it was taken (publication review only)
        #[arg(long)]
        draft: bool,
    },
    /// Redline PDF: compare two states of a document (baselines or jj/git revisions)
    RenderRedline {
        /// Document id, e.g. SRS
        doc: String,
        /// State A: baseline name, VCS revision, or `worktree`
        #[arg(long)]
        from: String,
        /// State B: baseline name, VCS revision, or `worktree`
        #[arg(long)]
        to: String,
        /// Output PDF path
        #[arg(short, long)]
        out: PathBuf,
    },
    /// Traceability/architecture diagram as ISO 7200 folios (SVG + PDF)
    RenderDiagram {
        /// Document id, e.g. SRS
        doc: String,
        /// Output PDF path
        #[arg(short, long)]
        out: PathBuf,
        /// Directory for the per-folio SVGs (default: alongside the PDF)
        #[arg(long)]
        svg_dir: Option<PathBuf>,
        /// Paper format: a3 | a4 (default a3)
        #[arg(long, default_value = "a3")]
        format: String,
    },
    /// Baselines: freeze a snapshot, verify it, restore it
    Baseline {
        #[command(subcommand)]
        cmd: BaselineCmd,
    },
    /// Documents (LiveDoc): structure, blocks, release
    Doc {
        #[command(subcommand)]
        cmd: DocCmd,
    },
    /// Collections: named sets of artefacts across documents
    Collection {
        #[command(subcommand)]
        cmd: CollectionCmd,
    },
    /// Release gate: rules + coverage + drift against a baseline
    Gate {
        /// Baseline to compare against
        #[arg(long)]
        baseline: Option<String>,
    },
    /// Repository statistics
    Stats,
    /// Maintain the SQLite index (required above ~10^4 artefacts)
    Index {
        #[command(subcommand)]
        cmd: IndexCmd,
    },
    /// Query the index (fast at any scale)
    Query {
        #[arg(long)]
        kind: Option<String>,
        #[arg(long)]
        status: Option<String>,
        #[arg(long)]
        text: Option<String>,
        #[arg(long, default_value = "id")]
        sort: String,
        #[arg(long)]
        desc: bool,
        #[arg(long, default_value_t = 50)]
        limit: usize,
        /// Raw SQL against the index (read-only convenience for analysts)
        #[arg(long)]
        sql: Option<String>,
    },
    /// Synchronise the derived index into PostgreSQL
    PgSync {
        #[arg(long)]
        url: String,
    },
    /// Query PostgreSQL (same surface as the SQLite index)
    PgQuery {
        #[arg(long)]
        url: String,
        #[arg(long)]
        kind: Option<String>,
        #[arg(long)]
        text: Option<String>,
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// Demonstrate governance on PostgreSQL: comment, approval, immutable audit
    PgGovern {
        #[arg(long)]
        url: String,
        #[arg(long, default_value = "REQ-0001")]
        item: String,
    },
    /// Generate a synthetic repository and measure the tool at scale
    Bench {
        /// Number of artefacts to generate
        #[arg(long, default_value_t = 1_000_000)]
        items: usize,
        /// Directory to generate into (created if missing)
        #[arg(long, default_value = "/tmp/tessagraph-bench")]
        dir: PathBuf,
        /// Reuse an existing corpus instead of regenerating
        #[arg(long)]
        reuse: bool,
    },
    /// Project-global identifiers (PR-0001) and the document ids built from them
    Pid {
        #[command(subcommand)]
        cmd: PidCmd,
    },
    /// Signed review dossier: freeze the approval queue as a hashed PDF
    Review {
        /// Output PDF
        #[arg(short, long, default_value = "out/dossier-review.pdf")]
        out: PathBuf,
        /// Who signs the dossier
        #[arg(long, default_value = "")]
        signer: String,
        /// Role of the signer (e.g. "Quality manager")
        #[arg(long, default_value = "")]
        role: String,
        /// Do not render: recompute the digest and compare it with this one
        #[arg(long)]
        verify: Option<String>,
        /// Also check the keyed seal printed on the dossier
        #[arg(long)]
        seal: Option<String>,
        /// Create the project signing key if missing and print its fingerprint
        #[arg(long)]
        init_key: bool,
    },
    /// Local editing server: Document view + Table view
    Serve {
        #[arg(long, default_value_t = 7801)]
        port: u16,
        /// Address to listen on. Another one than this computer needs
        /// `--accounts`, or `--no-auth`
        #[arg(long, default_value = "127.0.0.1")]
        host: std::net::IpAddr,
        /// Public address of the server, behind its proxy, on top of `localhost`
        /// and plain addresses: `alm.example.org` stands for
        /// `https://alm.example.org`. Give the scheme or the port when they
        /// differ. Repeatable.
        #[arg(long = "allow-host", value_name = "NAME", value_parser = tessagraph_server::public_origin)]
        allowed_hosts: Vec<String>,
        /// Serve every project found in this directory, instead of `--root`
        #[arg(long)]
        projects_dir: Option<PathBuf>,
        #[command(flatten)]
        access: account::AccessArgs,
    },
    /// Manage the accounts, roles and journal of a server
    Account {
        /// The accounts file given to `serve --accounts`
        #[arg(long, value_name = "FILE")]
        accounts: PathBuf,
        #[command(subcommand)]
        cmd: account::AccountCmd,
    },
    /// Export a document as Excel (.xlsx) — one sheet, frozen header
    ExportXlsx {
        /// Document id (e.g. SRS)
        doc: String,
        /// Output .xlsx file
        #[arg(short, long, default_value = "out/export.xlsx")]
        out: PathBuf,
    },
    /// Import an .xlsx file (first sheet) into a tables/ CSV of the
    /// project. Required columns: `id`, `title`. Nothing changes if it is refused
    ImportXlsx {
        /// Input .xlsx file
        input: PathBuf,
        /// Output CSV under tables/
        #[arg(long)]
        out: PathBuf,
    },
    /// Export the UI as one self-contained HTML file (review / archiving)
    Ui {
        /// Document to embed
        #[arg(long)]
        doc: Option<String>,
        #[arg(long, default_value = "ui.html")]
        out: PathBuf,
    },
}

#[derive(Subcommand)]
enum PidCmd {
    /// Give a project id to every artefact that has none (writes front matter)
    Migrate,
    /// List artefacts with their project id and document id
    List {
        #[arg(long, default_value_t = 40)]
        limit: usize,
    },
}

#[derive(Subcommand)]
enum IndexCmd {
    /// Insert or refresh changed files
    Sync,
    /// Drop and rebuild from the tree
    Rebuild,
    /// Index health
    Status,
}

#[derive(Subcommand)]
enum BaselineCmd {
    /// Freeze the current tree under a name
    Create {
        name: String,
        /// repo | doc | collection
        #[arg(long, default_value = "repo")]
        scope: String,
        /// Scope the baseline to one document
        #[arg(long)]
        doc: Option<String>,
        /// Scope the baseline to one collection
        #[arg(long)]
        collection: Option<String>,
    },
    List,
    /// Show a baseline's scope, VCS revision and contents
    Show {
        name: String,
    },
    /// Show changes since a baseline
    Diff {
        name: String,
    },
    /// Check the tree still matches the baseline byte for byte
    Verify {
        name: String,
    },
    /// Restore the frozen artefacts from the recorded VCS revision
    Restore {
        name: String,
        #[arg(long)]
        force: bool,
    },
}

#[derive(Subcommand)]
enum DocCmd {
    /// List documents
    List,
    /// Show a document's structure
    Show { id: String },
    /// Build the structure from the artefacts already routed to this document
    Import { id: String },
    /// Add an artefact as a block
    Add {
        id: String,
        item: String,
        #[arg(long)]
        section: String,
    },
    /// Move a block to another section
    Move {
        id: String,
        item: String,
        #[arg(long)]
        section: String,
        #[arg(long)]
        position: Option<usize>,
    },
    /// Remove a block (the artefact stays in the repository)
    Remove { id: String, item: String },
    /// Freeze the document against a baseline
    Release {
        id: String,
        #[arg(long)]
        baseline: String,
    },
}

#[derive(Subcommand)]
enum CollectionCmd {
    List,
    Show {
        id: String,
    },
    /// Create an explicit collection
    New {
        id: String,
        title: String,
        #[arg(long, value_delimiter = ',')]
        ids: Vec<String>,
    },
    /// Create a collection from a saved query
    Query {
        id: String,
        title: String,
        #[arg(long)]
        kind: Option<String>,
        #[arg(long)]
        status: Option<String>,
        #[arg(long)]
        doc: Option<String>,
        #[arg(long)]
        attr: Option<String>,
        #[arg(long)]
        value: Option<String>,
    },
    /// Freeze a collection against a baseline
    Release {
        id: String,
        #[arg(long)]
        baseline: String,
    },
    /// Resolve the members
    Members {
        id: String,
    },
}

fn main() {
    let cli = Cli::parse();
    if let Err(err) = run(cli) {
        eprintln!("\x1b[31merror\x1b[0m {err:#}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<()> {
    match cli.cmd {
        Cmd::Spell => {
            let n = spell::run(&cli.root, &mut std::io::stdout().lock(), 20)?;
            println!("\n{n} unknown word(s)");
            Ok(())
        }
        Cmd::Mcp {
            automation_read_root,
            automation_write_root,
        } => {
            // Rule 18 (AGENTS.md): an explicit refusal without both roots.
            match mcp::refuse_without_roots(automation_read_root.as_deref(), automation_write_root.as_deref())
            {
                Ok((read, write)) => {
                    eprintln!("mcp: automation roots read={read} write={write}");
                    mcp::run(std::io::stdin().lock(), std::io::stdout().lock())?;
                    Ok(())
                }
                Err(message) => {
                    eprintln!("{message}");
                    std::process::exit(2);
                }
            }
        }
        Cmd::Acr { cmd } => {
            let p = Project::load(&cli.root)?;
            match cmd {
                AcrCmd::Check { json } => {
                    let findings = ac::acronym::audit(&p);
                    let errors = findings
                        .iter()
                        .filter(|f| f.severity == ac::validate::Severity::Error)
                        .count();
                    if json {
                        let rows: Vec<_> = findings
                            .iter()
                            .map(|f| {
                                serde_json::json!({
                                    "code": f.code,
                                    "severity": f.severity.to_string(),
                                    "item": f.item,
                                    "message": f.message,
                                })
                            })
                            .collect();
                        println!("{}", serde_json::json!({"findings": rows, "errors": errors}));
                    } else if findings.is_empty() {
                        println!("acronyms: no findings");
                    } else {
                        for f in &findings {
                            println!("{:<3} {:<9} {:<11} {}", f.severity, f.code, f.item, f.message);
                        }
                        println!("\n{} finding(s), of which {} error(s)", findings.len(), errors);
                    }
                    if errors > 0 {
                        std::process::exit(1);
                    }
                }
                AcrCmd::List => {
                    let regs = ac::acronym::registry(&p);
                    if regs.is_empty() {
                        println!("no acronym declared");
                    } else {
                        println!("{:<11} {:<8} MEANING", "ID", "ACRONYM");
                        for a in &regs {
                            println!("{:<11} {:<8} {}", a.id, a.short, ac::model::truncate(&a.long, 70));
                        }
                        println!("\n{} acronym(s)", regs.len());
                    }
                }
            }
            Ok(())
        }
        Cmd::Links { action } => cmd_links(&cli.root, action),
        Cmd::Suspects { json } => cmd_suspects(&cli.root, json),
        Cmd::Testrun { action } => cmd_testrun(&cli.root, action),
        Cmd::Init { name, key } => {
            let name = name.unwrap_or_else(|| {
                cli.root
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("project")
                    .to_string()
            });
            let key = key.unwrap_or_else(|| derive_key(&name));
            let project = Project::init(&cli.root, &name, &key)?;
            println!(
                "Initialised \"{}\" ({}) in {}",
                project.config.project,
                project.config.key,
                project.root.display()
            );
            println!("  items/            one Markdown file per work item");
            println!("  templates/        Typst templates rendered by `tessagraph render`");
            println!("  .tessagraph/        config, baselines, build artefacts");
            println!("\nNext: tessagraph new requirement \"My first requirement\" -a priority=must -a verification=test");
            Ok(())
        }

        Cmd::New {
            kind,
            title,
            doc,
            section,
            owner,
            context,
            attrs,
        } => {
            let _lock = Project::lock(&cli.root)?;
            let project = Project::load(&cli.root)?;
            let kind = Kind::from_str(&kind)?;
            let attrs = attrs
                .iter()
                .map(|pair| {
                    let (k, v) = pair
                        .split_once('=')
                        .with_context(|| format!("attribute `{pair}` must be KEY=VALUE"))?;
                    Ok((k.trim().to_string(), v.trim().to_string()))
                })
                .collect::<Result<Vec<_>>>()?;
            let item = project.create(
                kind,
                tessagraph_core::store::NewItem {
                    title,
                    doc,
                    section,
                    owner,
                    context,
                    attrs,
                },
            )?;
            println!("{}  {}", item.id, item.title);
            println!("    {} · {}", item.id, project.item_path(&item.id).display());
            Ok(())
        }

        Cmd::List { kind, status, doc } => {
            let project = Project::load(&cli.root)?;
            let kind = kind.map(|k| Kind::from_str(&k)).transpose()?;
            let status = status.map(|s| Status::from_str(&s)).transpose()?;
            let doc = doc.map(|d| d.to_ascii_uppercase());
            let mut items: Vec<_> = project
                .items
                .values()
                .filter(|i| kind.map(|k| i.kind == k).unwrap_or(true))
                .filter(|i| status.map(|s| i.status == s).unwrap_or(true))
                .filter(|i| doc.as_ref().map(|d| i.doc == *d).unwrap_or(true))
                .collect();
            items.sort_by(|a, b| a.id.cmp(&b.id));
            if items.is_empty() {
                println!("(no item matches)");
                return Ok(());
            }
            println!(
                "{:<11} {:<12} {:<11} {:>4}  {:<22} TITLE",
                "ID", "KIND", "STATUS", "REV", "OWNER"
            );
            for item in items {
                println!(
                    "{:<11} {:<12} {:<11} {:>4}  {:<22} {}",
                    item.id,
                    item.kind.as_str(),
                    item.status.as_str(),
                    item.revision,
                    if item.owner.is_empty() { "—" } else { &item.owner },
                    item.short_title(58)
                );
            }
            Ok(())
        }

        Cmd::Show { id } => {
            let project = Project::load(&cli.root)?;
            let item = project.get(&id)?;
            println!("{}  [{}]", item.id, item.kind.as_str());
            println!("{}", item.title);
            println!(
                "{} · rev {} · {}",
                item.status,
                item.revision,
                if item.owner.is_empty() {
                    "unassigned"
                } else {
                    &item.owner
                }
            );
            if !item.doc.is_empty() || !item.section.is_empty() {
                println!(
                    "doc: {} {}",
                    if item.doc.is_empty() { "—" } else { &item.doc },
                    item.section
                );
            }
            if !item.attrs.is_empty() {
                println!();
                for (key, value) in &item.attrs {
                    println!("  {key:<14} {value}");
                }
            }
            if !item.body.trim().is_empty() {
                println!();
                for line in item.body.lines() {
                    println!("  {line}");
                }
            }
            if !item.links.is_empty() {
                println!("\n  links");
                for link in &item.links {
                    let title = project
                        .items
                        .get(&link.to)
                        .map(|t| t.title.clone())
                        .unwrap_or_else(|| "<missing>".to_string());
                    println!("    {:<14} {}  {}", link.rel, link.to, title);
                }
            }
            let reverse = ac::graph::reverse_index(&project);
            if let Some(entries) = reverse.get(&item.id) {
                if !entries.is_empty() {
                    println!("\n  referenced by");
                    for (rel, from) in entries {
                        println!("    {from:<11} {rel}");
                    }
                }
            }
            Ok(())
        }

        Cmd::Link { from, rel, to } => {
            let project = Project::load(&cli.root)?;
            let (source, target) = (project.get(&from)?.kind, project.get(&to)?.kind);
            check_relation(&project, &rel, source, target)
                .with_context(|| format!("cannot link `{from}` to `{to}`"))?;
            let mut item = project.get(&from)?.clone();
            if item.has_link(&rel, &to) {
                println!("{from} --{rel}--> {to} exists already");
                return Ok(());
            }
            item.link_to(&rel, project.get(&to)?);
            item.revision += 1;
            project.save(&item)?;
            println!("{from} --{rel}--> {to}");
            Ok(())
        }

        Cmd::Unlink { from, rel, to } => {
            let mut project = Project::load(&cli.root)?;
            let item = project.get_mut(&from)?;
            if item.remove_link(&rel, &to) {
                item.revision += 1;
                let snapshot = item.clone();
                project.save(&snapshot)?;
                println!("removed {from} --{rel}--> {to}");
            } else {
                println!("no such link");
            }
            Ok(())
        }

        Cmd::SetStatus { id, status } => {
            let mut project = Project::load(&cli.root)?;
            let target = Status::from_str(&status)?;
            let item = project.get(&id)?;
            let from = item.status;
            if from == target {
                println!("{id} is already `{target}`");
                return Ok(());
            }
            let kind = item.kind;
            if !project.config.can_transition_kind(kind, from, target) {
                let allowed: Vec<String> = project
                    .config
                    .allowed_next_kind(kind, from)
                    .iter()
                    .map(|s| s.to_string())
                    .collect();
                bail!(
                    "illegal transition {id}: `{from}` -> `{target}` (allowed: {})",
                    if allowed.is_empty() {
                        "none".to_string()
                    } else {
                        allowed.join(", ")
                    }
                );
            }
            let item = project.get_mut(&id)?;
            item.status = target;
            item.revision += 1;
            let snapshot = item.clone();
            project.save(&snapshot)?;
            println!("{id}  {from} -> {target}  (rev {})", snapshot.revision);
            Ok(())
        }

        Cmd::Check { strict } => {
            let project = Project::load(&cli.root)?;
            let findings = validate::check(&project);
            if findings.is_empty() {
                println!("\x1b[32m✓\x1b[0m {} items, no findings", project.items.len());
                return Ok(());
            }
            for finding in &findings {
                let tag = match finding.severity {
                    ac::Severity::Error => "\x1b[31merror  \x1b[0m",
                    ac::Severity::Warning => "\x1b[33mwarn   \x1b[0m",
                };
                println!("{tag}{}  {:<11} {}", finding.code, finding.item, finding.message);
            }
            let (errors, warnings) = validate::counts(&findings);
            println!(
                "\n{} error(s), {} warning(s) — {} items",
                errors,
                warnings,
                project.items.len()
            );
            if errors > 0 || (strict && warnings > 0) {
                std::process::exit(1);
            }
            Ok(())
        }

        Cmd::Matrix { from, to, format } => {
            let project = Project::load(&cli.root)?;
            let matrix = matrix::build(&project, Kind::from_str(&from)?, Kind::from_str(&to)?)?;
            if format == "csv" {
                print!("{}", matrix.to_csv());
                return Ok(());
            }
            print_matrix(&matrix);
            Ok(())
        }

        Cmd::Render {
            doc,
            all,
            out,
            repair_templates,
            draft: render_draft,
        } => {
            let project = Project::load(&cli.root)?;
            let draft = render_draft;
            if repair_templates {
                ac::store::install_templates(&project.root)?;
                println!("templates restored in {}", project.templates_dir().display());
                if doc.is_none() && !all {
                    return Ok(());
                }
            }
            let out_dir = if out.is_absolute() {
                out
            } else {
                std::env::current_dir()?.join(out)
            };
            let docs: Vec<String> = if all {
                ac::render::renderable_docs(&project)
            } else {
                vec![doc.context("pass a document id (e.g. SRS) or --all")?]
            };
            for id in docs {
                let path = ac::render::render_doc_as(&project, &id, &out_dir, draft)?;
                let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                println!("{}  {} ({:.0} kB)", id, path.display(), size as f64 / 1024.0);
            }
            Ok(())
        }

        Cmd::RenderRedline { doc, from, to, out } => {
            let project = Project::load(&cli.root)?;
            let (snap_a, label_a) = ac::redline::snapshot_for(&cli.root, &project, &doc, &from)?;
            let (snap_b, label_b) = ac::redline::snapshot_for(&cli.root, &project, &doc, &to)?;
            let report = ac::redline::diff_snapshots(&label_a, &label_b, &snap_a, &snap_b);
            let esc = tessagraph_typst::esc_typst;
            let chrome = tessagraph_typst::Chrome {
                header_left: esc(&project.config.project),
                header_center: "Redline".to_string(),
                header_right: esc(&format!("{doc} · {label_a} → {label_b}")),
                footer_left: "Tessagraph".to_string(),
                footer_center: String::new(),
                footer_right: tessagraph_typst::iso_stamp(),
            };
            let out_path = if out.is_absolute() {
                out
            } else {
                std::env::current_dir()?.join(out)
            };
            let path = tessagraph_typst::redline::export_redline_pdf(
                &out_path,
                &report,
                &chrome,
                &ac::render::typst_bin(),
            )?;
            let summary = if report.is_empty() {
                "no difference".to_string()
            } else {
                format!("{} item(s) touched", report.total())
            };
            println!("{doc}  {} ({summary})", path.display());
            Ok(())
        }

        Cmd::RenderDiagram {
            doc,
            out,
            svg_dir,
            format,
        } => {
            let fmt: tessagraph_typst::folio::PaperFormat = format
                .parse()
                .with_context(|| format!("unknown format `{format}` (a3|a4)"))?;
            let project = Project::load(&cli.root)?;
            let graph = tessagraph_layout::trace_graph(&project, &doc)?;
            anyhow::ensure!(
                !graph.blocks.is_empty(),
                "diagram `{doc}`: no item routed to the document"
            );
            let mut folios = tessagraph_layout::partition(&graph, 8)?;
            let cwd = std::env::current_dir()?;
            let out_pdf = if out.is_absolute() { out } else { cwd.join(&out) };
            let dir = match svg_dir {
                Some(d) if d.is_absolute() => d,
                Some(d) => cwd.join(d),
                None => out_pdf.parent().map(|p| p.to_path_buf()).unwrap_or(cwd),
            };
            std::fs::create_dir_all(&dir)?;
            // Phase 1: layout of every folio, and the cell of the printed grid
            // where each of its connectors stands.
            let mut layouts = Vec::new();
            for folio in folios.iter_mut() {
                let laid = tessagraph_layout::layout_folio(folio)?;
                tessagraph_layout::locate_connectors(folio, &laid, |x, y| {
                    tessagraph_typst::folio::printed_cell(fmt, (laid.width, laid.height), (x, y))
                });
                layouts.push(laid);
            }
            // Phase 2: matching — every cross-reference shows the grid cell of
            // its twin on the remote folio.
            tessagraph_layout::match_connectors(&mut folios);
            let mut svgs = Vec::new();
            let mut refs = Vec::new();
            for (folio, laid) in folios.iter().zip(layouts.iter()) {
                let path = dir.join(format!("{}-F{:02}.svg", doc, folio.index));
                refs.push(tessagraph_layout::render_svg(laid, folio, &path)?);
                svgs.push(path);
            }
            // Title block contents: the branding fields are Typst template
            // snippets (placeholders {key}/{doc}), not usable as-is — we use
            // the project name.
            let org = project.config.project.clone();
            let cartouche = tessagraph_typst::folio::Cartouche {
                org,
                doc_id: doc.clone(),
                title: graph.title.clone(),
                subtitle: String::new(),
                doc_type: "Traceability diagram / Architecture".to_string(),
                revision: graph.revision.to_string(),
                date: ac::baseline::today_iso(),
                author: String::new(),
                checker: String::new(),
                folio_total: folios.len(),
            };
            let path = tessagraph_typst::folio::export_folios_pdf(
                &out_pdf,
                &svgs,
                &cartouche,
                fmt,
                &ac::render::typst_bin(),
            )?;
            let total: usize = refs.iter().map(|r| r.len()).sum();
            println!(
                "{doc}  {} ({} folio(s), {} cross-references between folios)",
                path.display(),
                folios.len(),
                total
            );
            Ok(())
        }

        Cmd::Baseline { cmd } => match cmd {
            BaselineCmd::Create {
                name,
                scope,
                doc,
                collection,
            } => {
                let project = Project::load(&cli.root)?;
                let scope = match (doc, collection, scope.as_str()) {
                    (Some(id), _, _) => ac::baseline::Scope::Document(id),
                    (_, Some(id), _) => ac::baseline::Scope::Collection(id),
                    (_, _, "doc") => bail!("--scope doc requires --doc <ID>"),
                    (_, _, "collection") => bail!("--scope collection requires --collection <ID>"),
                    _ => ac::baseline::Scope::Repo,
                };
                let b = baseline::create(&project, &name, scope)?;
                let path = baseline::save(&project, &b)?;
                println!(
                    "baseline `{}` — {} artefacts, {} documents, {} collections — scope {}",
                    b.name,
                    b.items.len(),
                    b.docs.len(),
                    b.collections.len(),
                    b.scope.label()
                );
                match &b.vcs {
                    Some(v) => println!("  vcs {} {}", v.system, &v.revision[..v.revision.len().min(12)]),
                    None => println!("  vcs none (restore unavailable, verify only)"),
                }
                println!("  {}", path.display());
                Ok(())
            }
            BaselineCmd::List => {
                let project = Project::load(&cli.root)?;
                let baselines = baseline::list(&project)?;
                if baselines.is_empty() {
                    println!("(no baseline yet — `tessagraph baseline create <name>`)");
                    return Ok(());
                }
                println!(
                    "{:<16} {:<12} {:<22} {:>5} {:<11}",
                    "NAME", "CREATED", "SCOPE", "ITEMS", "VCS"
                );
                for b in baselines {
                    let vcs = b
                        .vcs
                        .as_ref()
                        .map(|v| format!("{} {}", v.system, &v.revision[..v.revision.len().min(8)]))
                        .unwrap_or_else(|| "—".to_string());
                    println!(
                        "{:<16} {:<12} {:<22} {:>5} {:<11}",
                        b.name,
                        b.created,
                        b.scope.label(),
                        b.items.len() + b.docs.len() + b.collections.len(),
                        vcs
                    );
                }
                Ok(())
            }
            BaselineCmd::Show { name } => {
                let project = Project::load(&cli.root)?;
                let b = baseline::load(&project, &name)?;
                println!("{}  ({})", b.name, b.created);
                println!("project   {}", b.project);
                println!("scope     {}", b.scope.label());
                if let Some(v) = &b.vcs {
                    println!(
                        "vcs       {} {}{}",
                        v.system,
                        v.revision,
                        if v.dirty { "  (dirty tree)" } else { "" }
                    );
                }
                println!("artefacts {}", b.items.len());
                for (id, e) in &b.items {
                    println!(
                        "  {:<12} rev {:<3} {:<11} {}",
                        id,
                        e.revision,
                        e.status,
                        &e.hash[..12]
                    );
                }
                for (id, e) in &b.docs {
                    println!("document  {:<12} rev {:<3} {}", id, e.revision, e.status);
                }
                for (id, e) in &b.collections {
                    println!("collect.  {:<12} {}", id, e.status);
                }
                Ok(())
            }
            BaselineCmd::Diff { name } => {
                let project = Project::load(&cli.root)?;
                let b = baseline::load(&project, &name)?;
                let diff = baseline::diff(&project, &b)?;
                print_diff(&b.name, &diff);
                Ok(())
            }
            BaselineCmd::Verify { name } => {
                let project = Project::load(&cli.root)?;
                let b = baseline::load(&project, &name)?;
                let problems = baseline::verify(&project, &b)?;
                if problems.is_empty() {
                    println!(
                        "\x1b[32m✓\x1b[0m `{}` verified: {} artefacts and {} documents unchanged",
                        b.name,
                        b.items.len(),
                        b.docs.len()
                    );
                    return Ok(());
                }
                for p in &problems {
                    println!("  \x1b[31m✗\x1b[0m {p}");
                }
                println!("\n{} difference(s) from `{}`", problems.len(), b.name);
                std::process::exit(1);
            }
            BaselineCmd::Restore { name, force } => {
                let project = Project::load(&cli.root)?;
                let b = baseline::load(&project, &name)?;
                let removed = baseline::restore(&project, &b, force)?;
                println!(
                    "restored `{}` (scope {}) — {} artefact(s) removed that did not exist at capture time",
                    b.name,
                    b.scope.label(),
                    removed
                );
                Ok(())
            }
        },

        Cmd::Doc { cmd } => {
            let root = &cli.root;
            let project = Project::load(root)?;
            ac::doclib::ensure_dirs(&project.root)?;
            match cmd {
                DocCmd::List => {
                    for doc in ac::doclib::list_documents(&project.root)? {
                        let released = doc
                            .release
                            .as_ref()
                            .map(|r| format!("released {}", r.baseline))
                            .unwrap_or_else(|| "working".to_string());
                        println!(
                            "{:<8} rev {:<3} {:>3} blocks  {:>12}  {}",
                            doc.id,
                            doc.revision,
                            doc.block_ids().len(),
                            released,
                            doc.title
                        );
                    }
                    Ok(())
                }
                DocCmd::Show { id } => {
                    let doc = ac::doclib::Document::load(&project.root, &id)?;
                    println!("{}  rev {}  {}", doc.id, doc.revision, doc.title);
                    if let Some(r) = &doc.release {
                        println!(
                            "released at revision {} against `{}` on {}",
                            r.revision, r.baseline, r.date
                        );
                    }
                    for section in &doc.sections {
                        println!("\n  {} — {}", section.title, section.id);
                        for item in &section.items {
                            let title = project
                                .items
                                .get(item)
                                .map(|i| i.title.clone())
                                .unwrap_or_else(|| "<missing>".into());
                            println!("    {:<12} {}", item, ac::model::truncate(&title, 64));
                        }
                    }
                    let unplaced = doc.unplaced(&project);
                    if !unplaced.is_empty() {
                        println!("\n  routed but unplaced: {}", unplaced.join(", "));
                    }
                    Ok(())
                }
                DocCmd::Import { id } => {
                    let doc = ac::doclib::Document::from_project(&project, &id)?;
                    doc.save(&project.root)?;
                    println!(
                        "{}  {} sections, {} blocks (rev {})",
                        doc.id,
                        doc.sections.len(),
                        doc.block_ids().len(),
                        doc.revision
                    );
                    Ok(())
                }
                DocCmd::Add { id, item, section } => {
                    let mut doc = ac::doclib::Document::load(&project.root, &id)?;
                    project.get(&item)?;
                    doc.place(&item, &section, None);
                    doc.save(&project.root)?;
                    println!("{id}  +{item} -> {section}  (rev {})", doc.revision);
                    Ok(())
                }
                DocCmd::Move {
                    id,
                    item,
                    section,
                    position,
                } => {
                    let mut doc = ac::doclib::Document::load(&project.root, &id)?;
                    project.get(&item)?;
                    if !doc.contains(&item) {
                        bail!("{item} is not a block of {id}: use `doc add` first");
                    }
                    doc.place(&item, &section, position);
                    doc.save(&project.root)?;
                    println!("{id}  {item} -> {section}  (rev {})", doc.revision);
                    Ok(())
                }
                DocCmd::Remove { id, item } => {
                    let mut doc = ac::doclib::Document::load(&project.root, &id)?;
                    if doc.remove_block(&item) {
                        doc.save(&project.root)?;
                        println!("{id}  -{item}  (rev {})", doc.revision);
                    } else {
                        println!("{item} is not a block of {id}");
                    }
                    Ok(())
                }
                DocCmd::Release { id, baseline } => {
                    let mut doc = ac::doclib::Document::load(&project.root, &id)?;
                    // A release points to what it froze: that baseline must exist
                    // and be readable.
                    let frozen = baseline::load(&project, &baseline)
                        .with_context(|| format!("nothing released: baseline `{baseline}` cannot be used"))?;
                    let (bname, bdate) = (frozen.name, frozen.created);
                    doc.release = Some(ac::doclib::Release {
                        revision: doc.revision,
                        baseline: bname.clone(),
                        date: bdate,
                    });
                    doc.save(&project.root)?;
                    println!("{id} sealed at revision {} against `{}`", doc.revision, bname);
                    Ok(())
                }
            }
        }

        Cmd::Collection { cmd } => {
            let project = Project::load(&cli.root)?;
            ac::doclib::ensure_dirs(&project.root)?;
            match cmd {
                CollectionCmd::List => {
                    for c in ac::doclib::list_collections(&project.root)? {
                        let n = c.members(&project).map(|m| m.len()).unwrap_or(0);
                        println!("{:<16} {:>4} members  {}", c.id, n, c.title);
                    }
                    Ok(())
                }
                CollectionCmd::Show { id } => {
                    let c = ac::doclib::Collection::load(&project.root, &id)?;
                    println!("{}  {}", c.id, c.title);
                    if !c.description.is_empty() {
                        println!("  {}", c.description);
                    }
                    println!("  selection {:?}", c.selection);
                    for id in c.members(&project)? {
                        let title = project
                            .items
                            .get(&id)
                            .map(|i| i.title.clone())
                            .unwrap_or_default();
                        println!("    {:<12} {}", id, ac::model::truncate(&title, 64));
                    }
                    Ok(())
                }
                CollectionCmd::New { id, title, ids } => {
                    ac::doclib::validate_id(&id)?;
                    for member in &ids {
                        project.get(member)?;
                    }
                    let c = ac::doclib::Collection {
                        id: id.clone(),
                        title,
                        description: String::new(),
                        selection: ac::doclib::Selection::Explicit { ids, locked: true },
                        release: None,
                    };
                    c.save(&project.root)?;
                    println!("collection {id} — {} members", c.members(&project)?.len());
                    Ok(())
                }
                CollectionCmd::Query {
                    id,
                    title,
                    kind,
                    status,
                    doc,
                    attr,
                    value,
                } => {
                    ac::doclib::validate_id(&id)?;
                    let c = ac::doclib::Collection {
                        id: id.clone(),
                        title,
                        description: String::new(),
                        selection: ac::doclib::Selection::Query {
                            kind,
                            status,
                            doc,
                            attr,
                            value,
                        },
                        release: None,
                    };
                    let n = c.members(&project)?.len();
                    c.save(&project.root)?;
                    println!("collection {id} — {n} members (live query)");
                    Ok(())
                }
                CollectionCmd::Release { id, baseline } => {
                    let mut c = ac::doclib::Collection::load(&project.root, &id)?;
                    // A release points to what it froze: that baseline must exist
                    // and be readable.
                    let frozen = baseline::load(&project, &baseline)
                        .with_context(|| format!("nothing released: baseline `{baseline}` cannot be used"))?;
                    let (bname, bdate) = (frozen.name, frozen.created);
                    c.release = Some(ac::doclib::Release {
                        revision: 1,
                        baseline: bname.clone(),
                        date: bdate,
                    });
                    c.save(&project.root)?;
                    println!("collection {id} sealed against `{}`", bname);
                    Ok(())
                }
                CollectionCmd::Members { id } => {
                    let c = ac::doclib::Collection::load(&project.root, &id)?;
                    for member in c.members(&project)? {
                        println!("{member}");
                    }
                    Ok(())
                }
            }
        }

        Cmd::Gate { baseline: name } => {
            let project = Project::load(&cli.root)?;
            let findings = validate::check(&project);
            let (errors, warnings) = validate::counts(&findings);
            let coverage = validate::coverage(&project);

            println!(
                "Release gate — {} ({})",
                project.config.project, project.config.key
            );
            println!("  rules       {} error(s), {} warning(s)", errors, warnings);
            if errors > 0 {
                println!("              `tessagraph check` lists them");
            }
            println!(
                "  coverage    {}/{} must requirements verified ({:.0}%)",
                coverage.verified,
                coverage.total,
                coverage.pct()
            );

            let mut drift_ok = true;
            if let Some(name) = &name {
                let b = baseline::load(&project, name)?;
                let diff = baseline::diff(&project, &b)?;
                drift_ok = diff.is_empty();
                println!("  drift       {} change(s) since `{}`", diff.total(), b.name);
                if !drift_ok {
                    print_diff(&b.name, &diff);
                }
            }

            let pass = errors == 0 && coverage.complete() && drift_ok;
            if pass {
                println!("\n\x1b[32mGATE PASSED\x1b[0m");
            } else {
                println!("\n\x1b[31mGATE FAILED\x1b[0m");
                std::process::exit(1);
            }
            Ok(())
        }

        Cmd::Index { cmd } => {
            let root = std::env::current_dir()?
                .join(&cli.root)
                .canonicalize()
                .unwrap_or_else(|_| cli.root.clone());
            let path = root.join(Index::DEFAULT_PATH);
            let mut index = Index::open(&path, &root)?;
            match cmd {
                IndexCmd::Status => {
                    let n = index.count()?;
                    println!("index  {}", path.display());
                    println!("items  {n}");
                    if n == 0 {
                        println!("(empty — run `tessagraph index sync`)");
                    }
                }
                IndexCmd::Sync | IndexCmd::Rebuild => {
                    let stats = match cmd {
                        IndexCmd::Rebuild => index.rebuild()?,
                        _ => index.sync()?,
                    };
                    println!(
                        "synced {} files · {} parsed · {} unchanged · {} deleted · {} ms",
                        stats.scanned, stats.parsed, stats.unchanged, stats.deleted, stats.elapsed_ms
                    );
                }
            }
            Ok(())
        }

        Cmd::Query {
            kind,
            status,
            text,
            sort,
            desc,
            limit,
            sql,
        } => {
            let root = std::env::current_dir()?
                .join(&cli.root)
                .canonicalize()
                .unwrap_or_else(|_| cli.root.clone());
            let mut index = Index::open(&root.join(Index::DEFAULT_PATH), &root)?;
            if index.count()? == 0 {
                index.sync()?;
            }
            if let Some(sql) = sql {
                let (cols, rows) = index.raw(&sql)?;
                println!("{}", cols.join(" | "));
                for row in rows {
                    println!("{}", row.join(" | "));
                }
                return Ok(());
            }
            let q = IQuery {
                id: None,
                kind,
                status,
                text,
                doc: None,
                doc_kinds: Vec::new(),
                sort,
                desc,
                limit,
                offset: 0,
            };
            let rows = index.query(&q)?;
            println!(
                "{:<11} {:<12} {:<11} {:<14} TITLE",
                "ID", "KIND", "STATUS", "OWNER"
            );
            for r in &rows {
                println!(
                    "{:<11} {:<12} {:<11} {:<14} {}",
                    r.id,
                    r.kind,
                    r.status,
                    if r.owner.is_empty() { "—" } else { &r.owner },
                    ac::model::truncate(&r.title, 60)
                );
            }
            println!("\n{} row(s)", rows.len());
            Ok(())
        }

        Cmd::PgSync { url } => {
            let root = std::env::current_dir()?
                .join(&cli.root)
                .canonicalize()
                .unwrap_or_else(|_| cli.root.clone());
            let mut store = tessagraph_index::pg::PgStore::connect(&url)?;
            let stats = store.sync(&root)?;
            println!(
                "postgres: {} scanned · {} parsed · {} unchanged · {} deleted · {} ms · {} rows",
                stats.scanned,
                stats.parsed,
                stats.unchanged,
                stats.deleted,
                stats.elapsed_ms,
                store.count()?
            );
            Ok(())
        }

        Cmd::PgQuery {
            url,
            kind,
            text,
            limit,
        } => {
            let store = tessagraph_index::pg::PgStore::connect(&url)?;
            let rows = store.query(&IQuery {
                kind,
                text,
                limit,
                ..Default::default()
            })?;
            println!(
                "{:<11} {:<12} {:<11} {:<14} TITLE",
                "ID", "KIND", "STATUS", "OWNER"
            );
            for r in &rows {
                println!(
                    "{:<11} {:<12} {:<11} {:<14} {}",
                    r.id,
                    r.kind,
                    r.status,
                    if r.owner.is_empty() { "—" } else { &r.owner },
                    ac::model::truncate(&r.title, 58)
                );
            }
            println!("\n{} row(s)", rows.len());
            Ok(())
        }

        Cmd::PgGovern { url, item } => {
            let store = tessagraph_index::pg::PgStore::connect(&url)?;
            store.ensure_account("m.torres", "Marta Torres", "reviewer")?;
            store.ensure_account("j.dupont", "Julien Dupont", "author")?;
            store.add_comment(
                &item,
                "j.dupont",
                "Is the 120 ms budget achievable at 70 % bus load?",
            )?;
            store.approve(&item, "m.torres", "approved", 4, Some("v1.0"))?;
            println!("comments on {item}:");
            for (author, body, at, resolved) in store.comments(&item)? {
                println!(
                    "  [{at}] {author} {}: {body}",
                    if resolved { "(resolved)" } else { "" }
                );
            }
            println!("approvals on {item}:");
            for (actor, meaning, rev, baseline) in store.approvals(&item)? {
                println!(
                    "  {meaning} by {actor} at rev {rev} ({})",
                    baseline.unwrap_or_else(|| "—".into())
                );
            }
            println!("audit trail:");
            for (at, actor, action, item, detail) in store.audit_trail(10)? {
                println!("  [{at}] {actor} {action} {item} {detail}");
            }
            let res = store
                .client()
                .execute("UPDATE audit SET detail = 'tampered' WHERE uid = 1", &[]);
            match res {
                Ok(_) => println!("\x1b[31mFAIL\x1b[0m audit was mutable"),
                Err(e) => println!(
                    "\x1b[32m✓\x1b[0m audit is append-only: {}",
                    e.to_string().lines().next().unwrap_or("")
                ),
            }
            Ok(())
        }

        Cmd::Bench { items, dir, reuse } => bench(&dir, items, reuse),

        Cmd::ExportXlsx { doc, out } => {
            let project = Project::load(&cli.root)?;
            let d = project
                .config
                .doc(&doc)
                .with_context(|| format!("unknown document `{doc}`"))?
                .clone();
            let bytes = tessagraph_core::xlsx::export_doc(&project, &d)?;
            let out_path = if out.is_absolute() {
                out
            } else {
                std::env::current_dir()?.join(out)
            };
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&out_path, &bytes)?;
            println!(
                "{doc}  {} ({} item(s))",
                out_path.display(),
                project.doc_items(&d).len()
            );
            Ok(())
        }

        Cmd::ImportXlsx { input, out } => {
            let out_path = if out.is_absolute() {
                out
            } else {
                std::env::current_dir()?.join(out)
            };
            // Into a project: all or nothing, the project stays readable. One
            // that cannot be read is repaired first, not taken for none.
            let in_project = Project::config_path(&cli.root).try_exists().unwrap_or(true);
            if in_project {
                Project::load(&cli.root)?;
            }
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let n = if in_project {
                let data =
                    std::fs::read(&input).with_context(|| format!("cannot read {}", input.display()))?;
                tessagraph_core::xlsx::import_into_project(&out_path, &data, || {
                    Project::load(&cli.root).map(|_| ())
                })?
            } else {
                tessagraph_core::xlsx::import_to_csv(&input, &out_path)?
            };
            println!("{}  -> {} ({} item(s))", input.display(), out_path.display(), n);
            Ok(())
        }

        Cmd::Serve {
            port,
            host,
            allowed_hosts,
            projects_dir,
            access,
        } => {
            let listen = access.listen(host, port, allowed_hosts)?;
            if let Some(dir) = projects_dir {
                let dir = std::env::current_dir()?.join(&dir).canonicalize().unwrap_or(dir);
                tessagraph_server::serve_projects(dir, listen)
            } else {
                let root = std::env::current_dir()?
                    .join(&cli.root)
                    .canonicalize()
                    .unwrap_or_else(|_| cli.root.clone());
                tessagraph_server::serve(root, listen)
            }
        }

        Cmd::Account { accounts, cmd } => account::run(&accounts, cmd),

        Cmd::Ui { doc, out } => {
            let root = std::env::current_dir()?
                .join(&cli.root)
                .canonicalize()
                .unwrap_or_else(|_| cli.root.clone());
            let out_path = if out.is_absolute() {
                out
            } else {
                std::env::current_dir()?.join(out)
            };
            let path = tessagraph_server::export_static(&root, doc.as_deref(), &out_path)?;
            let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            println!("{} ({:.0} kB)", path.display(), size as f64 / 1024.0);
            Ok(())
        }

        Cmd::Review {
            out,
            signer,
            role,
            verify,
            seal,
            init_key,
        } => {
            let root = std::env::current_dir()?
                .join(&cli.root)
                .canonicalize()
                .unwrap_or_else(|_| cli.root.clone());
            let project = tessagraph_core::store::Project::load(&root)?;
            let mut index = Index::open(&root.join(Index::DEFAULT_PATH), &root)?;
            index.sync()?;
            let key = tessagraph_core::seal::load_or_create_key(&project.root)?;
            if init_key {
                println!(
                    "signing key: {} (fingerprint {})",
                    tessagraph_core::seal::key_path(&project.root).display(),
                    tessagraph_core::seal::fingerprint(&key)
                );
            }
            if let Some(expected) = verify {
                return verify_dossier(&index, &key, expected.trim(), seal.as_deref());
            }
            let data = tessagraph_index::dossier::build(
                &index,
                &project.config.project,
                &project.config.key,
                "Review dossier",
                &signer,
                &role,
                Some(&key),
            )?;
            let count = |name: &str| data["counts"][name].as_u64().unwrap_or(0);
            println!(
                "{} artefact(s) · {} with a decision · {} message(s) · {} journal entries",
                count("items"),
                count("decided"),
                count("messages"),
                count("audit")
            );
            println!("fingerprint SHA-384 {}", data["digest"].as_str().unwrap_or(""));
            println!(
                "seal HMAC-SHA-384 {} · key {}",
                data["seal"].as_str().unwrap_or("—"),
                data["key_fingerprint"].as_str().unwrap_or("—")
            );
            let old = data["attributes"].as_array().map_or(0, Vec::len);
            if old > 0 {
                println!(
                    "{old} decision(s) of version 0.1.0 are only an attribute `review`, without a name: \
                     listed, not counted. Take them again in the web interface"
                );
            }
            // Append-only ledger: the digest of every dossier ever issued.
            // It comes first: no dossier leaves without its entry.
            record_dossier(&project.root, &data)?;
            if !tessagraph_core::render::render_dossier(&project, &data, &out)? {
                eprintln!(
                    "templates/dossier.typ does not know this format: the built-in template was used. \
                     Delete yours, or adapt it from templates/dossier.typ of this version"
                );
            }
            println!("{}", out.display());
            Ok(())
        }
        Cmd::Pid { cmd } => {
            let mut project = Project::load(&cli.root)?;
            match cmd {
                PidCmd::Migrate => {
                    let _lock = Project::lock(&cli.root)?;
                    project = Project::load(&cli.root)?;
                    let missing: Vec<ac::WorkItem> = project
                        .items
                        .values()
                        .filter(|i| i.pid.trim().is_empty())
                        .cloned()
                        .collect();
                    let mut number: u64 = Project::pid_number(&project.next_pid()).parse()?;
                    let mut assigned = 0usize;
                    let mut in_tables = 0usize;
                    for mut item in missing {
                        if item.table {
                            in_tables += 1;
                            continue;
                        }
                        item.pid = project.pid(number);
                        project.save(&item)?;
                        number += 1;
                        assigned += 1;
                    }
                    if in_tables > 0 {
                        println!("{in_tables} row(s) of tables/ left as they are: add a `pid` column there");
                    }
                    println!("{assigned} project identifier(s) assigned");
                }
                PidCmd::List { limit } => {
                    println!("{:<14} {:<10} document identifier", "internal id", "project");
                    for item in project.items.values().take(limit) {
                        let doc_id =
                            ac::render::item_document_id(&project, item, &project.doc_context(&item.doc));
                        println!(
                            "{:<14} {:<10} {}",
                            item.id,
                            if item.pid.is_empty() { "—" } else { &item.pid },
                            doc_id
                        );
                    }
                }
            }
            Ok(())
        }
        Cmd::Stats => {
            let project = Project::load(&cli.root)?;
            println!("{} ({})", project.config.project, project.config.key);
            println!(
                "  {} items, {} documents",
                project.items.len(),
                project.config.docs.len()
            );
            for (status, count) in validate::status_histogram(&project) {
                if count > 0 {
                    println!("  {status:<12} {count}");
                }
            }
            let coverage = validate::coverage(&project);
            println!(
                "  coverage     {}/{} must verified ({:.0}%)",
                coverage.verified,
                coverage.total,
                coverage.pct()
            );
            Ok(())
        }
    }
}

/// Marks a directory that `bench` filled, and may therefore empty.
const CORPUS_MARK: &str = ".tessagraph/bench-corpus";

/// Empty the directory of a former corpus. Anything else in it was not made by
/// `bench`: it is never deleted.
fn clear_corpus(dir: &Path) -> Result<()> {
    let empty = match std::fs::read_dir(dir) {
        Ok(mut entries) => entries.next().is_none(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", dir.display())),
    };
    if empty {
        return Ok(());
    }
    if !dir.join(CORPUS_MARK).is_file() {
        bail!(
            "{} is not empty and is not a benchmark corpus: choose another directory",
            dir.display()
        );
    }
    std::fs::remove_dir_all(dir).with_context(|| format!("cannot empty {}", dir.display()))
}

/// Whether the project's own metamodel, or `config.links` without one, lets a
/// relation go from one type to the other.
fn check_relation(project: &Project, rel: &str, from: Kind, to: Kind) -> Result<()> {
    let label = |k: Kind| k.label().to_lowercase();
    if project.schema.customised {
        let link = project
            .schema
            .link(rel)
            .with_context(|| format!("unknown relation `{rel}`"))?;
        if !link.allows(&from, &to) {
            bail!("`{rel}` does not go from a {} to a {}", label(from), label(to));
        }
        return Ok(());
    }
    let rule = project
        .config
        .link_rule(rel)
        .with_context(|| format!("unknown relation `{rel}`"))?;
    if from != rule.from {
        bail!(
            "`{rel}` starts from a {}, not from a {}",
            label(rule.from),
            label(from)
        );
    }
    if to != rule.to {
        bail!("`{rel}` leads to a {}, not to a {}", label(rule.to), label(to));
    }
    Ok(())
}

/// Exit code 2 when the content has changed, 3 when the seal is not ours.
fn verify_dossier(index: &Index, key: &[u8], expected: &str, seal: Option<&str>) -> Result<()> {
    use tessagraph_core::seal;
    // The length tells the format: SHA-256 for version 0.1.0, SHA-384 since.
    let old = expected.len() == 64;
    let digest = if old {
        tessagraph_index::dossier::digest_v1(index)?
    } else {
        tessagraph_index::dossier::digest(index)?
    };
    if !expected.eq_ignore_ascii_case(&digest) {
        println!("DRIFT — expected {expected}");
        println!("         recomputed {digest}");
        std::process::exit(2);
    }
    println!("dossier intact — identical fingerprint ({digest})");
    if old {
        println!(
            "made by version 0.1.0, with SHA-256: it leaves out the replies to comments, and what \
             comes after 500 objects and 200 journal entries"
        );
    }
    let (got, name) = if old {
        (seal::seal_v1(key, &digest), seal::fingerprint_v1(key))
    } else {
        (seal::seal(key, &digest), seal::fingerprint(key))
    };
    match seal.map(str::trim) {
        Some(want) if want.eq_ignore_ascii_case(&got) => println!("seal valid — key {name}"),
        Some(want) => {
            let start = |text: &str| text.chars().take(16).collect::<String>();
            println!("INVALID SEAL — expected {}", start(want));
            println!("                  recomputed {}", start(&got));
            std::process::exit(3);
        }
        None => println!("seal: {got}"),
    }
    Ok(())
}

fn record_dossier(root: &Path, data: &serde_json::Value) -> Result<()> {
    use std::io::Write;
    let ledger = tessagraph_core::store::config_dir(root).join("dossier-ledger.jsonl");
    let entry = serde_json::json!({
        "at": data["generated_at"],
        "format": data["format"],
        "digest": data["digest"],
        "seal": data["seal"],
        "items": data["counts"]["items"],
    });
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&ledger)
        .with_context(|| format!("cannot open {}", ledger.display()))?;
    file.write_all(format!("{entry}\n").as_bytes())
        .and_then(|()| file.sync_all())
        .with_context(|| format!("cannot write {}", ledger.display()))
}

/// Synthetic corpus generator + measurements. This is the honest answer to
/// "does it hold at 10^6?": the numbers below come from a real run.
fn bench(dir: &Path, count: usize, reuse: bool) -> Result<()> {
    use std::io::Write;
    use std::time::Instant;

    let kinds = [
        ("requirement", "REQ"),
        ("arch", "ARC"),
        ("testcase", "TC"),
        ("risk", "RSK"),
        ("defect", "DEF"),
        ("change", "CHG"),
        ("sop", "SOP"),
    ];
    let statuses = ["draft", "in_review", "approved", "implemented", "verified"];
    let shard = |n: u64| n / 5000;

    if !reuse {
        clear_corpus(dir)?;
        println!("generating {count} artefacts in {} …", dir.display());
        let t = Instant::now();
        std::fs::create_dir_all(dir.join(".tessagraph"))?;
        std::fs::write(dir.join(CORPUS_MARK), "generated by `tessagraph bench`\n")?;
        let mut cfg = tessagraph_core::config::default_config("Benchmark corpus", "BEN");
        cfg.layout = "shard".into();
        std::fs::write(
            dir.join(".tessagraph/config.yaml"),
            tessagraph_core::yaml::to_string(&cfg)?,
        )?;
        tessagraph_core::store::install_templates(dir)?;

        for i in 0..count {
            let (kind, prefix) = kinds[i % kinds.len()];
            let n = (i as u64) + 1;
            let id = format!("{prefix}-{n:07}");
            let path = dir.join("items").join(prefix).join(format!("{:03}", shard(n)));
            std::fs::create_dir_all(&path)?;
            let status = statuses[(n as usize) % statuses.len()];
            let mut f = std::fs::File::create(path.join(format!("{id}.md")))?;
            let next = format!("REQ-{:07}", n + 1);
            write!(
                f,
                "---\nid: {id}\nkind: {kind}\ntitle: {kind} {n} — synthetic artefact for scale testing\nstatus: {status}\nrevision: 1\nowner: team-{}\ndoc: SRS\nsection: 2.{} Section {}\nattrs:\n  priority: {}\n  verification: test\n---\n\nThe system shall satisfy synthetic criterion {n} within the allotted budget. Trace to [[{next}]].\n",
                n % 40,
                (n / 200) % 40,
                (n / 200) % 40,
                if n.is_multiple_of(3) { "must" } else { "should" }
            )?;
        }
        println!("  generated in {:.1} s", t.elapsed().as_secs_f64());
    }

    // A database of its own: that of the repository also holds comments,
    // approvals and history, which no synchronisation brings back.
    let scratch = new_scratch(&dir.join(".tessagraph/build"))?;
    let result = measure(dir, count, &scratch.join("index.sqlite"));
    let _ = std::fs::remove_dir_all(&scratch);
    result
}

/// A directory that did not exist: an interrupted run may have left its own,
/// and its index would make the cold synchronisation a warm one.
fn new_scratch(build: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(build)?;
    let mut n = 0u32;
    loop {
        let scratch = build.join(format!("bench-{}-{n}", std::process::id()));
        match std::fs::create_dir(&scratch) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(e).with_context(|| format!("cannot create {}", scratch.display())),
            Ok(()) => return Ok(scratch),
        }
    }
}

fn measure(dir: &Path, count: usize, index_path: &Path) -> Result<()> {
    use std::time::Instant;

    println!("\n— index —");
    let mut index = Index::open(index_path, dir)?;
    let t = Instant::now();
    let s1 = index.sync()?;
    let cold = t.elapsed();
    println!(
        "  cold sync     {:>8.2} s   ({} files, {} parsed, {} unchanged)",
        cold.as_secs_f64(),
        s1.scanned,
        s1.parsed,
        s1.unchanged
    );
    let t = Instant::now();
    let s2 = index.sync()?;
    println!(
        "  warm sync     {:>8.2} s   ({} files, {} parsed)",
        t.elapsed().as_secs_f64(),
        s2.scanned,
        s2.parsed
    );
    println!("  indexed       {:>8} items", index.count()?);
    println!(
        "  index size    {:>8.0} MB",
        std::fs::metadata(index_path).map(|m| m.len()).unwrap_or(0) as f64 / 1e6
    );

    println!("\n— queries —");
    for (label, q) in [
        (
            "one id",
            IQuery {
                limit: 1,
                ..Default::default()
            },
        ),
        (
            "kind=requirement, 100",
            IQuery {
                kind: Some("requirement".into()),
                limit: 100,
                ..Default::default()
            },
        ),
        (
            "status=approved",
            IQuery {
                status: Some("approved".into()),
                limit: 100,
                ..Default::default()
            },
        ),
        (
            "full-text «synthetic»",
            IQuery {
                text: Some("synthetic".into()),
                limit: 100,
                ..Default::default()
            },
        ),
    ] {
        let t = Instant::now();
        let rows = index.query(&q)?;
        println!(
            "  {label:<24} {:>7.1} ms  ({} rows)",
            t.elapsed().as_secs_f64() * 1000.0,
            rows.len()
        );
    }

    println!("\n— rules —");
    let project_cfg = tessagraph_core::config::default_config("Benchmark corpus", "BEN");
    let t = Instant::now();
    let findings = index.check(&project_cfg)?;
    let (errors, warnings) = ac::validate::counts(&findings);
    println!(
        "  check (index)         {:>7.2} s  {} errors, {} warnings",
        t.elapsed().as_secs_f64(),
        errors,
        warnings
    );
    let t = Instant::now();
    let cov = index.coverage(&project_cfg)?;
    println!(
        "  coverage              {:>7.2} s  {}/{} must verified ({:.0}%)",
        t.elapsed().as_secs_f64(),
        cov.verified,
        cov.total,
        cov.pct()
    );

    // Tree path, for contrast: this is what the v0.1 design did.
    if count <= 20_000 {
        let t = Instant::now();
        let p = Project::load(dir)?;
        let findings = ac::validate::check(&p);
        println!(
            "  check (tree, for ref) {:>7.2} s  {} findings, {} items loaded",
            t.elapsed().as_secs_f64(),
            findings.len(),
            p.items.len()
        );
    }
    Ok(())
}

fn print_matrix(matrix: &matrix::Matrix) {
    let id_width = 10;
    let title_width = 34;
    println!(
        "{} --{}--> {}   ({} rows x {} columns)",
        matrix.from,
        matrix.relation,
        matrix.to,
        matrix.rows.len(),
        matrix.columns.len()
    );
    let header: Vec<String> = matrix
        .columns
        .iter()
        .map(|c| {
            let short = c.id.replace("TC-", "").replace("REQ-", "");
            format!("{short:>4}")
        })
        .collect();
    println!(
        "{:<id_width$} {:<title_width$} {}",
        "ID",
        "TITLE",
        header.join(" ")
    );
    for row in &matrix.rows {
        let cells: Vec<String> = row
            .cells
            .iter()
            .map(|c| match c {
                matrix::CellState::Verified => " ●  ".to_string(),
                matrix::CellState::Covered => " ◐  ".to_string(),
                matrix::CellState::Planned => " ○  ".to_string(),
                matrix::CellState::None => " ·  ".to_string(),
            })
            .collect();
        println!(
            "{:<id_width$} {:<title_width$} {}",
            row.id,
            ac::model::truncate(&row.title, title_width),
            cells.join(" ")
        );
    }
    println!("\n● verified   ◐ covered   ○ planned   · not traced");
}

fn print_diff(name: &str, diff: &baseline::Diff) {
    if diff.is_empty() {
        println!("  no change since `{name}`");
        return;
    }
    for id in &diff.added {
        println!("  + {id}");
    }
    for id in &diff.removed {
        println!("  - {id}");
    }
    for (id, reason) in &diff.changed {
        println!("  ~ {id}  ({reason})");
    }
    for change in &diff.structural {
        println!("  ~ {change}");
    }
}

fn derive_key(name: &str) -> String {
    let letters: String = name
        .chars()
        .filter(|c| c.is_alphanumeric())
        .take(4)
        .collect::<String>()
        .to_uppercase();
    if letters.is_empty() {
        "PRJ".to_string()
    } else {
        letters
    }
}

// ------------------------------------------------------------------ test runs
fn cmd_testrun(root: &std::path::Path, action: TestrunCmd) -> anyhow::Result<()> {
    let _lock = match action {
        TestrunCmd::Record { .. } => Some(Project::lock(root)?),
        TestrunCmd::List { .. } => None,
    };
    let p = tessagraph_core::store::Project::load(root)?;
    match action {
        TestrunCmd::List { case } => {
            let mut rows: Vec<&tessagraph_core::model::WorkItem> = p
                .items
                .values()
                .filter(|i| i.kind.as_str() == "testrun")
                .collect();
            rows.sort_by(|a, b| a.attrs.get("executed_at").cmp(&b.attrs.get("executed_at")));
            if rows.is_empty() {
                println!("no recorded runs");
            }
            for r in rows {
                let target = r
                    .links
                    .iter()
                    .find(|l| l.rel == "executes")
                    .map(|l| l.to.clone())
                    .unwrap_or_default();
                if let Some(ref c) = case {
                    if &target != c {
                        continue;
                    }
                }
                println!(
                    "{:<10} {:<12} {:<10} {:<10} build {:<8} {}",
                    r.id,
                    r.attrs.get("executed_at").cloned().unwrap_or_default(),
                    target,
                    r.attrs.get("verdict").cloned().unwrap_or_default(),
                    r.attrs.get("build").cloned().unwrap_or_default(),
                    r.attrs.get("executor").cloned().unwrap_or_default()
                );
            }
            Ok(())
        }
        TestrunCmd::Record {
            case,
            verdict,
            build,
            executor,
            notes,
            at,
            results,
        } => {
            let target = p.get(&case)?.clone();
            if target.kind.as_str() != "testcase" {
                anyhow::bail!("`{case}` is not a test case (kind: {})", target.kind.as_str());
            }
            let verdict = verdict.to_ascii_lowercase();
            if !["passed", "failed", "blocked", "skipped"].contains(&verdict.as_str()) {
                anyhow::bail!("unknown verdict `{verdict}` — passed | failed | blocked | skipped");
            }
            let kind = Kind::from_str("testrun")?;
            let id = p.next_id(kind, "");
            let date = if at.trim().is_empty() {
                today_iso()
            } else {
                at.trim().to_string()
            };
            let status = if verdict == "passed" {
                "verified"
            } else {
                "in_review"
            };
            let executor = if executor.trim().is_empty() {
                target.owner.clone()
            } else {
                executor.trim().to_string()
            };
            let mut run = ac::WorkItem::new(&id, kind, format!("{} — {}", target.title, verdict));
            run.pid = p.next_pid();
            run.status = Status::from_str(status)?;
            run.owner = executor.clone();
            run.doc = target.doc.clone();
            run.section = target.section.clone();
            for (key, value) in [
                ("results", results.join("\n")),
                ("verdict", verdict.clone()),
                ("executed_at", date.clone()),
                ("executor", executor),
                ("build", build),
            ] {
                if !value.trim().is_empty() {
                    run.attrs.insert(key.to_string(), value);
                }
            }
            run.link_to("executes", &target);
            run.body = if notes.trim().is_empty() {
                format!("Run of `{}`: **{verdict}**.", target.id)
            } else {
                notes.trim().to_string()
            };
            p.save_new(&run)?;
            println!("{id}  {case}  {verdict}  {date}");
            Ok(())
        }
    }
}

/// Civil date from the system clock, without pulling a date crate in.
fn today_iso() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0) as i64;
    let days = secs / 86_400;
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{:04}-{:02}-{:02}", y, m, d)
}

fn cmd_suspects(root: &std::path::Path, as_json: bool) -> anyhow::Result<()> {
    let p = tessagraph_core::store::Project::load(root)?;
    let rows = tessagraph_core::suspect::suspects(&p);
    if as_json {
        let out: Vec<_> = rows
            .iter()
            .map(|s| serde_json::json!({"id": s.id, "kind": s.kind, "title": s.title, "reasons": s.reasons}))
            .collect();
        println!("{}", serde_json::to_string_pretty(&out)?);
        report_unrecorded(&p);
        return Ok(());
    }
    if rows.is_empty() {
        println!("no suspect artefact");
        report_unrecorded(&p);
        return Ok(());
    }
    for s in &rows {
        println!(
            "{:<14} {:<10} {} — {}",
            s.id,
            s.kind,
            s.title,
            s.reasons.join(" ; ")
        );
    }
    println!("\n{} suspect artefact(s)", rows.len());
    report_unrecorded(&p);
    Ok(())
}

/// Links that the answer says nothing about. On the error output: the JSON of
/// the standard output stays readable by a program.
fn report_unrecorded(p: &tessagraph_core::store::Project) {
    let open = tessagraph_core::suspect::unrecorded(p);
    if open.files > 0 {
        eprintln!(
            "{} link(s) not checked: nothing says which content of the target was accepted. \
             Review them, then run `tessagraph links accept --missing`",
            open.files
        );
    }
    if open.tables > 0 {
        eprintln!(
            "{} link(s) of tables/ not checked: a table has no place for the accepted content",
            open.tables
        );
    }
}

fn accept_links(
    root: &std::path::Path,
    from: Option<&str>,
    to: Option<&str>,
    missing: bool,
) -> anyhow::Result<()> {
    let _lock = Project::lock(root)?;
    let p = Project::load(root)?;
    let sources: Vec<&ac::WorkItem> = match from {
        Some(id) => vec![p.get(id)?],
        None => p.items.values().filter(|i| !i.table).collect(),
    };
    if let (Some(from), Some(to)) = (from, to) {
        if !p.get(from)?.links.iter().any(|l| l.to == to) {
            bail!("`{from}` has no link to `{to}`");
        }
    }
    let (mut links, mut objects) = (0, 0);
    for source in sources {
        let mut item = source.clone();
        let changed = tessagraph_core::suspect::accept(&p, &mut item, |l| {
            to.is_none_or(|to| l.to == to) && !(missing && l.accepted.is_some())
        });
        if changed == 0 {
            continue;
        }
        // The first record completes the file; a later one is a decision.
        if !missing {
            item.revision += 1;
        }
        p.save(&item)?;
        links += changed;
        objects += 1;
    }
    println!("{links} link(s) accepted in {objects} object(s)");
    Ok(())
}

fn cmd_links(root: &std::path::Path, action: LinksCmd) -> anyhow::Result<()> {
    match action {
        LinksCmd::Accept { from, to, missing } => accept_links(root, from.as_deref(), to.as_deref(), missing),
        LinksCmd::Check => {
            let p = tessagraph_core::store::Project::load(root)?;
            let rows = tessagraph_core::validate::check_links(&p);
            for (id, msg) in &rows {
                println!("{:<12} {}", id, msg);
            }
            println!("\n{} link metamodel deviation(s)", rows.len());
            if !rows.is_empty() {
                std::process::exit(1);
            }
            Ok(())
        }
    }
}

// ============================================================================
// Unit tests — pure CLI plumbing functions (no I/O, no network).
// ============================================================================
#[cfg(test)]
mod plomberie_tests {
    use super::*;

    #[test]
    fn cle_derivee_du_nom_de_projet() {
        // First alphanumeric characters, uppercased.
        assert_eq!(derive_key("Braking system"), "BRAK");
        assert_eq!(derive_key("ab"), "AB");
        // Fallback to "PRJ" when the name yields no letters.
        assert_eq!(derive_key("!!!"), "PRJ");
        assert_eq!(derive_key(""), "PRJ");
    }

    #[test]
    fn date_iso_bien_formee() {
        // today_iso mirrors civil_from_days: YYYY-MM-DD, dependency-free.
        let d = today_iso();
        assert_eq!(d.len(), 10, "{d}");
        let b = d.as_bytes();
        assert_eq!(b[4], b'-', "{d}");
        assert_eq!(b[7], b'-', "{d}");
        assert!(b.iter().all(|c| c.is_ascii_digit() || *c == b'-'), "{d}");
    }
}
