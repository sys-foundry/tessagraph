# Docker

The image holds the Debian package of the same version, Typst and git included.
Its base is a hardened Debian 13 image,
[distroless](https://github.com/GoogleContainerTools/distroless): no shell, no
package manager, no Perl, no curl. It is published with each release after 0.1.0, as
`ghcr.io/sys-foundry/tessagraph:<version>`; `latest` is the latest release.

- [Work alone](#work-alone)
- [Run a command](#run-a-command)
- [Share a server](#share-a-server)
- [Who can connect](#who-can-connect)
- [File owner](#file-owner)
- [Build the image](#build-the-image)
- [Limits](#limits)

## Work alone

Your project stays on your machine; the container works in it. From the folder
that holds `.tessagraph/`:

```bash
docker run --rm --name tessagraph --user "$(id -u):$(id -g)" \
    -p 127.0.0.1:7801:7801 -v "$PWD:/project" \
    ghcr.io/sys-foundry/tessagraph serve --host 0.0.0.0 --no-auth
```

Then open <http://localhost:7801>. To stop it, press `Ctrl+C`, or run
`docker stop tessagraph` in another terminal.

Inside the container the server listens on `0.0.0.0`, or your machine could not
reach it. Tessagraph then wants accounts; `--no-auth` says that you do without
them. This is safe only because `-p 127.0.0.1:7801:7801` keeps the port on your
machine: see [Who can connect](#who-can-connect).

The history is read only if `.git` is in the same folder as `.tessagraph/`. A
project in a subfolder of a git repository works, but without its history, even
if you mount the root of the repository.

For several projects, mount the folder that contains them on `/projects`:

```bash
docker run --rm --user "$(id -u):$(id -g)" \
    -p 127.0.0.1:7801:7801 -v "$PWD:/projects" \
    ghcr.io/sys-foundry/tessagraph \
    serve --host 0.0.0.0 --no-auth --projects-dir /projects
```

## Run a command

What follows the name of the image goes to `tessagraph`. No port is needed:

```bash
alias tg='docker run --rm --user "$(id -u):$(id -g)" -v "$PWD:/project" ghcr.io/sys-foundry/tessagraph'

tg init "My project" --key DEMO
tg new requirement "Stop within 40 m" --doc SRS -a priority=must -a verification=test
tg check --strict
tg render SRS --draft          # out/DEMO-SRS-draft.pdf, in your folder
```

Commit with git on your machine, as usual.

## Share a server

A shared server needs [accounts](accounts.md). Keep their file outside the
projects, in a folder mounted on `/data`. As the user who owns both folders,
create the first administrator:

```bash
docker run --rm --user "$(id -u):$(id -g)" -v /srv/tessagraph/data:/data \
    ghcr.io/sys-foundry/tessagraph \
    account --accounts /data/accounts.sqlite add alice --admin --url https://alm.example.org
```

Then start the server:

```bash
docker run -d --name tessagraph --restart unless-stopped --user "$(id -u):$(id -g)" \
    -p 127.0.0.1:7801:7801 \
    -v /srv/tessagraph/data:/data -v /srv/tessagraph/projects:/projects \
    ghcr.io/sys-foundry/tessagraph \
    serve --host 0.0.0.0 --projects-dir /projects \
    --accounts /data/accounts.sqlite --allow-host alm.example.org
```

The server speaks HTTP: on the same machine, put a reverse proxy that provides
HTTPS for `alm.example.org` in front of `127.0.0.1:7801`.

While it runs, manage accounts and roles from the same container:

```bash
docker exec tessagraph tessagraph account --accounts /data/accounts.sqlite grant alice brakes admin
docker exec tessagraph tessagraph account --accounts /data/accounts.sqlite journal
```

## Who can connect

The `-p` option decides who can reach the server.

- `-p 127.0.0.1:7801:7801`: your machine only. Use this one.
- `-p 7801:7801`: everybody on your network, without encryption, and Docker opens
  the port even if a firewall such as `ufw` closes it.

> [!WARNING]
> With `--no-auth`, whoever can reach the port can read and change the projects.
> Other containers on the same Docker network can reach it too.

The container needs no privilege, and no network access of its own unless you use
an identity provider. You can lock it further with these options of `docker run`:

```bash
--read-only --tmpfs /tmp --cap-drop ALL --security-opt no-new-privileges
```

## File owner

By default, the program does not run as root. Without `--user`, it runs as the user 65532 and
cannot write in a folder that belongs to somebody else. With
`--user "$(id -u):$(id -g)"`, the files it writes are yours.

git normally refuses a repository that belongs to another user. The image accepts
it for `/project` and for the folders in `/projects`, because you chose to mount
them.

## Build the image

From a [release](https://github.com/sys-foundry/tessagraph/releases), download the
package and `SHA512SUMS`. Put both at the root of a clone of this repository, next
to the [`Dockerfile`](../Dockerfile), with a single version of the package. Then:

```bash
sha512sum --check SHA512SUMS
docker build --platform linux/amd64 -t tessagraph .
```

Use `tessagraph` in place of
`ghcr.io/sys-foundry/tessagraph` in the commands above.

The image is identified in the registry by a SHA-256 digest: this is part of the
container format. The package inside is checked with SHA-512.

## Limits

- The image is for `linux/amd64` only.
- It is tested with Docker Engine on Linux. Podman, Docker without root and
  Docker Desktop are not tested.
- There is no shell: `docker exec` cannot open a terminal in the container. To
  look at your files, use your own machine.
- git works on local history only, and does not run the hooks of your repository.
- [jj](https://github.com/jj-vcs/jj) is not in the image: only git repositories
  have their history.
