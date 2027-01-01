# Cryptography

Tessagraph follows the
[CNSA 2.0 suite](https://en.wikipedia.org/wiki/Commercial_National_Security_Algorithm_Suite)
of the NSA, meant to resist quantum computers: AES-256, ML-KEM-1024, ML-DSA-87,
SHA-384 or SHA-512. This page lists what the program uses, what is not aligned yet
and why, and how to set up the services around it.

This is a choice of algorithms. Tessagraph is not certified, and neither are the
libraries it uses.

## Hybrid key exchange

A hybrid exchange combines a post-quantum algorithm with a classical one: an
attacker has to break both. It is the choice of this project. The strict CNSA 2.0
[profile for TLS](https://www.ietf.org/archive/id/draft-becker-cnsa2-tls-profile-06.html)
asks for ML-KEM-1024 alone, which web browsers do not offer.

| Name in TLS | Content | Level |
|---|---|---|
| `SecP384r1MLKEM1024` | ML-KEM-1024 and P-384 | The parameters of CNSA 2.0, in hybrid form |
| `X25519MLKEM768` | ML-KEM-768 and X25519 | Resists quantum computers, below the CNSA 2.0 parameters. The one that current browsers use |
| `P-384` (`secp384r1`) | Classical only | CNSA 1.0: a recorded connection could be read later with a quantum computer |

## What Tessagraph uses

| Where | Algorithm | CNSA 2.0 |
|---|---|---|
| Baselines | SHA-384. Those of 0.1, in SHA-256, can still be verified | Yes |
| Index and history | SHA-384 | Yes |
| Passwords of local accounts | PBKDF2-HMAC-SHA-512, 220,000 rounds, 256 bits of random salt | Yes: it rests on SHA-512 alone |
| Sessions, API tokens, invitations | 256 random bits, kept as a SHA-384 digest | Yes |
| Journal of the server | Chain of SHA-384 digests, without a key | Yes |
| Connection to the identity provider | TLS 1.2 or later. Key exchanges in this order: `SecP384r1MLKEM1024`, `X25519MLKEM768`, P-384, X25519, P-256 | Hybrid, if the provider accepts it |
| Identity sent by the provider (ID token) | The signature that the provider chooses: ES384, ES256, EdDSA or RSA | No, see below |
| Seal of a review file | HMAC-SHA-384 with a key of 256 bits, over a SHA-384 digest. Those of 0.1, in SHA-256, can still be verified | Yes |
| Text accepted by a link, text of a decision | SHA-384 | Yes |
| Connection to PostgreSQL | TLS 1.2 or later. Key exchanges in this order: `SecP384r1MLKEM1024`, `X25519MLKEM768`, P-384, P-521, X25519, P-256 | Hybrid, if [the server is set up for it](#postgresql) |
| Web server | None: it speaks HTTP, on `127.0.0.1` by default | Depends on [the reverse proxy](#web-server) |
| Files and databases on disk | Not encrypted by Tessagraph | Depends on [the disk](#data-on-disk) |
| Release files | SHA-512 checksums, signed twice: ML-DSA-87 and ECDSA P-384. See [Check a download](user-manual.md#check-a-download) | Hybrid, from 0.2.0 |
| Git repository | SHA-1 by default, chosen by git | No, see below |

Two kinds of digests are not security measures: the ones that tell the server that
a file has changed, and the checksums inside compressed files.

## What depends on others

- **Git.** A repository can use SHA-256, which is not in CNSA 2.0 either; git has
  nothing stronger. A baseline adds its own SHA-384 digests, so a change of
  content shows even if the digests of git were forged.
- **Certificates.** Public authorities do not issue ML-DSA certificates for web
  sites yet. Use ECDSA P-384. Inside an organisation, a private authority can
  already sign with ML-DSA-87 for PostgreSQL.
- **Identity providers.** Kanidm signs in ES256, which CNSA 2.0 does not accept,
  and the library used here does not know ML-DSA yet. Tessagraph receives the
  token straight from the provider, over TLS and never through the browser, so a
  forged signature is not enough to get in. The SHA-256 of PKCE is fixed by the
  standard; it protects a secret that lives for a few minutes.
- **PostgreSQL passwords.** The protocol uses SCRAM-SHA-256. Client certificates
  avoid it.
- **Build tools.** cargo and container registries check their downloads with
  SHA-256.

## PostgreSQL

The hybrid exchange needs OpenSSL 3.5 or later on both sides, as in Debian 13. By
default, PostgreSQL 18 accepts classical exchanges only. In `postgresql.conf`:

```ini
ssl = on
ssl_min_protocol_version = 'TLSv1.3'
ssl_groups = 'SecP384r1MLKEM1024:X25519MLKEM768:secp384r1'
```

To refuse everything but the CNSA 2.0 parameters, keep `SecP384r1MLKEM1024` alone:
Tessagraph connects, and older clients no longer do.

PostgreSQL 17 and earlier have no hybrid exchange: their setting, `ssl_ecdh_curve`,
takes one classical curve. Use `ssl_ecdh_curve = 'secp384r1'`.

## Web server

Tessagraph has no TLS of its own. As soon as the server is used from another
machine, put a reverse proxy in front of it: it holds the certificate, and it
receives security updates without waiting for a version of Tessagraph.

This configuration is for nginx with OpenSSL 3.5 or later, as in Debian 13:

```nginx
server {
    listen 443 ssl;
    server_name alm.example.org;

    # An ECDSA P-384 certificate.
    ssl_certificate     /etc/ssl/alm/fullchain.pem;
    ssl_certificate_key /etc/ssl/alm/key.pem;

    ssl_protocols TLSv1.3;
    ssl_conf_command Ciphersuites TLS_AES_256_GCM_SHA384;
    ssl_ecdh_curve SecP384r1MLKEM1024:X25519MLKEM768:secp384r1;

    location / {
        proxy_pass http://127.0.0.1:7801;
        # The largest request Tessagraph accepts; nginx stops at 1 MB by default.
        client_max_body_size 32m;
        proxy_set_header Host $http_host;
        proxy_http_version 1.1;
        # Live updates of the page.
        proxy_buffering off;
        proxy_read_timeout 1h;
    }
}
```

Then start the server with [accounts](accounts.md) and the public address:

```bash
tessagraph serve --accounts /srv/tessagraph/accounts.sqlite --allow-host https://alm.example.org
```

Current browsers connect with `X25519MLKEM768`. To see what your server
negotiates, with OpenSSL 3.5 or later:

```bash
openssl s_client -connect alm.example.org:443 \
  -groups SecP384r1MLKEM1024:X25519MLKEM768 < /dev/null | grep Negotiated
```

If the proxy is on another machine, the connection between the two is not
encrypted: use a private network or an encrypted tunnel.

## Data on disk

Objects, index, accounts and keys are ordinary files, protected by the permissions of the
system. Encrypt the disk with AES-256, for example with LUKS.

**This command erases access to everything already on the device.** Use an empty
device, or back up its data first:

```bash
cryptsetup luksFormat --cipher aes-xts-plain64 --key-size 512 /dev/<disk>
```

XTS uses two keys, so 512 bits here means AES-256. Then open the device with
`cryptsetup open` and create a file system in it.
