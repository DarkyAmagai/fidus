# docker build -t fidus https://github.com/DarkyAmagai/fidus.git#v0.2.0
# docker run --rm -u "$(id -u):$(id -g)" -v "$PWD:/work" fidus gate
FROM rust:1.100.1-trixie AS build
ENV FIDUS_HOME=/opt/fidus
COPY . /src
RUN sh /src/install.sh --source /src

# Verus calls rustc, so the final image keeps the toolchain.
FROM rust:1.100.1-slim-trixie
COPY --from=build /opt/fidus /opt/fidus
COPY --from=build /usr/local/cargo/bin/cargo-fidus /usr/local/cargo/bin/
WORKDIR /work
ENTRYPOINT ["cargo-fidus"]
