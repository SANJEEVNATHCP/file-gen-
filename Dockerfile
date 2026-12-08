FROM rust:1.86-slim-bookworm AS builder
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release --locked

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=builder /app/target/release/filework-backend /usr/local/bin/filework-backend
COPY design ./design
RUN mkdir -p /data/filework
ENV FILEWORK_BIND_ADDR=0.0.0.0:3000
ENV FILEWORK_STORAGE_ROOT=/data/filework
ENV FILEWORK_ARTIFACT_TTL_SECONDS=1800
ENV FILEWORK_CLEANUP_INTERVAL_SECONDS=60
EXPOSE 3000
CMD ["filework-backend"]
