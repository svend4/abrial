# Build stage (context: ./backend)
FROM rust:1-slim-bookworm AS builder

WORKDIR /app

COPY Cargo.toml Cargo.lock ./
COPY crates ./crates

RUN cargo build --release --workspace

# Runtime stage
FROM debian:bookworm-slim

RUN useradd --create-home --shell /usr/sbin/nologin abrial \
    && mkdir -p /data/workspaces \
    && chown -R abrial:abrial /data/workspaces

WORKDIR /home/abrial
COPY --from=builder /app/target/release/abrial /usr/local/bin/abrial
COPY --from=builder /app/target/release/abrial-server /usr/local/bin/abrial-server

USER abrial

ENV API_HOST=0.0.0.0
ENV API_PORT=8000
ENV DATA_DIR=/data/workspaces

EXPOSE 8000

HEALTHCHECK --interval=15s --timeout=3s --start-period=5s --retries=3 \
  CMD ["/usr/local/bin/abrial-server", "--healthcheck", "127.0.0.1:8000"]

ENTRYPOINT ["/usr/local/bin/abrial-server"]
