# Continuous integration

## The pipeline

The `quality` job of
[`ci.yml`](../.github/workflows/ci.yml) runs on each pull request to `main` and on
each push to `main`. `scripts/ci.sh` follows the same order on your machine. The
workflow does not call this script: change both together.

| Step | Command | What it finds |
|---|---|---|
| Frontend | `bash scripts/build-web.sh`, then `cd web && npm test` | An interface that does not build; regressions in the change queue and the API layer |
| Format | `cargo fmt --all -- --check` | Formatting differences |
| Lint | `cargo clippy --all-targets -- -D warnings` | Suspicious code; `unwrap`, `expect`, `panic` and unchecked indexing outside tests |
| Tests | `cargo test --workspace` | Regressions, with the real program on temporary projects, real PDF output and a PostgreSQL 16 server |
| Security audit | `cargo audit` (RustSec) | Known flaws in the dependencies |
| Licences and dependencies | `cargo-deny` (EmbarkStudios action) | Licences that are not accepted, unknown sources, versions left open |
| Coverage | `cargo llvm-cov --workspace --lcov --output-path lcov.info`, and `npm test -- --coverage` in `web/` | Lines that no test runs; the reports go to SonarCloud |
| SonarCloud | `SonarSource/sonarqube-scan-action` | Static analysis. The quality gate appears on the pull request, and the job does not wait for it |

A pull request is merged by squash, once its checks are green and its review
remarks are dealt with.

## The other workflows

| Workflow | Trigger | Purpose |
|---|---|---|
| `release-deb.yml` | Each `v*` tag, each pull request to `main`, or by hand | Builds the package in a Debian 13 container, installs and uses it in a clean one, then builds the container image from it and uses that too. Signs `SHA512SUMS` with the keys of the environment `release`, attaches the package, the checksums and the signatures to the release, and sends the image to `ghcr.io`. On a pull request, it does not publish. By hand, it publishes the version of `main` and creates its tag, or completes the release of an existing tag |
| `docs.yml` | Pull request that changes the documentation, and each Monday | Checks links, anchors and images |
| `scorecard.yml` | Push to `main`, and each Tuesday | Computes the OpenSSF supply-chain score |
| `coderabbit-trigger.yml` | By hand | Asks CodeRabbit to review the open pull requests |

To check the image on your machine, put a package next to the `Dockerfile`, then:

```bash
docker build -t tessagraph .
bash scripts/test-image.sh tessagraph <version>
```

### Who can download the image

For now, nobody without access to the package: GitHub creates
`ghcr.io/sys-foundry/tessagraph` as private, and the workflow never changes that.
[Docker](docker.md) therefore says to build the image.

To open it to everybody, an owner of the organization chooses **Packages** >
**tessagraph** > **Package settings** > **Change visibility**. This cannot be
undone. The documentation can then give the address of the image.

### If a release stops halfway

A published release is final: the workflow checks it and never changes it. If the
image did not reach `ghcr.io`, open the run and choose **Re-run failed jobs**: the
image that was tested is sent again. If its artifact has expired, run the workflow
by hand with the tag: the image is then built from the published package. This does
not work for 0.1.0, which has no signatures and no image.

## Run it locally

```bash
scripts/ci.sh --list             # list the stages
scripts/ci.sh                    # everything
scripts/ci.sh unit integration   # only these
```

Stages: `web fmt clippy unit integration functional security fuzz package`.
Three of them are not in the GitHub job:

- `functional`: creates a project, starts a server, then tests the API and the
  interface in a browser. Without Playwright, it reports `SKIP`.
- `fuzz`: random inputs on the Markdown converter
  (see [Fuzzing](../fuzz/README.md)).
- `package`: writes an archive of the sources next to the repository.

## Compare SQLite and PostgreSQL

`tests/parite_pg.py` checks that both engines return the same objects. Without
`DATABASE_URL`, it reports `SKIP`.

```bash
DATABASE_URL='postgres://u:p@host/db?sslmode=require' python3 tests/parite_pg.py --root . --limit 1000
```

## Programs you need

```bash
rustup component add rustfmt clippy   # not in the default toolchain
cargo install cargo-audit cargo-deny cargo-llvm-cov --locked
pip install playwright && python -m playwright install --with-deps chromium
```

PDF tests also need Typst: `bash scripts/fetch-typst.sh <folder>` downloads the
version used by the CI. Add that folder to your `PATH`.
