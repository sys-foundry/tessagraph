# Container image of Tessagraph: the Debian package, installed on Debian 13.
#
# Put one tessagraph_<version>_amd64.deb next to this file, from a release or
# from scripts/build-deb.sh, then:
#
#   docker build --platform linux/amd64 -t tessagraph .
#
# How to run it: docs/docker.md
FROM debian:13-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979

LABEL org.opencontainers.image.title="Tessagraph" \
      org.opencontainers.image.description="Requirements management and traceability, with git as the database" \
      org.opencontainers.image.source="https://github.com/sys-foundry/tessagraph" \
      org.opencontainers.image.documentation="https://github.com/sys-foundry/tessagraph/blob/main/docs/docker.md" \
      org.opencontainers.image.licenses="MIT OR Apache-2.0"

# - The slim image drops /usr/share/doc: the licences of Tessagraph and of the
#   Typst program it carries are kept.
# - git reads the history; ca-certificates is for PostgreSQL over TLS.
# - tini forwards the stop signal, which a program running as PID 1 ignores.
RUN --mount=type=bind,target=/context \
    apt-get update \
 && apt-get install -y --no-install-recommends \
      -o DPkg::Options::=--path-include=/usr/share/doc/tessagraph/* \
      /context/tessagraph_*_amd64.deb ca-certificates git tini \
 && rm -rf /var/lib/apt/lists/* /var/cache/apt/* /var/log/apt /var/log/dpkg.log \
 && useradd --uid 1000 --user-group --no-create-home --home-dir /tmp --shell /usr/sbin/nologin tessagraph \
 && install -d -o tessagraph -g tessagraph /project /projects \
 # The mounted files often belong to another user than the one in the
 # container: without this, git refuses to read their history.
 && git config --system --add safe.directory /project \
 && git config --system --add safe.directory '/projects/*'

# Any user can run the image (--user): /tmp is the only home that all can write.
ENV HOME=/tmp
USER tessagraph
WORKDIR /project

# No EXPOSE: the server has no authentication, so `docker run -P` must not
# publish it on every address of the host.
ENTRYPOINT ["/usr/bin/tini", "--", "tessagraph"]

# Inside the container, 127.0.0.1 cannot be reached from the host. The address
# given to `docker run -p` decides who can connect: use 127.0.0.1.
CMD ["serve", "--host", "0.0.0.0"]
