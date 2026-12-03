#!/bin/bash
# Build the encoding agent for macOS on Apple silicon, network only, into
# dist/macos/arm64/wlshare-enc-agent-macos-arm64.tar.gz with a SHA256SUMS
# beside it: the binary, its launchd agent and its guide. Run on a Mac with
# Homebrew's x264 (`brew install x264`) and Rust; the release runs it on a
# macOS runner (.github/workflows/release.yml).
#
# libx264 is linked from Homebrew, as the .deb links Debian's: the Mac it
# runs on needs `brew install x264` too, and a binary that links anything
# else past the system's own (libSystem, libiconv and the four frameworks
# VideoToolbox is reached through) stops the build here, as does one built
# for another macOS than .cargo/config.toml says, or linking a libx264 built
# for a newer one.
set -euo pipefail

cd "$(dirname "$0")/.."
[ "$(uname -s)" = Darwin ] || { echo "build-macos-agent.sh: run it on a Mac" >&2; exit 1; }
[ "$(uname -m)" = arm64 ] || { echo "build-macos-agent.sh: Apple silicon only" >&2; exit 1; }

BREW=$(brew --prefix)
X264=$(brew --prefix x264 2>/dev/null) || { echo "build-macos-agent.sh: brew install x264" >&2; exit 1; }
# Homebrew's pkg-config files, ahead of any other pkg-config's (MacPorts').
export PKG_CONFIG_PATH="${X264}/lib/pkgconfig:${BREW}/lib/pkgconfig${PKG_CONFIG_PATH:+:${PKG_CONFIG_PATH}}"

cargo build --release --locked -p wlshare-enc-agent
BIN=target/release/wlshare-enc-agent

# What it links, every one of them expected.
UNEXPECTED=$(otool -L "${BIN}" | tail -n +2 | awk '{print $1}' | grep -Ev \
  -e '^/usr/lib/libSystem\.B\.dylib$' \
  -e '^/usr/lib/libiconv\.2\.dylib$' \
  -e '^/System/Library/Frameworks/(CoreFoundation|CoreVideo|CoreMedia|VideoToolbox)\.framework/' \
  -e "^${BREW}/opt/x264/lib/libx264\.[0-9]+\.dylib$" || true)
if [ -n "${UNEXPECTED}" ]; then
  echo "build-macos-agent.sh: the agent links what it is not to:" >&2
  echo "${UNEXPECTED}" >&2
  exit 1
fi
otool -L "${BIN}"

# Apple silicon's alone, a binary of one architecture.
[ "$(lipo -archs "${BIN}")" = arm64 ] || {
  echo "build-macos-agent.sh: the agent is built for $(lipo -archs "${BIN}"), not arm64 alone" >&2
  exit 1
}

# The oldest macOS it runs on, MACOSX_DEPLOYMENT_TARGET in .cargo/config.toml:
# the binary's, and no newer one for the libx264 it links.
minos() { otool -l "$1" | awk '/LC_BUILD_VERSION/ { found = 1 } found && $1 == "minos" { print $2; exit }'; }
MINIMUM=$(sed -n 's/^MACOSX_DEPLOYMENT_TARGET = "\(.*\)"$/\1/p' .cargo/config.toml)
LIBX264=$(otool -L "${BIN}" | awk '/libx264/ { print $1 }')
[ "$(minos "${BIN}")" = "${MINIMUM}" ] || {
  echo "build-macos-agent.sh: the agent is built for macOS $(minos "${BIN}"), not ${MINIMUM}" >&2
  exit 1
}
[ "$(printf '%s\n' "$(minos "${LIBX264}")" "${MINIMUM}" | sort -V | tail -1)" = "${MINIMUM}" ] || {
  echo "build-macos-agent.sh: ${LIBX264} needs macOS $(minos "${LIBX264}"), newer than ${MINIMUM}" >&2
  exit 1
}
echo "for macOS ${MINIMUM} and later (libx264's: $(minos "${LIBX264}"))"

OUT=dist/macos/arm64
NAME=wlshare-enc-agent-macos-arm64
STAGE=$(mktemp -d)
trap 'rm -rf "${STAGE}"' EXIT
mkdir -p "${STAGE}/${NAME}" "${OUT}"
cp "${BIN}" "${STAGE}/${NAME}/"
cp packaging/macos/dev.zdesk.wlshare-enc-agent.plist "${STAGE}/${NAME}/"
cp docs/enc-agent.md "${STAGE}/${NAME}/"
tar -C "${STAGE}" -czf "${OUT}/${NAME}.tar.gz" "${NAME}"
(cd "${OUT}" && shasum -a 256 "${NAME}.tar.gz" > SHA256SUMS && cat SHA256SUMS)
