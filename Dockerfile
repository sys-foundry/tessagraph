# Container image of Tessagraph: the Debian package on a hardened Debian 13 base.
#
# Put one tessagraph_<version>_amd64.deb next to this file, from a release or
# from scripts/build-deb.sh, then:
#
#   docker build --platform linux/amd64 -t tessagraph .
#
# How to run it: docs/docker.md

# Unpack the packages: nothing is installed, no maintainer script runs.
FROM debian:13-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979 AS files
SHELL ["/bin/bash", "-euo", "pipefail", "-c"]
WORKDIR /packages

# - git reads the history. Only the program itself: its scripts and its access
#   to remote servers would bring a shell, Perl and curl.
# - tini forwards the stop signal, which a program running as PID 1 ignores.
RUN --mount=type=bind,target=/context <<'END'
apt-get update
apt-get download git libpcre2-8-0 tini
cp /context/tessagraph_*_amd64.deb .
mkdir -p /unpacked /owned/{data,project,projects} /image/{etc,usr/bin,usr/share/git-core,var/lib/dpkg/status.d}
for deb in *.deb; do
  name="$(dpkg-deb --field "$deb" Package)"
  dpkg-deb --extract "$deb" "/unpacked/$name"
  # The base image lists its packages in this folder: scanners read it.
  dpkg-deb --field "$deb" > "/image/var/lib/dpkg/status.d/$name"
  install -Dm644 {"/unpacked/$name",/image}"/usr/share/doc/$name/copyright"
done
cp -a /unpacked/{tessagraph,libpcre2-8-0}/. /image/
cp -a /unpacked/git/usr/bin/git /unpacked/tini/usr/bin/tini-static /image/usr/bin/
cp -a /unpacked/git/usr/share/git-core/templates /image/usr/share/git-core/
END
COPY <<END /image/etc/gitconfig
# The mounted files often belong to another user than the one in the container:
# without this, git refuses to read their history.
[safe]
	directory = /project
	directory = /projects/*
END

# Hardened base: Debian 13 packages without shell nor package manager.
FROM gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd

LABEL org.opencontainers.image.title="Tessagraph" \
      org.opencontainers.image.description="Requirements management and traceability, with git as the database" \
      org.opencontainers.image.source="https://github.com/sys-foundry/tessagraph" \
      org.opencontainers.image.documentation="https://github.com/sys-foundry/tessagraph/blob/main/docs/docker.md" \
      org.opencontainers.image.licenses="MIT OR Apache-2.0"

COPY --from=files /image/ /
COPY --from=files --chown=65532:65532 /owned/ /

# Any user can run the image (--user): /tmp is the only home that all can write.
ENV HOME=/tmp
# The hooks of a mounted repository do not run in the container. A setting in
# /etc/gitconfig would not do: the one of the repository would win.
ENV GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=core.hooksPath GIT_CONFIG_VALUE_0=/dev/null
USER 65532:65532
WORKDIR /project

# No EXPOSE: `docker run -P` would publish the server on every address of the
# host, and a server for one person has no accounts.
ENTRYPOINT ["/usr/bin/tini-static", "--", "tessagraph"]

# Inside the container, 127.0.0.1 cannot be reached from the host. As it is, this
# command refuses to start: whoever runs the image chooses between `--accounts`
# and `--no-auth`.
CMD ["serve", "--host", "0.0.0.0"]
