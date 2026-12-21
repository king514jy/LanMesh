# Multi-stage Docker build for LanMesh Daemon (Headless NAS & Server)
FROM rust:1.80-slim as builder

WORKDIR /usr/src/lan-mesh

# Install build dependencies
RUN apt-get update && apt-get install -y --no-install-recommends \
    pkg-config \
    libssl-dev \
    && rm -rf /var/lib/apt/lists/*

# Copy workspace sources
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates

# Build release binary
RUN cargo build --release --bin lan-mesh-daemon

# Runtime image
FROM debian:bookworm-slim

WORKDIR /app

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    && rm -rf /var/lib/apt/lists/*

# Copy compiled binary from builder stage
COPY --from=builder /usr/src/lan-mesh/target/release/lan-mesh-daemon /usr/local/bin/lan-mesh-daemon

# Create data directory
VOLUME ["/data"]

# Default HTTP/WebSocket port
EXPOSE 16850

ENTRYPOINT ["lan-mesh-daemon"]
CMD ["--data-dir", "/data", "--port", "16850", "--host", "0.0.0.0"]
