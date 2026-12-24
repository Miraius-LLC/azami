# The builder supplies rustup. rust-toolchain.toml selects the compiler.
FROM rust:bookworm AS build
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
RUN cargo build --locked --release --package azami --bin azami

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && apt-get clean
COPY --from=build /src/target/release/azami /usr/local/bin/azami
COPY THIRD-PARTY-NOTICES.txt /usr/share/doc/azami/THIRD-PARTY-NOTICES.txt
ENV AZAMI_REQUIRE_POSTGRES=1
USER 10001:10001
EXPOSE 7420
ENTRYPOINT ["azami", "server"]
CMD ["start", "--bind-address", "0.0.0.0"]
