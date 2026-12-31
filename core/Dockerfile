# Image of the Core (ADR 0014, 0017): one static program and the Web App, without root, shell or package manager. The stage `backup` is
# the image of the Backup.
# Build: docker build --build-context web=web core, for the Raspberry Pi with --platform linux/arm64. The Core delivers the
# Web App, so its image contains the build of web/. The image of the Backup does not need the build context `web`.
# The compiler runs on the architecture of the build machine and cross-compiles, never under emulation.
FROM --platform=$BUILDPLATFORM alpine:3.23 AS build
# gcc links the build scripts and macros that run on the build machine.
RUN apk add --no-cache gcc musl-dev rustup && rustup-init -y --no-modify-path --default-toolchain none
ENV PATH="/root/.cargo/bin:$PATH"
WORKDIR /source
# The only source of the toolchain version
COPY rust-toolchain.toml ./
ARG TARGETARCH
RUN case "$TARGETARCH" in \
      amd64) target=x86_64-unknown-linux-musl ;; \
      arm64) target=aarch64-unknown-linux-musl ;; \
      *) echo "unsupported architecture: $TARGETARCH" >&2; exit 1 ;; \
    esac \
  && echo "$target" > /target-triple \
  && rustup toolchain install \
  && rustup target add "$target"
COPY Cargo.toml Cargo.lock ./
COPY migrations migrations
COPY src src
# rust-lld ships with the toolchain and links for every architecture.
RUN --mount=type=cache,target=/root/.cargo/registry --mount=type=cache,target=/source/target \
  target=$(cat /target-triple) \
  && RUSTFLAGS="-C linker=rust-lld" CARGO_PROFILE_RELEASE_STRIP=symbols \
    cargo build --locked --release --target "$target" \
  && cp "target/$target/release/private-cloud-core" /core

FROM --platform=$BUILDPLATFORM node:24-alpine AS web_build
WORKDIR /web
COPY --from=web package.json package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY --from=web angular.json ngsw-config.json tsconfig.json ./
COPY --from=web public public
COPY --from=web src src
RUN npm run build

# Image of the Backup (ADR 0018): docker build --target backup core
# The same major version of Postgres as in deploy/docker-compose.yml: pg_dump must not be older than the server.
FROM postgres:17-alpine AS backup
# For the check of the S3 provider
RUN apk add --no-cache curl
COPY --from=restic/restic:0.19.1@sha256:136600b6ff6843d61d355f7f71f460a166429f35de6fd11b568fece3c9a4d510 /usr/bin/restic /usr/local/bin/restic
COPY --from=build /core /usr/local/bin/private-cloud-core
# For the dump and the cache of restic. A new volume takes over the owner.
RUN install -d -o postgres -g postgres -m 700 /var/lib/private-cloud-backup
VOLUME /var/lib/private-cloud-backup
USER postgres
ENTRYPOINT ["private-cloud-core"]
CMD ["backup"]

FROM scratch AS core
COPY --from=build /core /core
COPY --from=web_build /web/dist /web
ENV CORE_WEB_APP_FOLDER=/web
# Any ID except 0; the image has no user names.
USER 65532:65532
EXPOSE 8080
# GET /status answers 200 without Postgres too: the check says that the Core runs.
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --start-interval=1s --retries=3 CMD ["/core", "healthcheck"]
ENTRYPOINT ["/core"]
CMD ["serve"]
