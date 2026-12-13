# The Lina container image: the static musl binary on distroless.
#
# distroless/static has no shell or package manager, but it has the time
# zone database (`now()` and zone conversions read /usr/share/zoneinfo) and
# CA certificates. The build context is prepared by
# .github/workflows/release.yml:
#
#   context/
#     linux-amd64/lina            from x86_64-unknown-linux-musl
#     linux-arm64/lina            from aarch64-unknown-linux-musl
#     LICENSE NOTICE THIRD-PARTY-LICENSES.html
#     COPYRIGHT-library.html LLVM-exception.txt MUSL-COPYRIGHT.txt
#
#   docker buildx build --platform linux/amd64,linux/arm64 \
#     -f packaging/container/Dockerfile context/
#
# Usage: docker run --rm -i ghcr.io/zendevnomad/lina-lang run -i payload=- 'payload.name'

FROM gcr.io/distroless/static-debian12:nonroot@sha256:afa5c872c891853ca7fcf1f12c3edb23f7eeef36189728842dd51042ff57f7ab

ARG TARGETOS=linux
ARG TARGETARCH
ARG VERSION=dev
ARG REVISION=unknown

LABEL org.opencontainers.image.title="lina" \
      org.opencontainers.image.description="Data transformation engine" \
      org.opencontainers.image.source="https://github.com/zenDevNomad/lina-lang" \
      org.opencontainers.image.licenses="Apache-2.0" \
      org.opencontainers.image.version="${VERSION}" \
      org.opencontainers.image.revision="${REVISION}"

COPY --chmod=0755 ${TARGETOS}-${TARGETARCH}/lina /usr/local/bin/lina
COPY LICENSE NOTICE THIRD-PARTY-LICENSES.html COPYRIGHT-library.html LLVM-exception.txt MUSL-COPYRIGHT.txt /usr/share/doc/lina/

# distroless's nonroot user (65532).
USER nonroot:nonroot
WORKDIR /work
ENTRYPOINT ["/usr/local/bin/lina"]
CMD ["--help"]
