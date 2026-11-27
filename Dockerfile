# The agent image for the judge path: one static-config binary and nothing else. It holds no
# secret; the app password comes in at run time. Replay only: there is no `claude` in here.
FROM rust:1.100-slim-trixie AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock build.rs ./
COPY src src
COPY prompts prompts
COPY config config
COPY dashboard dashboard
# No .git in the build context, so the commit and dirty flag come in as build args.
ARG GRAVEYARD_COMMIT=unknown
ARG GRAVEYARD_DIRTY=true
ENV GRAVEYARD_COMMIT=$GRAVEYARD_COMMIT GRAVEYARD_DIRTY=$GRAVEYARD_DIRTY
RUN cargo build --release --locked --bin graveyard

FROM debian:trixie-slim
COPY --from=build /src/target/release/graveyard /usr/local/bin/graveyard
WORKDIR /work
ENTRYPOINT ["graveyard"]
