# Security Policy

## Reporting a vulnerability

Use GitHub's **private vulnerability reporting**:
(do NOT open a public issue for an unpatched flaw.)

You will get an acknowledgement within 72 h; fixed versions ship as GitHub
releases with the flaw's details once the patch is published.

## Scope

- Out of scope: the vendored crate (`crates/tiny_http`) and the fuzz corpora
- In scope: every first-party crate (`tessagraph-*`) and the web UI

## Supported versions

| Version | Security fixes |
|---------|----------------|
| 0.1.x (latest release) | ✅ |
| earlier versions | ❌ — please update |
