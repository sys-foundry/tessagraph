# Docker

The image holds the Debian package of the same version, Typst and git included.
Its base is a hardened Debian 13 image,
[distroless](https://github.com/GoogleContainerTools/distroless): no shell, no
package manager, no Perl, no curl. It is published with each release after 0.1.0, as
`ghcr.io/sys-foundry/tessagraph:<version>`; `latest` is the latest release.

- [Open a project](#open-a-project)
- [Run a command](#run-a-command)
- [Several projects](#several-projects)
- [Keep it private](#keep-it-private)
- [File owner](#file-owner)
- [Build the image](#build-the-image)
- [Limits](#limits)

## Open a project

Your project stays on your machine; the container works in it. From the folder
that holds `.tessagraph/`:

```bash
docker run --rm --name tessagraph --user "$(id -u):$(id -g)" \
    -p 127.0.0.1:7801:7801 -v "$PWD:/project" \
    ghcr.io/sys-foundry/tessagraph
```

Then open <http://localhost:7801>. To stop it, press `Ctrl+C`, or run
`docker stop tessagraph` in another terminal.

If the project is a subfolder of a git repository, mount the root of the
repository, otherwise its history is missing. Then name the subfolder:

```bash
docker run --rm --user "$(id -u):$(id -g)" \
    -p 127.0.0.1:7801:7801 -v "$PWD:/project" \
    ghcr.io/sys-foundry/tessagraph --root my-project serve --host 0.0.0.0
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

## Several projects

Mount the folder that contains them on `/projects`:

```bash
docker run --rm --user "$(id -u):$(id -g)" \
    -p 127.0.0.1:7801:7801 -v "$PWD:/projects" \
    ghcr.io/sys-foundry/tessagraph serve --host 0.0.0.0 --projects-dir /projects
```

## Keep it private

> [!WARNING]
> The server has **no authentication**. Whoever can reach the port can read and
> change the project.

Inside the container the server listens on `0.0.0.0`, or the host could not reach
it: this is why it prints a warning. The `-p` option decides who can connect.

- `-p 127.0.0.1:7801:7801`: your machine only. Use this one.
- `-p 7801:7801`: everybody on your network, and Docker opens the port even if a
  firewall such as `ufw` closes it.

Other containers on the same Docker network can also reach the server. To share a
project with a team, put a reverse proxy that authenticates users in front, on a
Docker network of their own, and publish the port of the proxy only. Give its
public name with `--allow-host`:
see [Exposing the server](user-manual.md#exposing-the-server).

The container needs no privilege and no network access of its own. You can lock it
further:

```bash
docker run --rm --user "$(id -u):$(id -g)" \
    --read-only --tmpfs /tmp --cap-drop ALL --security-opt no-new-privileges \
    -p 127.0.0.1:7801:7801 -v "$PWD:/project" \
    ghcr.io/sys-foundry/tessagraph
```

## File owner

By default, the program does not run as root. Without `--user`, it runs as the user 65532 and
cannot write in a folder that belongs to somebody else. With
`--user "$(id -u):$(id -g)"`, the files it writes are yours.

git normally refuses a repository that belongs to another user. The image accepts
it for `/project` and for the folders in `/projects`, because you chose to mount
them.

## Build the image

Put the package of a [release](https://github.com/sys-foundry/tessagraph/releases)
at the root of a clone of this repository, next to the
[`Dockerfile`](../Dockerfile), with a single version of it. Then:

```bash
sha512sum --check SHA512SUMS
docker build --platform linux/amd64 -t tessagraph .
```

This also works with the 0.1.0 package. Use `tessagraph` in place of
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
