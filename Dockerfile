FROM rust:1.101.0-slim-trixie AS build
WORKDIR /src
RUN apt-get update && apt-get install -y --no-install-recommends gcc libc6-dev python3 && rm -rf /var/lib/apt/lists/*
COPY rust-toolchain.toml ./
RUN rustup target add wasm32-unknown-unknown
COPY . .
RUN cargo build --release --locked -p vibesync-server \
 && python3 -I licenses/collect.py > /Licenses.txt \
 && mkdir /empty

FROM gcr.io/distroless/cc-debian13:nonroot
COPY --from=build /src/target/release/vibesync-server /vibesync-server
COPY --from=build /Licenses.txt /Licenses.txt
COPY --from=build --chown=65532:65532 /empty /data
ENV VIBESYNC_DATA=/data
EXPOSE 7070
VOLUME /data
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s CMD ["/vibesync-server", "health"]
ENTRYPOINT ["/vibesync-server"]
