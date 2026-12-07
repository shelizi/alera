FROM rust:1.98.0-bookworm AS build
WORKDIR /opt/alera-cloud
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY src ./src
COPY migrations ./migrations
COPY sqlite_migrations ./sqlite_migrations
COPY private_postgres_migrations ./private_postgres_migrations
RUN cargo build --release --locked

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install --yes --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /opt/alera-cloud/target/release/alera-cloud /usr/local/bin/alera-cloud
ENTRYPOINT ["/usr/local/bin/alera-cloud"]

# Explicit SQLite deployment. Keep the API on the shared namespace loopback.
FROM runtime AS private
RUN apt-get update && apt-get install --yes --no-install-recommends curl && rm -rf /var/lib/apt/lists/* && install -d -m 0700 -o 65532 -g 65532 /var/lib/alera-cloud
USER 65532:65532
ENV ALERA_BIND=127.0.0.1:6769 ALERA_SQLITE_PATH=/var/lib/alera-cloud/private.sqlite
CMD ["private", "serve"]

# Preserve the existing hosted deployment as the default build target.
FROM runtime AS hosted
USER 65532:65532
ENV ALERA_BIND=0.0.0.0:8080
EXPOSE 8080
