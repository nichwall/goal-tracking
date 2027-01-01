FROM rust:1.101-alpine AS build
WORKDIR /app
RUN apk add --no-cache musl-dev gcc make
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN RUSTFLAGS="-C strip=symbols" cargo build --release --locked

FROM alpine:3.22 AS runtime
ENV TZ=UTC
RUN apk add --no-cache --upgrade busybox busybox-binsh \
    && apk del --no-network apk-tools \
    && mkdir -p /run/config /var/lib/goal-tracker \
    && chown -R 10001:10001 /var/lib/goal-tracker
COPY --from=build /app/target/release/goal-tracker /usr/local/bin/goal-tracker
USER 10001:10001
EXPOSE 3000
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 CMD wget -q -O /dev/null http://127.0.0.1:3000/healthz || exit 1
ENTRYPOINT ["/usr/local/bin/goal-tracker"]
