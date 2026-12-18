FROM rust:1.92-alpine AS build
RUN apk add --no-cache musl-dev gcc make perl
WORKDIR /build
COPY Cargo.toml Cargo.lock build.rs ./
RUN mkdir src && touch src/lib.rs && cargo build --locked --release --lib
COPY src src
COPY portal portal
RUN touch src/lib.rs && cargo build --locked --release --bin collab && target/release/collab --version
FROM scratch
COPY --from=build /build/target/release/collab /collab
