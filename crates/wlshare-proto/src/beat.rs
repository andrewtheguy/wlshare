//! The beat: how a client tells a server with nothing to say from one that has
//! stopped.
//!
//! A desktop that is still sends nothing, and neither does a server that has
//! hung or a link that has gone, whose socket stays open for as long as the
//! kernel's probes take to give up on it. Until then the client shows the last
//! picture and sends input at nothing. So the server says it is there: once it
//! has sent a client nothing for [`INTERVAL`], it sends a [`beat`], the one
//! byte of its type, and a client that has heard nothing at all for a few
//! intervals knows the difference.
//!
//! It has no pseudo-encoding, because there is nothing to ask for and nothing
//! to answer: the server sends it to every client whose list carried the
//! protocol version ([`crate::version`]), from the answer to that list on, and
//! to no other, since a client of standard RFB reads the type as an error. A
//! client's second connection ([`crate::CLIENT_INIT_BESIDE`]) is a client like
//! any other here.
//!
//! The interval is the server's word and this crate's, the same at both ends.
//! What a client makes of a silence is its own: how many intervals it waits,
//! and what it does then.

use std::time::Duration;

/// The message type; outside every registered type.
pub const MSG_BEAT: u8 = 0xE7;

/// The bytes of a `Beat`, its type included.
pub const BEAT_LEN: usize = 1;

/// The longest a server leaves a client of this protocol without a byte while
/// it can send one: a [`beat`] goes once nothing else has for this long. A
/// server held up, its socket full or its own work in the way, is later by
/// that.
pub const INTERVAL: Duration = Duration::from_secs(2);

/// Server → client `Beat`: the server is there, and has had nothing else to
/// send for [`INTERVAL`].
///
/// | Offset | Type | Field |
/// |---|---|---|
/// | 0 | U8 | `0xE7` |
pub fn beat() -> [u8; BEAT_LEN] {
    [MSG_BEAT]
}

/// The length of the `Beat` at the front of `buf`, whose first byte is
/// [`MSG_BEAT`].
pub fn parse(buf: &[u8]) -> usize {
    debug_assert_eq!(buf.first(), Some(&MSG_BEAT));
    BEAT_LEN
}

#[cfg(test)]
mod tests;
