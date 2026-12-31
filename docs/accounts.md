# Accounts, roles and journal

One person on one machine needs nothing of this: `tessagraph serve` works without
accounts. As soon as others can reach the server, it asks people to sign in,
gives each of them a role per project, and keeps a journal of what they do.

## Start a server with accounts

Create the accounts file with the first administrator. Keep the file outside your
projects: it holds password hashes and must never enter a repository.

```bash
tessagraph account --accounts /srv/tessagraph/accounts.sqlite add alice --admin \
  --url https://alm.example.org
```

The command prints a link, for later. Give a role in a project, named by its
folder, and start the server:

```bash
tessagraph account --accounts /srv/tessagraph/accounts.sqlite grant alice brakes admin
tessagraph serve --projects-dir /srv/tessagraph/projects \
  --accounts /srv/tessagraph/accounts.sqlite --allow-host alm.example.org
```

Now the person opens the link and chooses a password. The link works once, for 72
hours.

The server speaks HTTP: put a reverse proxy that provides HTTPS in front of it,
as in this [example for nginx](cryptography.md#web-server).
The first `--allow-host` is the public address; with `https://`, browsers send the
session through HTTPS only.

You can run `tessagraph account` while the server is running.

## In the web interface

Once the first administrator exists, the rest can be done in **Administration**, at
the bottom of the menu. Without the right to administer, open the account menu, at the
top right, then **Access tokens for scripts…**:

| Page | Who sees it | What it does |
|---|---|---|
| People | Server administrators | Invite someone, block an account, end its sessions, name another administrator |
| Roles | Server administrators, and administrators of a project for theirs | Give, change or take back a role |
| Journal | Server administrators | Read, filter, export as CSV, check that nothing was altered |
| My access tokens | Everyone who has a role | Create and delete [tokens for scripts](#scripts) |

These pages apply each change at once. An invitation link or a token is shown once,
until you press `Done` or reload the page: copy it first.

![Roles of a project, in the administration](images/roles.png)

## Roles

A role is given in one project, to a person or to a group. Each role includes the
previous ones; with several, the highest counts.

| Role | May |
|---|---|
| `reader` | Read, search, compare and export |
| `author` | Comment, create and change objects and documents, accept links, import Excel, use the trash |
| `reviewer` | Approve or reject, set the status `approved`, release a document, create baselines |
| `admin` | Change the workflow, the types, the templates and the presentation, and give roles in the project |

A **server administrator** manages accounts, projects and the journal. This gives
no access to what the projects hold: administrators who also work in a project
give themselves a role in it, and the journal shows it. Someone who creates a
project becomes its `admin`.

A project without a role for you does not appear, and answers like a project that
does not exist.

To refuse that people approve their own changes, add this to
`.tessagraph/config.yaml`:

```yaml
forbid_own_approval: true
```

The last person who changed the content of an object, or the structure of a
document, then cannot approve it, and nobody can change and approve in one step.
An Excel import cannot bring objects that are already approved.

## Sign in with your organisation account

Tessagraph accepts any identity provider that follows OpenID Connect. People then
use the password and the second factor of the organisation, and groups come from
there. Local accounts still work beside it: keep one, for the day when the
provider does not answer.

An account appears at the first sign-in. It has no role until you give one, to the
person or to a group:

```bash
tessagraph account --accounts accounts.sqlite grant reviewers brakes reviewer --group
```

Someone who already has a local account with the same login is refused: the two may
be different people. Groups are read at each sign-in, so a change in the provider
takes effect at the next one, within 8 hours. To end sessions at once, block the
account with `tessagraph account disable`.

### With Kanidm

Tested with Kanidm 1.12.4. Declare Tessagraph in Kanidm:

```bash
kanidm group create tessagraph_users
kanidm group add-members tessagraph_users alice
kanidm system oauth2 create tessagraph "Tessagraph" https://alm.example.org
kanidm system oauth2 add-redirect-url tessagraph \
  https://alm.example.org/api/auth/oidc/callback
kanidm system oauth2 update-scope-map tessagraph tessagraph_users \
  openid profile groups_name
kanidm system oauth2 prefer-short-username tessagraph
kanidm system oauth2 show-basic-secret tessagraph > /srv/tessagraph/oidc.secret
```

Then start the server with:

```bash
tessagraph serve --projects-dir /srv/tessagraph/projects \
  --accounts /srv/tessagraph/accounts.sqlite --allow-host alm.example.org \
  --oidc-issuer https://idm.example.org/oauth2/openid/tessagraph \
  --oidc-client-id tessagraph \
  --oidc-client-secret-file /srv/tessagraph/oidc.secret \
  --oidc-scope groups_name
```

### With another provider

Register a confidential web client with the authorization code flow and the
address `https://<your server>/api/auth/oidc/callback`. The options are:

| Option | Meaning |
|---|---|
| `--oidc-issuer` | Address of the provider, exactly as its discovery document names it |
| `--oidc-client-id` | Name of this server at the provider |
| `--oidc-client-secret-file` | File that holds the client secret |
| `--oidc-scope` | Scope asked on top of `openid` and `profile`; repeatable |
| `--oidc-groups-claim` | Claim that lists the groups; `groups` by default |

The login is the `preferred_username`. If the provider uses a private certificate
authority, name its file in the `SSL_CERT_FILE` environment variable.

## Scripts

Someone who signed in can create a token for a script: one project, a role that is
never higher than their own, and at most 366 days: in the account menu, **Access tokens for scripts…**, or with the
API. `POST /api/auth/tokens` with
`{"name": "ci", "project": "brakes", "role": "reader", "days": 90}` answers with
the token, shown once. The script sends it with each request:

```bash
curl -H "Authorization: Bearer $TOKEN" https://alm.example.org/api/p/brakes/items
```

A role that its owner has through a group of the identity provider works in a
token for 7 days after the owner last signed in. For a script that runs without
them, give the role to the person directly.

## Journal

The journal records sign-ins, failed sign-ins, changes to accounts and roles, each
change in a project and each refusal: who, what, when, with which result. It does
not record what people read. While a login has to wait after too many failures,
and for sign-ins that the identity provider refuses, it records at most 60
refusals a minute: otherwise a stranger could fill the disk.

```bash
tessagraph account --accounts accounts.sqlite journal            # the last 50 entries
tessagraph account --accounts accounts.sqlite journal --csv      # everything
tessagraph account --accounts accounts.sqlite journal --verify
```

Entries are only added, and each one holds a SHA-384 fingerprint of the one
before, so `--verify` finds an entry that was changed or removed. Somebody who
controls the machine could still rewrite the whole journal or cut its end: note
the last fingerprint elsewhere from time to time, and compare.

## Limits

- Roles protect the web interface and its API. Whoever can read the folder or the
  git repository of a project can read all of it: manage that access separately.
- A session lasts 8 hours at most.
- Passwords have 12 characters or more. After repeated failures, the server makes
  the next attempts wait.
- Local accounts have no second factor: for that, use an identity provider.
- Passwords are kept with PBKDF2-HMAC-SHA-512. Connections to the provider prefer
  a hybrid key exchange (ML-KEM-1024 with P-384), but Kanidm signs its answers
  with ES256, which CNSA 2.0 does not accept. See [Cryptography](cryptography.md).

## Command reference

`tessagraph account --accounts <FILE> …`

| Command | Effect |
|---|---|
| `add <login> [--name] [--admin] [--url]` | Create an account and print its invitation link |
| `invite <login> [--url]` | Print a new link, for a forgotten password |
| `list` | List the accounts |
| `disable <login>`, `enable <login>` | Block an account and end its sessions, or let it in again |
| `admin <login> [--remove]` | Make someone a server administrator, or take it back |
| `grant <who> <project> <role> [--group]` | Give a role |
| `revoke <who> <project> [--group]` | Take it back |
| `roles <project>` | List the roles of a project |
| `journal [--limit N] [--csv] [--verify]` | Read or check the journal |
