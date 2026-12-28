# syntax=docker/dockerfile:1
FROM rust:1.82-alpine AS builder
RUN apk add --no-cache musl-dev
WORKDIR /build
COPY probe/Cargo.toml ./Cargo.toml
COPY probe/src ./src
RUN cargo build --release && strip target/release/probe

FROM scratch
COPY --from=builder /build/target/release/probe /fixture/probe
USER 65534:65534
WORKDIR /work
ENTRYPOINT ["/fixture/probe"]
