//! The video's encoders on another machine, over the network: H.264 by its
//! hardware or libx264, and HEVC at 4:4:4 by a Mac's hardware
//! ([`crate::hevc`]); both ends of the link between a daemon and an encoding
//! agent. Experimental.
//!
//! [`link`] is the link itself, its bytes and the key in front of them, and
//! says why it is TCP and what the key does and does not do. [`client`] is
//! the daemon's end, an encoder like any other to the stream it codes, and
//! [`serve`] the agent's, which the agent's binary runs in front of its
//! machine's encoders, chosen for each stream as the daemon would choose its
//! own ([`encoders`]), for a daemon where it allows one ([`allow`]).
//! [`zerocopy`] is how the daemon hands its pictures to the kernel, the
//! link's bytes as they are, [`shared`] the pictures in memory both ends
//! map, where the agent is on the daemon's own hypervisor, and [`pack`] the
//! pictures' rows packed, for a link the bytes are short on.
//!
//! A stream names its codec as it opens ([`link::Codec`]): H.264, its
//! picture NV12, or HEVC at 4:4:4, its picture three whole planes, which an
//! agent codes only where it said so as the connection opened
//! ([`link::Codes`]), a Mac's, and a daemon asks for only then, for a client
//! that takes it; and for H.264, whether the daemon prefers the hardware and what the
//! pictures' luma holds ([`link::Coding`]). A daemon set to an agent codes
//! every stream there, and one not set to an agent none, so a picture is
//! coded by the same encoders, at the same settings, either way. H.264 at
//! 4:4:4 in three planes is three H.264 streams, one a plane, and nothing of
//! the link's own.

pub mod allow;
pub mod client;
pub mod encoders;
pub mod link;
pub mod pack;
pub mod serve;
pub mod shared;
#[cfg(target_os = "linux")]
pub mod zerocopy;
#[cfg(target_os = "macos")]
#[path = "copied.rs"]
pub mod zerocopy;
