# syntax=docker/dockerfile:1

FROM rust:1-slim-bookworm AS builder
WORKDIR /app

RUN apt-get update && apt-get install -y --no-install-recommends \
    git ca-certificates pkg-config \
    && rm -rf /var/lib/apt/lists/*

COPY Cargo.toml Cargo.lock* ./
COPY crates ./crates
COPY web ./web
COPY docs ./docs

RUN cargo build --release --bin khmer-tinyasr

FROM debian:bookworm-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY --from=builder /app/target/release/khmer-tinyasr /usr/local/bin/khmer-tinyasr

ENV KHMER_TINYASR_HOST=0.0.0.0
ENV KHMER_TINYASR_PORT=8000
ENV KHMER_TINYASR_MODEL_DIR=/models
ENV KHMER_TINYASR_THREADS=4

VOLUME ["/models"]
EXPOSE 8000

ENTRYPOINT ["khmer-tinyasr"]
CMD ["serve"]
