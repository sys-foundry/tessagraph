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
| Latest 0.1 release | Yes |
| Older releases | No: update to the latest one |

## Scope

In scope: the `tessagraph-*` crates, the web interface and the Debian package.

`crates/tiny_http` is a copy of a third-party library. Report a flaw there too if
it affects Tessagraph.

## Known limits

These are documented limits of version 0.1, not vulnerabilities:

- The web server has no authentication and no access rights. It listens on
  `127.0.0.1` by default and refuses requests from other sites. See
  [Exposing the server](docs/user-manual.md#exposing-the-server).
- The seal of a review file relies on a key kept on disk (HMAC-SHA256). It is not
  a qualified electronic signature.
- Some of the cryptography is not aligned with CNSA 2.0 yet:
  [Cryptography](docs/cryptography.md) says what, and why.

[Rust code security](docs/rust-security.md) describes the rules that the code
follows.
