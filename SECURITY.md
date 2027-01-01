# Security policy

## Report a vulnerability

Use the private form:
[report a vulnerability](https://github.com/sys-foundry/tessagraph/security/advisories/new).
Do not open a public issue for a flaw that is not fixed yet.

Tell us the version, the conditions, the steps to reproduce and the impact you
expect. We aim to acknowledge a report within 72 hours. The fix ships in a new
release, and the details are published with it.

## Supported versions

| Version | Security fixes |
|---|---|
| Latest 0.2 release | Yes |
| Older releases | No: update to the latest one |

## Scope

In scope: the `tessagraph-*` crates, the web interface, the Debian package
and the container image.

`crates/tiny_http` is a copy of a third-party library. Report a flaw there too if
it affects Tessagraph.

## Known limits

These are documented limits, not vulnerabilities:

- Roles protect the web server, not the folder or the git repository of a project.
  Without `--accounts`, the server has no authentication: it then listens on
  `127.0.0.1` only, unless `--no-auth` accepts the risk. See
  [Accounts, roles and journal](docs/accounts.md).
- The seal of a review file relies on a key kept on disk (HMAC-SHA-384). It is not
  a qualified electronic signature.
- Some of the cryptography is not aligned with CNSA 2.0 yet:
  [Cryptography](docs/cryptography.md) says what, and why.

[Rust code security](docs/rust-security.md) describes the rules that the code
follows.
