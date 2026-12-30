# Roadmap

## After 0.1.0

- **Align cryptography with CNSA 2.0.** Take inventory of the cryptography
  already in the code (TLS, passwords, tokens, audit trail), then bring it in
  line with the CNSA 2.0 algorithms and their recommended parameters:
  - encryption: AES-256;
  - key establishment: ML-KEM-1024;
  - signatures: ML-DSA-87, or LMS/XMSS for software signing;
  - hashing: SHA-384 or SHA-512.
