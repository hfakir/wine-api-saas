# ---- Builder ----
FROM rust:1-bookworm AS builder
WORKDIR /app

COPY Cargo.toml Cargo.lock* ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs \
    && cargo build --release \
    && rm -rf src

COPY src ./src
RUN touch src/main.rs && cargo build --release

# ---- Runtime ----
FROM debian:bookworm-slim
RUN useradd --system --uid 10001 --no-create-home --shell /usr/sbin/nologin wine \
    && mkdir /app && chown wine:wine /app
WORKDIR /app

COPY --from=builder --chown=wine:wine /app/target/release/wine_api /usr/local/bin/wine_api

USER wine
EXPOSE 3000
CMD ["wine_api"]
