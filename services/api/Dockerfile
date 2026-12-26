# syntax=docker/dockerfile:1

# =============================================================================
# Build Stage — uses rustls (no OpenSSL dev libs required) and runtime sqlx
# queries (no DATABASE_URL required at compile time).
# =============================================================================
FROM rust:1-slim-bookworm AS builder

WORKDIR /app

COPY Cargo.toml Cargo.lock* ./
COPY schemas ./schemas
COPY crates/crypto-core ./crates/crypto-core
COPY services/api ./services/api

RUN cargo build --release --bin deontology-api

# =============================================================================
# Runtime Stage — minimal non-root Debian image
# =============================================================================
FROM debian:bookworm-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home --shell /usr/sbin/nologin deontology

WORKDIR /app
COPY --from=builder /app/target/release/deontology-api /usr/local/bin/deontology-api

USER deontology

ENV API_HOST=0.0.0.0
ENV API_PORT=8080
ENV RUST_LOG=info,deontology_api=debug

EXPOSE 8080

HEALTHCHECK --interval=10s --timeout=5s --start-period=10s --retries=5 \
    CMD curl -fsS "http://127.0.0.1:${API_PORT}/health" || exit 1

ENTRYPOINT ["/usr/local/bin/deontology-api"]
