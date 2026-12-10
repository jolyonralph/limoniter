# syntax=docker/dockerfile:1
# Limoniter's team relay in a container: the one static program (musl) on Google's distroless "static" image, which
# has no shell and no package manager, so there's little in it to go wrong.
#
#   docker run -d --name limoniter-relay --restart unless-stopped \
#     -p 7457:7457 -p 7842:7842/udp -v limoniter-relay:/var/lib/limoniter-relay \
#     -e LIMONITER_RELAY_ADDRESS=203.0.113.7 ghcr.io/jolyonralph/limoniter-relay
#   docker logs limoniter-relay                               (its address, fingerprint and a first pass, once)
#   docker exec limoniter-relay limoniter-relay pass "Pavel"  (more passes; also status, revoke, passes, backup)
#
# Use the same port numbers inside and out, since they go in the passes. With a domain (Let's Encrypt checks it on
# port 443): -e LIMONITER_RELAY_DOMAIN=relay.example.com -e LIMONITER_RELAY_PORT=443 -p 443:443 -p 7842:7842/udp.
# Its settings are kept in the volume (config.toml, written on the first start), and the environment wins over them.
#
# Built from the repository's root, since it shares Limoniter's Cargo.lock:  docker build -f relay/Dockerfile .
# The Release workflow builds the programs first, then puts them in with --target prebuilt.

FROM rust:1-alpine AS build
RUN apk add --no-cache build-base
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p limoniter-relay && cp target/release/limoniter-relay /limoniter-relay

# Its folder, made on the machine doing the build (it's only a folder), for the relay's own user to own.
FROM --platform=$BUILDPLATFORM busybox:musl AS folders
RUN mkdir -p /var/lib/limoniter-relay

FROM gcr.io/distroless/static-debian12:nonroot AS common
COPY --from=folders --chown=65532:65532 /var/lib/limoniter-relay /var/lib/limoniter-relay
ENV LIMONITER_RELAY_CONFIG=/var/lib/limoniter-relay/config.toml \
    LIMONITER_RELAY_DATA=/var/lib/limoniter-relay \
    LIMONITER_RELAY_FIRST_START_SUMMARY=1
EXPOSE 7457/tcp 7842/udp
VOLUME /var/lib/limoniter-relay
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/limoniter-relay"]
CMD ["serve"]

# The program the Release workflow built, from relay/dist/amd64 or relay/dist/arm64.
FROM common AS prebuilt
ARG TARGETARCH
COPY --chmod=755 relay/dist/${TARGETARCH}/limoniter-relay /usr/local/bin/limoniter-relay

# Otherwise, the one built above.
FROM common
COPY --from=build /limoniter-relay /usr/local/bin/limoniter-relay
