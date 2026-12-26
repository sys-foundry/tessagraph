# Politique de sécurité

## Signaler une vulnérabilité

Utilisez le **signalement privé de vulnérabilité** de GitHub :
https://github.com/sys-foundry/tessagraph/security/advisories/new
(N'ouvrez PAS d'issue publique pour une faille non corrigée.)

Vous recevrez un accusé de réception sous 72 h ; les versions corrigées
sortent en release GitHub avec le détail de la faille une fois le correctif
publié.

## Périmètre

- Le binaire `tessagraph` (serveur HTTP local, CLI) et ses crates `tessagraph-*`.
- Hors périmètre : les crates vendored (`crates/tiny_http`) et les corpus
  d'exemple (`examples/`, `corpora/`).

## Versions prises en charge

| Version | Corrigée en sécurité |
|---|---|
| 0.1.x (dernière release) | ✅ |
| versions antérieures | ❌ — mettez à jour |
