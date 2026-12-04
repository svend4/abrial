# Build stage (context: ./backend)
FROM rust:1-slim-bookworm AS builder

WORKDIR /app

COPY Cargo.toml Cargo.lock ./
COPY crates ./crates

RUN cargo build --release --bin abrial

# Runtime stage
FROM debian:bookworm-slim

RUN useradd --create-home --shell /usr/sbin/nologin abrial

WORKDIR /home/abrial
COPY --from=builder /app/target/release/abrial /usr/local/bin/abrial

USER abrial

ENTRYPOINT ["/usr/local/bin/abrial"]
CMD ["--help"]
