# Two images, `api` and `web`, for AMD64 and ARM64. Everything compiles on the machine that
# builds, and the final stages only copy files, so no emulator is needed.

FROM --platform=$BUILDPLATFORM rust:1.100.1-slim-trixie AS api-build
ARG TARGETARCH
WORKDIR /src
RUN rustup target add x86_64-unknown-linux-musl aarch64-unknown-linux-musl
ENV CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld \
    CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
COPY .cargo .cargo
COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY services services
# Cargo wants every member of the workspace, even the ones it does not build.
COPY apps/desktop/src-tauri apps/desktop/src-tauri
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target,id=backseat-target-$TARGETARCH \
    case $TARGETARCH in amd64) arch=x86_64 ;; arm64) arch=aarch64 ;; *) exit 1 ;; esac; \
    cargo build --locked --release -p backseat-api --target $arch-unknown-linux-musl \
    && cp target/$arch-unknown-linux-musl/release/backseat-api /backseat-api

FROM alpine:3.24 AS api
COPY --from=api-build /backseat-api /usr/local/bin/
USER nobody
CMD ["backseat-api"]

FROM --platform=$BUILDPLATFORM node:26-slim AS page
WORKDIR /src
COPY package.json package-lock.json ./
COPY packages packages
COPY apps apps
RUN --mount=type=cache,target=/root/.npm npm ci --ignore-scripts && npm run build

# The plugin shares port 443 between the page and TURN.
FROM --platform=$BUILDPLATFORM caddy:2.11.9-builder-alpine AS caddy
ARG TARGETOS TARGETARCH
RUN --mount=type=cache,target=/go/pkg/mod --mount=type=cache,target=/root/.cache/go-build \
    GOOS=$TARGETOS GOARCH=$TARGETARCH xcaddy build v2.11.9 \
    --with github.com/mholt/caddy-l4@v0.1.3 --output /caddy

FROM caddy:2.11.9-alpine AS web
COPY --from=caddy /caddy /usr/bin/caddy
COPY infra/Caddyfile /etc/caddy/Caddyfile
COPY --from=page /src/apps/web/dist /srv/web
COPY --from=page /src/apps/landing/dist /srv/landing
