FROM rust:1.88-bookworm AS builder
WORKDIR /app

COPY Cargo.toml ./
COPY crates/sticky-protocol crates/sticky-protocol
COPY crates/sticky-relay crates/sticky-relay
COPY crates/sticky-cli crates/sticky-cli

# Build only relay and CLI (exclude desktop Tauri app in container image)
RUN sed -i '/apps\/desktop\/src-tauri/d' Cargo.toml \
    && cargo build --release -p sticky-relay -p sticky-cli

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates libssl3 \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /app/target/release/sticky-relay /usr/local/bin/sticky-relay
COPY --from=builder /app/target/release/stickypush /usr/local/bin/stickypush

ENV STICKY_BIND=0.0.0.0:17421
ENV STICKY_DATA_DIR=/data
VOLUME ["/data"]
EXPOSE 17421

ENTRYPOINT ["/usr/local/bin/sticky-relay"]
