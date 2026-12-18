//! The pointer message: a position that may lie past the framebuffer's edge.
//!
//! Standard RFB's `PointerEvent` carries its position unsigned, and a server
//! holds it on the framebuffer. A client shown two outputs, each on a
//! connection of its own, has a drag that leaves one for the other: the browser
//! keeps delivering a held drag's positions to the window it began in, past
//! that window's edge, so the position is left of the framebuffer, above it or
//! beyond its far edges, and it is where the pointer is on the output beyond.
//!
//! This private message is a `PointerEvent` with that position: the same
//! button mask, and the position signed, in the framebuffer's pixels as
//! `PointerEvent`'s is, continued past its edges at the same pitch. The server
//! puts it on whichever of the outputs the client is shown holds it, with the
//! buttons the connection holds still held, so a window dragged over the edge
//! arrives on the other output; a position on neither is held on the nearest.
//! It has no pseudo-encoding, because the server holds no state for it and has
//! nothing to answer: a client that knows the server is wlshare sends a
//! [`pointer`] where it would have sent a `PointerEvent`, while it shows a
//! second output beside the first. A `PointerEvent` stays what it is, held on
//! the connection's own output.

/// The message type; outside every registered type.
pub const MSG_POINTER: u8 = 0xE8;

/// The bytes of a `Pointer`, type included.
pub const POINTER_LEN: usize = 12;

/// Client → server `Pointer`: the pointer is at `x`, `y` of the framebuffer's
/// pixels, on it or past any of its edges, with `buttons` held.
///
/// | Offset | Type | Field |
/// |---|---|---|
/// | 0 | U8 | `0xE8` |
/// | 1 | U8 | button mask, as `PointerEvent`'s |
/// | 2 | U16 | padding |
/// | 4 | S32 | x, framebuffer pixels, negative left of the framebuffer |
/// | 8 | S32 | y, framebuffer pixels, negative above the framebuffer |
pub fn pointer(buttons: u8, x: i32, y: i32) -> [u8; POINTER_LEN] {
    let mut msg = [0u8; POINTER_LEN];
    msg[0] = MSG_POINTER;
    msg[1] = buttons;
    msg[4..8].copy_from_slice(&x.to_be_bytes());
    msg[8..12].copy_from_slice(&y.to_be_bytes());
    msg
}

/// The `Pointer` at the front of `buf`, whose first byte is [`MSG_POINTER`]:
/// its button mask, its position and its length, or `None` while it is not
/// all there.
pub fn parse(buf: &[u8]) -> Option<((u8, i32, i32), usize)> {
    debug_assert_eq!(buf.first(), Some(&MSG_POINTER));
    if buf.len() < POINTER_LEN {
        return None;
    }
    Some((
        (buf[1], crate::i32_at(buf, 4), crate::i32_at(buf, 8)),
        POINTER_LEN,
    ))
}

#[cfg(test)]
mod tests;
