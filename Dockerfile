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
        target/wasm32-unknown-unknown/release/arena.wasm

FROM nginx:1.27-alpine

COPY nginx.conf /etc/nginx/conf.d/default.conf
COPY web /usr/share/nginx/html
COPY assets /usr/share/nginx/html/assets
COPY --from=builder /out/pkg /usr/share/nginx/html/pkg

EXPOSE 8080
CMD ["nginx", "-g", "daemon off;"]
