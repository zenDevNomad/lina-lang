FROM caddy:2.11.9-alpine@sha256:003a97808e781aa9f7e75cc2f43d34d461099031faf5e20faefb9f61126836f0 AS base

# Fetch immutable releases in the builder to keep the site upload small.
FROM base AS maven
WORKDIR /maven
ADD --checksum=sha256:e7f441e5099f0ae756486400989db35bc38a1acdcd0763809a68c5c6c22762fa https://github.com/zenDevNomad/lina-lang/releases/download/v0.2.0/lina-jvm-0.2.0.zip /tmp/jvm-0.2.0.zip
RUN unzip -q /tmp/jvm-0.2.0.zip
ADD --checksum=sha256:0ab011f44b3a648e1a7622ead6730b80149dd35996d5852e2dfb8ae9717135bd https://github.com/zenDevNomad/lina-lang/releases/download/v0.2.1/lina-jvm-0.2.1.zip /tmp/jvm-0.2.1.zip
RUN unzip -qo /tmp/jvm-0.2.1.zip
ADD --checksum=sha256:033d4d50b4fc53f725d960272b0e783a52a65eaa991a8cbe9204d36b04a4148d https://github.com/zenDevNomad/mule-lina-connector/releases/download/v0.2.0/mule-lina-connector-0.2.0-mule-plugin.jar de/ralsr/lina/mule-lina-connector/0.2.0/
ADD --checksum=sha256:391b5c40b5b766f2335a7777b9a575c605d4085a67d00ecb053818beeccff1de https://github.com/zenDevNomad/mule-lina-connector/releases/download/v0.2.0/mule-lina-connector-0.2.0.pom de/ralsr/lina/mule-lina-connector/0.2.0/
RUN set -e; for file in de/ralsr/lina/*/*/*.jar de/ralsr/lina/*/*/*.pom; do \
      sha1sum "$file" | cut -d' ' -f1 > "$file.sha1"; \
      sha256sum "$file" | cut -d' ' -f1 > "$file.sha256"; \
    done; chmod -R a+rX /maven

FROM base
ENV GOMEMLIMIT=64MiB GOMAXPROCS=1
COPY --from=maven /maven/ /srv/maven/
COPY Caddyfile /etc/caddy/Caddyfile
COPY public/ /srv/
EXPOSE 8080
