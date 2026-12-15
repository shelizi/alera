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

# Opt-in PostgreSQL 17 backup variant. Use the upstream client's matching
# libpq and Debian runtime dependencies, without installing a DB server in
# the Relay image or changing the default private/hosted images.
FROM postgres:17-bookworm AS postgres-client
RUN mkdir -p /opt/alera-pg/bin /opt/alera-pg/lib \
    && cp /usr/lib/postgresql/17/bin/pg_dump /usr/lib/postgresql/17/bin/pg_restore /opt/alera-pg/bin/ \
    && cp -L "$(find /usr/lib -name libpq.so.5 -print -quit)" /opt/alera-pg/lib/libpq.so.5
FROM private AS private-postgres-backup
USER root
RUN apt-get update \
    && apt-get install --yes --no-install-recommends libpq5 libzstd1 liblz4-1 zlib1g \
    && rm -rf /var/lib/apt/lists/*
COPY --from=postgres-client /opt/alera-pg /opt/alera-pg
ENV ALERA_POSTGRES_BACKUP_BIN_DIR=/opt/alera-pg/bin LD_LIBRARY_PATH=/opt/alera-pg/lib
RUN /opt/alera-pg/bin/pg_dump --version && /opt/alera-pg/bin/pg_restore --version
USER 65532:65532

# Preserve the existing hosted deployment as the default build target.
FROM runtime AS hosted
USER 65532:65532
ENV ALERA_BIND=0.0.0.0:8080
EXPOSE 8080
