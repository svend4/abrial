FROM rust:1.96.1-bookworm AS builder
WORKDIR /app
COPY . .
RUN cargo build --locked --release --bin server

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
COPY --from=builder /app/target/release/server /usr/local/bin/abrial-api
USER 65534:65534
ENV API_HOST=0.0.0.0 API_PORT=8000
EXPOSE 8000
HEALTHCHECK --interval=5s --timeout=3s --start-period=20s --retries=12 \
  CMD curl --fail --silent --max-time 2 http://127.0.0.1:${API_PORT}/api/v1/health || exit 1
ENTRYPOINT ["/usr/local/bin/abrial-api"]
