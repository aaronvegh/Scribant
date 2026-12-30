# syntax=docker/dockerfile:1
#
# The Scribant server image, for amd64 and arm64 (spec 6.9, decision 0040). It holds
# `scribant-server`, the `scribant` commands, and the PostgreSQL 18 client for backups.
# Build it from the repository's root:
#
#     docker buildx build --file deploy/Dockerfile --platform linux/amd64,linux/arm64 .
#
# Rust compiles on the build machine's own architecture, cross-compiling for the other one,
# so that no build runs under emulation.

ARG RUST_IMAGE=rust:1.98.0-slim-trixie@sha256:17d1ba895198f9934c6314ec5346a0d5115372f3243390c3d731e242f35c2f27
ARG RUNTIME_IMAGE=debian:trixie-20261104-slim@sha256:a72b4433de1cf7d6bae0c4cee74d0547f58601a643b3375f070c51600d63b6b2

FROM --platform=$BUILDPLATFORM ${RUST_IMAGE} AS build
ARG BUILDARCH
ARG TARGETARCH
# The image's toolchain is the one rust-toolchain.toml pins; this keeps rustup from fetching
# the components that file lists for development.
ENV RUSTUP_TOOLCHAIN=1.98.0
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/src/target,id=scribant-target-${TARGETARCH},sharing=locked \
    set -eu; \
    case "$TARGETARCH" in \
        amd64) target=x86_64-unknown-linux-gnu; compiler=gcc-x86-64-linux-gnu; cc=x86_64-linux-gnu-gcc ;; \
        arm64) target=aarch64-unknown-linux-gnu; compiler=gcc-aarch64-linux-gnu; cc=aarch64-linux-gnu-gcc ;; \
        *) echo "unsupported architecture $TARGETARCH" >&2; exit 1 ;; \
    esac; \
    # The CLI's local store is SQLCipher, which uses OpenSSL's libcrypto on Linux (decision
    # 0017), so the build needs OpenSSL for the target architecture.
    dpkg --add-architecture "$TARGETARCH"; \
    apt-get update; \
    apt-get install --yes --no-install-recommends pkg-config "libssl-dev:$TARGETARCH"; \
    if [ "$TARGETARCH" != "$BUILDARCH" ]; then \
        apt-get install --yes --no-install-recommends "$compiler" "libc6-dev-$TARGETARCH-cross"; \
        export "CARGO_TARGET_$(echo "$target" | tr 'a-z-' 'A-Z_')_LINKER=$cc"; \
        export "CC_$(echo "$target" | tr - _)=$cc"; \
        export PKG_CONFIG_ALLOW_CROSS=1 "PKG_CONFIG_PATH=/usr/lib/$(echo "$cc" | sed 's/-gcc$//')/pkgconfig"; \
    fi; \
    rm -rf /var/lib/apt/lists/*; \
    rustup target add "$target"; \
    # A build cut short by a full disk can leave a crate half written in the kept registry,
    # which every later build then fails to unpack (2026-12-02): it is fetched afresh.
    if ! cargo fetch --locked --target "$target"; then \
        rm -rf /usr/local/cargo/registry/cache /usr/local/cargo/registry/src; \
        cargo fetch --locked --target "$target"; \
    fi; \
    cargo build --locked --release --target "$target" -p scribant-server -p scribant-cli \
        -p scribant-push --features scribant-push/relay -p scribant-help -p scribant-demo; \
    mkdir -p /out; \
    cp "target/$target/release/scribant-server" "target/$target/release/scribant" \
        "target/$target/release/scribant-push" "target/$target/release/scribant-help" \
        "target/$target/release/scribant-demo" /out/

FROM ${RUNTIME_IMAGE}
ARG SCRIBANT_REVISION=unknown
ARG TARGETARCH
# The `docker` command and its Compose plugin, for `scribant install` (decision 0188): given
# Docker's socket, the installer starts the server it has just set up. Nothing else in the
# image runs them, and no container of the package is given the socket.
ARG DOCKER_VERSION=29.10.2
ARG COMPOSE_VERSION=5.8.1
LABEL org.opencontainers.image.title="Scribant server" \
      org.opencontainers.image.description="A secure workspace for small software teams" \
      org.opencontainers.image.source="https://github.com/aaronvegh/Scribant" \
      org.opencontainers.image.licenses="AGPL-3.0-or-later" \
      org.opencontainers.image.revision="${SCRIBANT_REVISION}"
# PostgreSQL 18's client, for `scribant backup` and `scribant restore`, from the PostgreSQL
# project's own repository: Debian ships an older one. Its signing key is checked against
# the fingerprint the project publishes. libssl3 is the libcrypto the CLI's SQLCipher uses.
RUN set -eu; \
    apt-get update; \
    apt-get install --yes --no-install-recommends ca-certificates curl gnupg; \
    key=/usr/share/keyrings/apt.postgresql.org.asc; \
    curl --fail --silent --show-error --location --output "$key" https://www.postgresql.org/media/keys/ACCC4CF8.asc; \
    gpg --show-keys --with-colons "$key" | grep -q '^fpr:::::::::B97B0AFCAA1A47F044F244A07FCC7D46ACCC4CF8:$'; \
    echo "deb [signed-by=$key] https://apt.postgresql.org/pub/repos/apt trixie-pgdg main" > /etc/apt/sources.list.d/pgdg.list; \
    apt-get update; \
    apt-get install --yes --no-install-recommends postgresql-client-18 libssl3t64; \
    # Each download is checked against the digest it had when this version was chosen.
    case "$TARGETARCH" in \
        amd64) arch=x86_64; \
            docker_sha=6813af07af22b513006ef8c5a06ce9de8e19342274fdd300999ebd11ef5501d9; \
            compose_sha=cf2713394ca63900da5d00e0be12045634cea93a504e1ab2f2ae24eed7f2d359 ;; \
        arm64) arch=aarch64; \
            docker_sha=99b00c61e432feedd1c723fb95c9d8b639e7d46948d527346764f467611d205f; \
            compose_sha=e169103deb35aa6633a78eca0a2a0658275d573dd689a33c839c71badfa00cce ;; \
        *) echo "unsupported architecture $TARGETARCH" >&2; exit 1 ;; \
    esac; \
    curl --fail --silent --show-error --location --output /tmp/docker.tgz \
        "https://download.docker.com/linux/static/stable/$arch/docker-$DOCKER_VERSION.tgz"; \
    echo "$docker_sha  /tmp/docker.tgz" | sha256sum --check --quiet; \
    tar --extract --gzip --file /tmp/docker.tgz --directory /usr/local/bin --strip-components=1 docker/docker; \
    rm /tmp/docker.tgz; \
    plugins=/usr/local/lib/docker/cli-plugins; \
    mkdir -p "$plugins"; \
    curl --fail --silent --show-error --location --output "$plugins/docker-compose" \
        "https://github.com/docker/compose/releases/download/v$COMPOSE_VERSION/docker-compose-linux-$arch"; \
    echo "$compose_sha  $plugins/docker-compose" | sha256sum --check --quiet; \
    chmod 0755 /usr/local/bin/docker "$plugins/docker-compose"; \
    apt-get purge --yes --auto-remove curl gnupg; \
    rm -rf /var/lib/apt/lists/*; \
    groupadd --system --gid 10001 scribant; \
    useradd --system --uid 10001 --gid 10001 --home-dir /var/lib/scribant --no-create-home --shell /usr/sbin/nologin scribant; \
    install --directory --owner=scribant --group=scribant --mode=0700 /var/lib/scribant
# scribant-push is the push relay (decision 0143), scribant-help the website's help form
# (decision 0194) and scribant-demo the demo servers' desk and places (decision 0198), which
# run on our machine alone.
COPY --from=build /out/scribant-server /out/scribant /out/scribant-push /out/scribant-help /out/scribant-demo /usr/local/bin/
COPY deploy/entrypoint.sh /usr/local/bin/scribant-entrypoint
ENV SCRIBANT_CONFIG=/etc/scribant/server.toml
# The preview converter's socket, on the volume Compose shares with the `converter` service
# (decision 0110). Without that volume, files other than images have no preview.
ENV SCRIBANT_CONVERTER_SOCKET=/run/scribant-converter/converter.sock
# TLS, and the HTTP-01 challenge server when it is used.
EXPOSE 8443 8080
# The entrypoint starts as root, does what needs root, and runs everything else as `scribant`.
ENTRYPOINT ["/usr/local/bin/scribant-entrypoint"]
CMD ["serve"]
