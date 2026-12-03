# check=skip=InvalidDefaultArgInFrom
ARG BASE_IMAGE=debian:trixie
FROM ${BASE_IMAGE} AS build

ENV DEBIAN_FRONTEND=noninteractive
SHELL ["/bin/bash", "-o", "pipefail", "-c"]

# The daemon links libxkbcommon, libpam, libpipewire, libavcodec (the
# camera's H.264 decoder), libx264 and libva (the H.264 encoders of the
# video and the tiles' regions) and libvpx (VP9 at 4:4:4) — the Wayland protocol is wayland-client's own Rust,
# with no libwayland; cargo-deb reads the resulting .so
# dependencies into the package's Depends. libopus, the audio extension's
# Opus encoder, is a static archive the build downloads, its FLAC encoder
# plain Rust; jemalloc, the
# allocator, is built from source with build-essential. libclang-dev is a build-time need
# with nothing to link: pipewire-sys, libspa-sys, ffmpeg-sys-next, x264-sys and
# wlshare-vpx-sys generate their bindings with bindgen, which loads libclang, and
# without it a clean build fails with "Unable to find libclang". libvpx-dev is
# for the last, the VP9 encoder's bindings, and libvpx is linked as libx264 is.
RUN apt-get update && \
    apt-get install -y --no-install-recommends \
        build-essential ca-certificates curl pkg-config \
        libxkbcommon-dev libpam0g-dev \
        libpipewire-0.3-dev libspa-0.2-dev libavcodec-dev libx264-dev libva-dev libvpx-dev libclang-dev dpkg-dev xz-utils && \
    rm -rf /var/lib/apt/lists/*
ENV RUSTUP_HOME=/usr/local/rustup CARGO_HOME=/usr/local/cargo PATH=/usr/local/cargo/bin:$PATH
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable && \
    cargo install cargo-deb --locked

WORKDIR /build
COPY . /build

# jemalloc takes its page size from the build host, and a 4K build refuses to
# start on the 16K and 64K kernels arm64 boards ship (Raspberry Pi 5). 64K pages
# run on all three.
#
# `wlshare --version` names the release and the protocol version, wlshare-proto's
# major version, and is checked against both.
#
# The package version is the crate's, as cargo-deb writes it (<version>-1, a
# prerelease's hyphen a tilde, so that 0.0.63~alpha.1 sorts before 0.0.63); the
# distribution the package was built for is in the file name only, by its suite
# (trixie, or Ubuntu 26.04's resolute), so the release asset is
# wlshare-<suite>-<arch>.deb whatever the version. cargo-deb's $auto names the
# suite's own sonames (libavcodec61 on trixie, libavcodec62 on resolute), so a
# package installs only on the suite it was built on. It also names libva2 and
# libva-drm2 at a floor of its own beside Cargo.toml's, and merge-depends.sh
# keeps the higher of the two (it needs xz-utils, to rewrite control.tar.xz).
#
# The encoding agent is a package of its own beside the daemon's,
# wlshare-enc-agent-<suite>-<arch>.deb, built and named the same way. It is for
# a machine that codes the daemon's video and has nothing else of wlshare's,
# so its Depends is held to the C library and the video's encoders, libva,
# libx264 and libvpx, and a systemd-sysusers for its unit's render group:
# anything else there stops the build, as does a
# package whose scripts do not restart a running agent on an upgrade and stop
# it on removal.
RUN set -eux; \
    version="$(cargo metadata --no-deps --format-version 1 | sed -n 's/.*"name":"wlshare","version":"\([^"]*\)".*/\1/p' | head -n 1)"; \
    protocol="$(cargo metadata --no-deps --format-version 1 | sed -n 's/.*"name":"wlshare-proto","version":"\([0-9]*\)\.0\.0".*/\1/p' | head -n 1)"; \
    arch="$(dpkg --print-architecture)"; \
    suite="$(. /etc/os-release && echo "${VERSION_CODENAME}")"; \
    if [ "${arch}" = arm64 ]; then export JEMALLOC_SYS_WITH_LG_PAGE=16; fi; \
    cargo build --release -p wlshare -p wlshare-enc-agent; \
    [ "$(target/release/wlshare --version)" = "wlshare ${version} (wlshare protocol ${protocol})" ]; \
    [[ "$(target/release/wlshare-enc-agent --version)" == "wlshare-enc-agent ${version} (link "*")" ]]; \
    mkdir -p /out; \
    for package in wlshare wlshare-enc-agent; do \
        deb="/out/${package}-${suite}-${arch}.deb"; \
        cargo deb -p "${package}" --no-build -o "${deb}"; \
        docker/merge-depends.sh "${deb}"; \
        [ "$(dpkg-deb --field "${deb}" Version)" = "${version/-/\~}-1" ]; \
    done; \
    dpkg-deb --field "/out/wlshare-enc-agent-${suite}-${arch}.deb" Depends | sed 's/ ([^)]*)//g; s/, */\n/g' | while read -r needed; do \
        case "${needed}" in \
            libc6|libgcc-s1|libva2|libva-drm2|libx264-[0-9]*|libvpx[0-9]*) ;; \
            "systemd-standalone-sysusers | systemd | systemd-sysusers") ;; \
            *) echo "the agent's package depends on ${needed}, which is none of libc, libva, libx264, libvpx and a systemd-sysusers" >&2; exit 1 ;; \
        esac; \
    done; \
    dpkg-deb --info "/out/wlshare-enc-agent-${suite}-${arch}.deb" postinst | grep -F 'deb-systemd-invoke try-restart wlshare-enc-agent.service'; \
    dpkg-deb --info "/out/wlshare-enc-agent-${suite}-${arch}.deb" postinst | grep -E 'systemd-sysusers .*wlshare-enc-agent\.conf'; \
    dpkg-deb --contents "/out/wlshare-enc-agent-${suite}-${arch}.deb" | grep -F './usr/lib/sysusers.d/wlshare-enc-agent.conf'; \
    dpkg-deb --info "/out/wlshare-enc-agent-${suite}-${arch}.deb" prerm | grep -F 'deb-systemd-invoke stop wlshare-enc-agent.service'; \
    dpkg-deb --info "/out/wlshare-enc-agent-${suite}-${arch}.deb" postrm | grep -F 'rm -rf /var/lib/private/wlshare-enc-agent'; \
    cd /out && sha256sum ./*.deb | sed 's#  \./#  #' > SHA256SUMS && cat SHA256SUMS

FROM scratch
COPY --from=build /out /
