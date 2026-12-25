# The builder supplies rustup. rust-toolchain.toml selects the compiler.
FROM --platform=$BUILDPLATFORM rust:bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY apps/ apps/
COPY assets/brand/ assets/brand/
COPY domain/ domain/
COPY locales/ locales/
COPY packages/ packages/
COPY plugins/ plugins/
COPY tests/e2e/ tests/e2e/
COPY xtask/ xtask/
# The build context has no Git metadata, so the caller supplies the identity.
ARG AZAMI_BUILD_COMMIT
ARG AZAMI_BUILD_SOURCE_STATE
ARG BUILDARCH
ARG TARGETARCH
RUN set -eu; \
    if [ "$BUILDARCH" != "$TARGETARCH" ]; then \
        case "$TARGETARCH" in \
            amd64) target=x86_64-unknown-linux-gnu; compiler=gcc-x86-64-linux-gnu ;; \
            arm64) target=aarch64-unknown-linux-gnu; compiler=gcc-aarch64-linux-gnu ;; \
            *) echo "Unsupported cross-build architecture: $TARGETARCH" >&2; exit 1 ;; \
        esac; \
        apt-get update; apt-get install -y --no-install-recommends "$compiler" "libc6-dev-$TARGETARCH-cross"; \
        rustup target add "$target"; \
        set -- --target "$target" --config "target.$target.linker='${target%-unknown-linux-gnu}-linux-gnu-gcc'"; \
    fi; \
    cargo build --locked --release --package azami --bin azami "$@" && install "target/${target:+$target/}release/azami" /usr/local/bin/azami

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && apt-get clean
COPY --from=build /usr/local/bin/azami /usr/local/bin/azami
COPY THIRD-PARTY-NOTICES.txt /usr/share/doc/azami/THIRD-PARTY-NOTICES.txt
ENV AZAMI_REQUIRE_POSTGRES=1
USER 10001:10001
EXPOSE 7420
ENTRYPOINT ["azami", "server"]
CMD ["start", "--bind-address", "0.0.0.0"]
