//! Another machine's encoders, over the network: its hardware H.264 encoder,
//! and VP9 at 4:4:4 by libvpx ([`crate::vp9`]) for a client that asks for
//! it; both ends of the link between a daemon and an encoding agent.
//! Experimental.
//!
//! [`link`] is the link itself, its bytes and the key in front of them, and
//! says why it is TCP and what the key does and does not do. [`client`] is
//! the daemon's end, an encoder like any other to the stream it codes, and
//! [`serve`] the agent's, which the agent's binary runs in front of its
//! machine's encoders ([`crate::h264::vaapi`], [`crate::vp9`]), for a
//! daemon where it allows
//! one ([`allow`]). [`zerocopy`] is how the daemon hands its pictures to the
//! kernel, the link's bytes as they are, [`shared`] the pictures in
//! memory both ends map, where the agent is on the daemon's own hypervisor,
//! and [`pack`] the pictures' rows packed, for a link the bytes are short on.
//!
//! A stream names its codec as it opens ([`link::Codec`]): H.264, its
//! picture NV12, or VP9 at 4:4:4, its picture three whole planes. The agent
//! is named for encoding at large, since another codec's hardware encoder,
//! HEVC's at 4:4:4, would be lent the same way.

pub mod allow;
pub mod client;
pub mod link;
pub mod pack;
pub mod serve;
pub mod shared;
pub mod zerocopy;
