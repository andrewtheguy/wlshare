//! What wlshare's binaries share: the daemon (`wlshare`) and the encoding agent
//! (`wlshare-enc-agent`), each a crate of its own built on this one.
//!
//! Today that is the video's encoders: H.264 by the hardware through VA-API
//! and by libx264 ([`h264`]), VP9 at 4:4:4 by libvpx ([`vp9`]), and a mock
//! in the place of the hardware HEVC encoder at 4:4:4 that is to come
//! ([`hevc`]); and the link a daemon on one machine delegates its encoding
//! over to another ([`agent`]). The daemon codes its streams by them where it
//! is set to no agent, and is the link's one end where it is set to one; the
//! agent is the other end, in front of the same encoders, chosen as the
//! daemon would choose them. It is here so that the agent's machine needs these
//! libraries and nothing else of the daemon's: no compositor, no PipeWire, no
//! libavcodec.
//!
//! Not the private RFB extensions' bytes, which are `wlshare-proto`'s: that
//! crate is the one the zDesk gateway depends on, and takes no C with it.

pub mod agent;
pub mod h264;
pub mod hevc;
pub mod vp9;
