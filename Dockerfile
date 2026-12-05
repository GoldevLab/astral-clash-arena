# syntax=docker/dockerfile:1

FROM rust:1-bookworm AS builder

WORKDIR /app

RUN rustup target add wasm32-unknown-unknown \
    && cargo install wasm-bindgen-cli --version 0.2.130 --locked

COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY assets ./assets

RUN cargo build --release --target wasm32-unknown-unknown -p arena --lib \
    && mkdir -p /out/pkg \
    && wasm-bindgen --target web --no-typescript --out-dir /out/pkg \
        target/wasm32-unknown-unknown/release/arena.wasm \
    && cargo build --release -p arena-match \
    && cp target/release/arena-match /out/arena-match

# Debian final image so the glibc arena-match binary can run next to nginx.
FROM debian:bookworm-slim

RUN apt-get update \
    && apt-get install -y --no-install-recommends nginx ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && rm -f /etc/nginx/sites-enabled/default

COPY nginx.conf /etc/nginx/conf.d/default.conf
COPY docker-entrypoint.sh /docker-entrypoint.sh
RUN chmod +x /docker-entrypoint.sh
COPY web /usr/share/nginx/html
COPY assets /usr/share/nginx/html/assets
COPY --from=builder /out/pkg /usr/share/nginx/html/pkg
COPY --from=builder /out/arena-match /usr/local/bin/arena-match

ENV PORT=3001
EXPOSE 8080
CMD ["/docker-entrypoint.sh"]
