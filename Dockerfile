FROM rust:1.92-alpine AS build
RUN apk add --no-cache musl-dev gcc
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY src src
COPY portal portal
RUN cargo build --locked --release --features portal

FROM alpine:3.23
RUN apk add --no-cache openssh-server openssh-keygen su-exec && \
    adduser -D -u 10001 -s /bin/sh member && passwd -d member
COPY --from=build /build/target/release/collab /usr/local/bin/collab
COPY deploy/sshd_config /etc/ssh/sshd_config
COPY deploy/core /usr/local/bin/core
RUN chmod 755 /usr/local/bin/core && mkdir -p /data/log && chown member /data/log && chmod 700 /data/log
VOLUME /data
EXPOSE 2222
CMD ["core","start"]
