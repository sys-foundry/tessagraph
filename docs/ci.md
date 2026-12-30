# Continuous integration

## The pipeline

One workflow runs the gate: `.github/workflows/ci.yml`, job `quality`, on
pushes to `main` and on every pull request targeting `main`. Its steps run
inline — the YAML is the definition. `scripts/ci.sh` mirrors the same stage
order for local runs; the workflow does **not** call it, so the two are kept
in sync by hand.

| Step | Command | What it catches |
|---|---|---|
| Frontend | `bash scripts/build-web.sh`, then `cd web && npm test` | a bundle that does not build; store and API-layer regressions (Vitest) |
| Format | `cargo fmt --all -- --check` | unnormalized style (noise in review diffs) |
| Lint | `cargo clippy --all-targets -- -D warnings` | logic errors and suspicious patterns, tests included; `unwrap` / `expect` / `panic` / indexing and unchecked arithmetic are denied crate-wide |
| Tests | `cargo test --workspace` | unit and integration: the real binary on real temporary repositories, real Typst compiles, `PgStore` against a CI `postgres:16` service |
| Security audit | `cargo audit` (RustSec) | known vulnerabilities in dependencies |
| Licences and dependencies | `cargo-deny` (EmbarkStudios action) | licence allowlist, advisories, bans, wildcard and unpinned git dependencies |
| Coverage | `cargo llvm-cov --workspace --lcov --output-path lcov.info` | coverage report handed to SonarCloud |
| SonarCloud | `SonarSource/sonarqube-scan-action` | static analysis and PR decoration for project `sys-foundry_tessagraph`; the quality gate is published on the pull request (the job does not wait for it) |

Merge policy: squash is the only merge method, auto-merge fires once the job
is green, the branch is deleted after merge, and direct pushes to `main` are
refused.

## The other workflows

| Workflow | Trigger | Purpose |
|---|---|---|
| `release-deb.yml` | every `v*` tag push, `workflow_dispatch` on an existing tag, and every pull request | builds `tessagraph_<version>_amd64.deb` in a Debian 13 container (`scripts/build-deb.sh`), installs and uses it in a clean one (`scripts/test-deb.sh`), then attaches it and its `SHA512SUMS` to the GitHub release; on a pull request it builds and tests without publishing |
| `scorecard.yml` | push to `main`, weekly (Tuesday 04:23 UTC) | OpenSSF supply-chain score |
| `coderabbit-trigger.yml` | `workflow_dispatch` | posts a CodeRabbit review command on a pull request |

## Running it locally

```bash
scripts/ci.sh --list             # list the stages
scripts/ci.sh                    # everything
scripts/ci.sh unit integration   # only these
```

Stages: `web fmt clippy unit integration functional security fuzz package`.
Three of them are **not** part of the GitHub job and exist for local
confidence:

- `functional` — `tests/functional.sh`: a project created from scratch, a real
  server, an API suite and a UI Playwright suite. The harness needs Playwright;
  it reports `SKIP` instead of faking a pass when the dependency is absent.
- `fuzz` — `cargo test -p tessagraph-core --test fuzz_md`: Markdown parser
  invariants (panics, non-determinism, unbounded growth). The stable version
  checks the same invariants as the libFuzzer target in `fuzz/`, which needs
  nightly.
- `package` — builds the shippable archive.

## SQLite and PostgreSQL parity

`tests/parite_pg.py` compares the ids returned by both engines on the same
corpus. Without `DATABASE_URL` it **skips itself explicitly** (exit 0 plus
`SKIP`): a test that claims to pass while checking nothing is worse than an
absent test.

```bash
DATABASE_URL='postgres://u:p@host/db?sslmode=require' python3 tests/parite_pg.py --root . --limit 1000
```

## Machine prerequisites

```bash
rustup component add rustfmt clippy   # not in the default toolchain
cargo install cargo-audit cargo-deny cargo-llvm-cov --locked
pip install playwright && python -m playwright install --with-deps chromium
```

Without `rustfmt`, the `fmt` stage fails — by design: a stage that cannot run
is not a green stage.
