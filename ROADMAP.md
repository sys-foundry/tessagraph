# Roadmap

This page lists the planned work, without dates. To discuss it, open an
[issue](https://github.com/sys-foundry/tessagraph/issues).

## After 0.1.0

- **Align cryptography with CNSA 2.0.** Take inventory of the cryptography
  already in the code (TLS, passwords, tokens, audit trail), then bring it in
  line with the CNSA 2.0 algorithms and their recommended parameters:
  - encryption: AES-256;
  - key establishment: ML-KEM-1024;
  - signatures: ML-DSA-87, or LMS/XMSS for software signing;
  - hashing: SHA-384 or SHA-512.

  Prefer hybrid schemes, combining a post-quantum and a classical algorithm,
  wherever relevant. This concerns key establishment (for example ML-KEM-1024
  with ECDH P-384) and signatures (for example ML-DSA-87 with ECDSA P-384).
  These pairs are examples; the final choice comes with the inventory.

## Later

In rough order of priority:

- authentication and access rights in the web server;
- use of PostgreSQL by the web server, for teams;
- exchange with other tools through ReqIF, then OSLC;
- editing an exported Excel file and importing it back over the same objects;
- richer workflows and review campaigns for each baseline;
- tools behind the automation entry point (`tessagraph mcp`).
