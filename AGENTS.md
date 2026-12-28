# Repository instructions

- Strict no backward-compatibility or legacy paths no matter what.

- Four crates: `wlshare` (the daemon, Linux + wlroots-based Wayland only),
  the package at the repository's root, whose RFB protocol is its own module
  (`src/rfb/`), not a crate; and under `crates/`, `wlshare-proto` (the
  private extensions' bytes), platform-independent and tested elsewhere with
  `cargo test -p wlshare-proto`; `wlshare-core` (what the daemon shares with
  the encoding agent: the video's encoders, H.264 by the hardware through
  libva and by libx264 (`h264/`), HEVC at 4:4:4 in hevc-wasm's shape
  (`hevc/`, its parameter sets checked against that shape in `shape.rs`),
  which only a Mac's hardware codes, a mock standing in for it in the tests
  on Linux (its frames records of what it was handed and no stream), and
  libx265 in the daemon's own (below), and
  both ends of the agent's link, its bytes built
  and parsed there and nowhere else), Linux, and on a Mac with Apple silicon (arm64 alone, which the crate holds
  it to) for the agent alone: there its hardware encoder is VideoToolbox's (`videotoolbox/`,
  H.264 and HEVC at 4:4:4, its bindings written by hand as libva's are), libva is not built in, the
  agent takes its pictures over the network alone (no `--shared-memory`),
  and the daemon's end of the link builds for the agent's tests, sending by
  copying (`agent/copied.rs` in the place of `agent/zerocopy.rs`); and
  `wlshare-enc-agent`
  (the experimental encoding agent, which a daemon on another machine
  delegates its encoding to: a binary of its own built on `wlshare-core`
  alone, so that it links the encoders' libraries, libva and libx264, and
  nothing else of the daemon's — keep it so; on a Mac, libx264 and the
  system's frameworks). All are
  default members: a bare
  `cargo test` tests the workspace on Linux; on a Mac, where the daemon does
  not build, `cargo test -p wlshare-proto -p wlshare-core -p
  wlshare-enc-agent` and clippy the same, with Homebrew's `x264` (its
  `pkg-config` file found ahead of any other's: `PKG_CONFIG_PATH="$(brew
  --prefix x264)/lib/pkgconfig"`) and `ffmpeg`. The daemon's one
  client is the zDesk gateway; there is no native client. `wlshare-proto` is
  the one crate anything outside this repository depends on: the gateway pins
  it by its `proto-v<N>` tag, behind its `wlshare` feature, and it
  depends on `thiserror` alone. Its version is the protocol version,
  `<N>.0.0`: any change to what it does bumps `PROTOCOL_VERSION` and the
  crate's version together, and the release that brings it tags `proto-v<N>`;
  a change to its comments, its formatting or its tests alone bumps nothing,
  and the release checks that nothing else differs from the tag, both
  formatted by rustfmt before they are compared. Its tests are each module's
  in a file of its own, `src/<module>/tests.rs` (`src/tests.rs` for the
  crate's root), which the check leaves out by its path. Every private extension's bytes, both
  directions, are built and parsed there, never in the daemon or the gateway.
  The wire names a picture, and for the video H.264 at 4:2:0, or the
  picture at 4:4:4 where the client lists `WLS4` beside it (zDesk's *Video
  4:4:4 (alpha)*), which names no codec: the daemon codes it as HEVC at
  4:4:4 where the client lists `WLH4` too, saying it decodes hevc-wasm's
  shape, and the daemon's encoding agent says it codes it, as only one on a
  Mac does (`FullChroma` in `src/h264/mod.rs`), and as H.264 in three
  planes otherwise (`src/h264/three_planes.rs`: each plane a stream at
  4:2:0 by the encoder the video has), each frame saying which. Nothing
  else says how any is coded: the dial is the daemon's
  (`QUALITY` in `src/rfb/mod.rs`), and its one codec setting is
  `video_encoder` (`prefer-hardware` or `prefer-software`). Encoding is
  all or nothing: with the encoding agent enabled every stream of every
  picture is coded there (H.264 at 4:2:0, its three planes at 4:4:4, the
  tiles' regions), with no fallback, the agent choosing its
  encoders by `video_encoder` as the daemon would and at the same settings,
  but for a Mac's agent, which codes the tiles' regions by libx264 whatever
  it says (the link says which streams are regions);
  with it not enabled nothing is asked of it, whatever the daemon's own
  machine lacks. Everything is built for its target's baseline, with no CPU floor:
  a wider instruction set is used only where the processor says at run time it
  has it. A measurement of the encoder is run on an idle machine,
  alone: no build, test, profile or second measurement beside it. After Rust
  changes run `cargo test` and `cargo clippy --all-targets -- -D warnings`
  on Linux, and after a change to `wlshare-core` or the agent the Mac's
  tests and clippy above too.
  The daemon has no cross-target check to run: nothing in it is
  architecture-specific but the lossless tiles' coder (`encode` in
  `src/rfb/planar.rs`, and `residuals` in `src/rfb/median.rs`), each compiled
  a second time for AVX2 on x86-64 and chosen at run time, the same source,
  which a test holds to the baseline's bytes, as `wlshare-core` does the
  packer of the agent's pictures (`agent/pack.rs`), for AVX2 and BMI2; and the release builds each suite (Debian trixie, Ubuntu 26.04) and
  architecture in Docker on its architecture's native runner, and the agent
  for a Mac with Apple silicon, a tarball, on a macOS runner
  (`scripts/build-macos-agent.sh`), for macOS 15 and later
  (`MACOSX_DEPLOYMENT_TARGET` in `.cargo/config.toml`).
  Linking the daemon and its tests needs `libpam0g-dev` and
  `libxkbcommon-dev`, and building it needs
  `libpipewire-0.3-dev`, `libspa-0.2-dev` and `libclang-dev` for the audio
  capture and the camera — the last for bindgen, which PipeWire's, FFmpeg's
  and x264's `-sys` crates run; libva's bindings are
  `wlshare-core`'s own, written
  out by hand (`h264/libva.rs` there) — `libavcodec-dev` for the camera's H.264
  decoder, and `libx264-dev` and `libva-dev` for the H.264 encoder of the
  video and the tiles' regions (`h264/`), libx264 through its own API and the
  GPU through libva itself, each linked dynamically from the system, which
  both packages depend on: coded on the daemon's own machine, or on the
  encoding agent where the daemon is set to one.
  The audio extension's FLAC coding is not here: it is the `sound-flac`
  repository, shared with the zDesk gateway and pinned by its release tag,
  its own encoder in plain Rust: nothing is needed to build or to run.
  Its Opus coding is the `sound-opus` repository, shared and pinned the same
  way, with libopus linked from a prebuilt static archive: nothing is needed
  to build or to run, and `ffmpeg` on the path to run the daemon's Opus
  tests, which decode with it, as its HEVC test does, which links
  `libx265-dev`'s libx265 into the daemon's tests and nothing else.
- Every protocol byte comes from the daemon's `rfb` module or, for a private
  extension, from `wlshare-proto`; the rest of the daemon writes none itself.
  The encoding agent's link is not RFB and no extension: its bytes are
  `wlshare-core`'s (`agent/link.rs`, and `agent/pack.rs` for a picture's
  rows packed, or copied as they are where the daemon's `compress` is off,
  wherever they cross the connection), versioned by the
  link's own `VERSION`, which any change to them bumps, both ends being one
  release of wlshare.
  Every encoder gets an independent decoder in its tests. The daemon's
  H.264 encoder (`h264/`) is tested against libavcodec's software decoder:
  libx264 on every machine, and the hardware, through libva, where
  the machine has a VA-API encoder, its test passing with a word where it has
  none, or failing there with `WLSHARE_REQUIRE_VAAPI` set, as a run on a
  machine that is to have one sets it; the agent's link with libx264 behind
  it on every machine, held byte for byte to it without it, and with the
  mock behind it at 4:4:4 on Linux, held to the mock without it, and with
  libx265 behind it (`src/h264/x265.rs`, in the test build alone: no binary
  shipped links it), the video's whole way at 4:4:4 in HEVC, from the
  desktop's pixels to what the `ffmpeg` on the path decodes, for finding
  what is wrong with it without a Mac; testdesktop2
  (`../andrewserver`, the Proxmox host's Intel iGPU passed into it) is where
  VA-API's is run for real. A Mac's VideoToolbox encoder is tested against
  libavcodec through the `ffmpeg` on the path, alone and behind the agent's
  link, H.264 and HEVC at 4:4:4 both, HEVC's parameter sets held to
  hevc-wasm's shape besides, passing with a word where the Mac has no
  hardware encoder, as a virtual machine or a CI runner may have none, or
  failing there with
  `WLSHARE_REQUIRE_VIDEOTOOLBOX` set, as a run on a Mac with Apple silicon
  sets it.
- Of all the daemon's pictures, the video at H.264 4:2:0 (`WLSV` without
  `WLS4`, zDesk's *Video*) is the base: the one meant to
  work on every browser, desktop and mobile alike (Safari on an iPhone or an
  iPad among them), and the one whose working there comes first. A browser
  whose decoder takes no H.264 is an edge case not accommodated: nothing is
  added or kept for one. Every other picture, the lossless ones included,
  is not the base: the lossy one, the video at 4:4:4 (`WLS4`), is not
  promised on a mobile client, Safari on iOS among them:
  one may work there, but a change to it is not held back for one, and one
  that fails there is greyed or left as it is, not fixed at the base's
  expense; and the lossless ones are not meant for a mobile client, though
  they may happen to work on one.
- The lossless pictures — the lossless tiles (`WLSL`: every changed tile
  exact, planar where the desktop is still and the median predictor's
  residuals where it moves, no H.264 stream; zDesk's *Fully lossless
  (experimental)*) and the tiles with motion (`WLST` alone, zDesk's
  *Settles to lossless*: lossless WebP where the desktop is still and
  H.264 regions where it moves, coded as the video is: by the encoding
  agent where one is configured, else the hardware through VA-API, else
  libx264; "settle" alone is the step of a still tile's WebP) — are not
  meant for a mobile client or a page zDesk flags as tight on memory
  (`tight_memory`: an iPhone, an iPad, or a browser that reports 4 GB or
  less), though they may happen to work on one. A change to them does not
  weigh such a client's decoder speed, its memory, its screen or its link.
- A feature the mainstream Wayland protocols give no easy way to is built on
  sway's IPC (`src/sway.rs`, `docs/sway.md`), since every sway command can be
  sent at run time, and is absent on other compositors, the client told so.
- Build and run the daemon on a Linux host inside the wlroots-based Wayland
  session it shares; packages are built only in Docker, by
  `scripts/build-debs.sh` for wlshare and `scripts/build-sway-debs.sh` for the
  wlroots, Sway and labwc the APT repository serves, never on the host.
- Rust is kept as `cargo fmt` formats it under `rustfmt.toml`, and CI checks
  it. Use `anyhow` for application errors and `thiserror` for typed protocol
  errors.
- Translate the READMEs' Simplified (`zh-CN`) and Traditional (`zh-TW`)
  Chinese each from the English, never one by converting the other's
  characters: their technical terms differ (网关/閘道, 配置/設定,
  软件包/套件, 会话/工作階段, 文件/檔案), so each keeps its own vocabulary.
  Everything under `docs/` is English alone, untranslated.
- wlshare's page (its demo) and its user guide, Setting up wlshare, live on
  [zdesk.dev](https://zdesk.dev), in
  [zdesk-website](https://github.com/andrewtheguy/zdesk-website), not in this
  repo. After a change to what a user sees, chooses or configures (a config
  key, a command or flag, a feature, a package or its install, a supported
  compositor), check whether the site needs updating too, and update it there
  in all three locales following that repository's own instructions.
- Design and wire details live in `docs/architecture.md`, not here.
  Measurements live in their own documents (`docs/tiles-performance.md`,
  `docs/video-performance.md`),
  which the architecture links to rather than repeats.
