# The board, for a machine that runs it in Docker. How to start it is in README.md.
FROM rust:1-alpine AS build
RUN apk add --no-cache musl-dev
WORKDIR /chan
COPY Cargo.toml Cargo.lock ./
COPY src src
COPY harness harness
RUN cargo build --release --locked

# Only the program, which needs nothing else: `docker build --target program --output out .`
FROM scratch AS program
COPY --from=build /chan/target/release/chan /chan

FROM program
ENV CHAN_DIR=/data
VOLUME /data
EXPOSE 7400
ENTRYPOINT ["/chan", "serve"]
CMD ["chan"]
