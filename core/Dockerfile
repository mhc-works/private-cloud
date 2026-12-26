# Image of the Core (ADR 0014, 0017): one static program, without root, shell or package manager.
# Build: docker build core, or for the Raspberry Pi: docker build --platform linux/arm64 core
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

FROM scratch
COPY --from=build /core /core
# Any ID except 0; the image has no user names.
USER 65532:65532
EXPOSE 8080
# GET /status answers 200 without Postgres too: the check says that the Core runs.
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --start-interval=1s --retries=3 CMD ["/core", "healthcheck"]
ENTRYPOINT ["/core"]
CMD ["serve"]
