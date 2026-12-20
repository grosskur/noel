# Multi-stage Dockerfile sample exercising continuations, exec arrays, and heredocs.
FROM rust:1.99-alpine AS build

WORKDIR /src

ENV CARGO_NET_GIT_FETCH_WITH_CLI=true \
    RUSTFLAGS="-C target-feature=-crt-static"

COPY \
    Cargo.toml \
    Cargo.lock \
    ./

RUN apk add --no-cache \
    musl-dev \
    pkgconfig

RUN <<EOF
#!/bin/sh
  set -eu
  cargo build --release
EOF

FROM alpine:3.24

COPY --from=build /src/target/release/app /usr/local/bin/app

ENTRYPOINT [
    "/usr/local/bin/app",
    "--listen",
    "0.0.0.0:8080"
]
