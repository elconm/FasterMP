# Portions ported from GotTwoApples (https://github.com/TideOPL/GotTwoApples), master/Dockerfile, by TideOPL, GPL-3.0-or-later.
# sixm-server for Linux, in a container. Build from the repository's root:
#   docker build -f apps/sixm-server/docker/Dockerfile -t sixm-server .
# or use compose.yml beside this file. HOSTING.md, "Docker", has the rest.
FROM rust:1.98.1-bookworm AS build
WORKDIR /src
COPY . .
# The commit this image is built from, for `--version`. .dockerignore keeps .git
# out of the build, so build.rs cannot ask git and would print "unknown"; pass it
# with --build-arg SIXM_GIT_COMMIT=$(git rev-parse HEAD) (the release workflow does).
ARG SIXM_GIT_COMMIT=
# The toolchain file also asks for the Windows target; this image's Rust is the same version.
RUN rm -f rust-toolchain.toml \
 && cargo build --locked --release -p sixm-server \
 && cp target/release/sixm-server /usr/local/bin/sixm-server

FROM debian:bookworm-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates tini \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 10001 --home-dir /data sixm \
 && mkdir /data && chown sixm /data
COPY --from=build /usr/local/bin/sixm-server /usr/local/bin/sixm-server
COPY apps/sixm-server/docker/entrypoint.sh /usr/local/bin/entrypoint.sh
RUN chmod 755 /usr/local/bin/entrypoint.sh
USER sixm
# `restart` in the console: a newer release goes into the volume (the image
# can't change), and the server exits for the restart policy to start it
# again. The entrypoint runs that download when it is newer than this image.
ENV SIXM_UPDATE_DIR=/data/server-update SIXM_RESTART=exit
# server.toml, admins.txt, resources/, the server's key and certificate, and
# any downloaded update: keep this volume.
WORKDIR /data
VOLUME /data
EXPOSE 30120/udp
# SIGINT is the server's clean stop: it tells the list it is gone. Any
# `docker stop` or `docker restart` sends it, not only compose.
STOPSIGNAL SIGINT
ENTRYPOINT ["/usr/bin/tini", "--", "/usr/local/bin/entrypoint.sh"]
CMD ["--config=server.toml"]
