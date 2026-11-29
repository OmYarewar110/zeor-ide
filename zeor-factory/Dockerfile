# Headless Linux/Docker image for zeor-factory (Track 1: Coding Task Factory)
FROM rust:1.85-bookworm AS builder

WORKDIR /workspace
COPY src-tauri/zeor-core ./src-tauri/zeor-core
COPY zeor-factory ./zeor-factory

RUN cargo build --manifest-path zeor-factory/Cargo.toml --release

FROM python:3.11-slim-bookworm

RUN apt-get update && apt-get install -y --no-install-recommends \
    git \
    curl \
    ca-certificates \
    nodejs \
    npm \
    cmake \
    g++ \
    make \
    ninja-build \
    && npm install -g pnpm@9 \
    && pip install --no-cache-dir pytest \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /workspace/zeor-factory/target/release/zeor-factory /usr/local/bin/zeor-factory

WORKDIR /work
ENTRYPOINT ["zeor-factory"]
CMD ["--help"]
