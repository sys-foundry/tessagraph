# Contributing to Tessagraph

Bug reports, ideas, documentation and code are welcome.

## Report a problem

Search the [issues](https://github.com/sys-foundry/tessagraph/issues) first, then
open a new one with the version (`tessagraph --version`), what you did, what you
expected and what happened. A small project that shows the problem helps a lot.
Remove confidential data from it.

Report a security flaw in private: see [SECURITY.md](SECURITY.md).

## Propose a change

For anything larger than a small fix, open an issue first, so that we agree on
the goal before you spend time on it.

1. Fork the repository and create a branch.
2. Make one change per pull request. Documentation, CI and dependency updates
   are separate pull requests.
3. Add a test that fails without your change.
4. Update the documentation when behaviour changes, and add a line to the
   [changelog](CHANGELOG.md).
5. Run the checks below, then open the pull request.

Pull requests are merged by squash once the CI is green and the review is done.
Nobody pushes directly to `main`.

## Set up

You need git, a C compiler, `pkg-config`, the OpenSSL headers, current stable Rust
and Node.js 22. Some tests print real PDF files, so they also need Typst:

```bash
rustup component add rustfmt clippy
bash scripts/build-web.sh                  # web interface and program
bash scripts/fetch-typst.sh target/typst   # the Typst version used by the CI
export PATH="$PWD/target/typst:$PATH"
```

## Check your change

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --workspace
cd web && npm test
```

`scripts/ci.sh` runs the same steps as the pipeline, and more.
[Continuous integration](docs/ci.md) describes each one.

## Rules for the code

- No `unsafe` code: the compiler refuses it in the whole workspace.
- No `unwrap`, `expect`, `panic` or unchecked indexing outside tests.
- A new direct dependency needs an accepted licence (`deny.toml`) and a line in
  [Rust code security](docs/rust-security.md#7-validated-direct-dependencies).
- Read [Architecture](docs/ARCHITECTURE.md) before a structural change.

## Rules for the text

Documentation, code comments and interface text are in English. Show commands
that you have run. State a limit rather than leave it for the reader to find.

A workflow checks the links of every Markdown file. To run it locally with
[lychee](https://github.com/lycheeverse/lychee):

```bash
lychee --config lychee.toml .
```

## Licence

Unless you state otherwise, any contribution that you intentionally submit for
inclusion in Tessagraph is dual licensed under [MIT](LICENSE) and
[Apache-2.0](LICENSE-APACHE), without additional terms.
