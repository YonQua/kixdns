FROM rust:1.100.1-bookworm@sha256:e8e9a26557403bec5a37ba8b0c3f57ec0992f984ade7dee820071ab418a86b85 AS build
RUN apt-get update && apt-get install -y --no-install-recommends musl-tools cmake clang && rm -rf /var/lib/apt/lists/*
WORKDIR /build
COPY Cargo.toml Cargo.lock LICENSE ./
COPY src ./src
COPY tests ./tests
COPY config ./config
RUN cargo test --locked --lib -- --test-threads=1
RUN target="$(uname -m)-unknown-linux-musl" && rustup target add "$target" && \
    cargo build --locked --release --target "$target" --bin kixdns && \
    cp "target/$target/release/kixdns" /kixdns && /kixdns --version

FROM scratch
LABEL org.opencontainers.image.source="https://github.com/YonQua/kixdns" \
      org.opencontainers.image.licenses="GPL-3.0-only"
COPY --from=build /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/
COPY --from=build /build/LICENSE /LICENSE
COPY --from=build /kixdns /usr/bin/kixdns
WORKDIR /etc/kixdns
USER 65532:65532
EXPOSE 5353/udp 5353/tcp
ENTRYPOINT ["/usr/bin/kixdns"]
CMD ["run","-c","pipeline.json"]
