//! What wlshare's binaries share: the daemon (`wlshare`) and the encoding agent
//! (`wlshare-enc-agent`), each a crate of its own built on this one.
//!
//! Today that is the video's encoders: H.264 by the hardware through VA-API
//! and by libx264 ([`h264`]); HEVC at 4:4:4 ([`hevc`]), by a Mac's hardware
//! through VideoToolbox, which codes H.264 there too ([`videotoolbox`]), and
//! on Linux by nothing, a mock standing in its place in the tests; and the
//! link a daemon on one machine
//! delegates its encoding over to another ([`agent`]). The daemon codes its streams by them where it is set to no
//! agent, and is the link's one end where it is set to one; the agent is the
//! other end, in front of the same encoders, chosen as the daemon would
//! choose them. It is here so that the agent's machine needs these libraries
//! and nothing else of the daemon's: no compositor, no PipeWire, no
//! libavcodec.
//!
//! Not the private RFB extensions' bytes, which are `wlshare-proto`'s: that
//! crate is the one the zDesk gateway depends on, and takes no C with it.
//!
//! On a Mac it builds for Apple silicon alone, for the agent there.

#[cfg(all(target_os = "macos", not(target_arch = "aarch64")))]
compile_error!("on a Mac, wlshare-core and the encoding agent build for Apple silicon alone");

pub mod agent;
pub mod h264;
pub mod hevc;
#[cfg(target_os = "macos")]
pub mod videotoolbox;
