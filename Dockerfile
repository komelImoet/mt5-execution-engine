FROM rust:1-slim-bookworm AS builder

WORKDIR /build
COPY . .
RUN cargo build --release --bin mt5-execution-engine

FROM debian:bookworm-slim

RUN apt-get update && apt-get install -y --no-install-recommends \
    python3 ca-certificates && \
    rm -rf /var/lib/apt/lists/*

RUN useradd --create-home appuser
USER appuser
WORKDIR /home/appuser

COPY --from=builder /build/target/release/mt5-execution-engine /usr/local/bin/
COPY --from=builder /build/sidecar/mt5_sidecar.py ./sidecar/mt5_sidecar.py

ENTRYPOINT ["mt5-execution-engine"]
