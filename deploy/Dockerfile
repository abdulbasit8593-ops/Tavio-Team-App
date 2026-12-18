# The team server of version 2: only takes-server is built. The desktop app, the stand-in API and ffmpeg are not in
# the image (since version 2 the laptops do the making; the server runs no ffmpeg).
# Build from the code folder:  docker build -f deploy/Dockerfile -t tavio-server .
# It needs BuildKit (the docker-buildx package): the two cache folders below keep what was compiled, so a later build
# compiles only what changed.

# The same Rust as on the build computer (1.96). Debian 12 here and in the second part: they must match.
FROM rust:1.96-bookworm AS build
WORKDIR /src
# How many things are compiled at once. deploy/setup.sh sets 1 on a machine with little memory.
ARG CARGO_BUILD_JOBS=2
ENV CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS}
# The whole code folder: cargo reads every crate's Cargo.toml, and compiles only takes-server and what it uses.
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p takes-server \
 && cp target/release/takes-server /takes-server

FROM debian:bookworm-slim
# libssl3 and ca-certificates: the server's https calls (Google, the key guard, the APIs' balance and model lists)
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates libssl3 \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 10001 --home-dir /nonexistent --shell /usr/sbin/nologin takes \
 && mkdir -p /data/media /data/releases \
 && chown -R takes:takes /data
COPY --from=build /takes-server /usr/local/bin/takes-server
USER takes
ENV TAKES_MEDIA_DIR=/data/media
VOLUME /data/media
EXPOSE 8787
ENTRYPOINT ["takes-server", "serve"]
