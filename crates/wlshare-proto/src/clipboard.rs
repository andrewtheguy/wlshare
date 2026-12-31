//! The clipboard answer: whether the text a client put on the desktop's
//! clipboard is there.
//!
//! Extended Clipboard has no acknowledgement. A client notifies, the server
//! requests, the client provides, and nothing comes back, so a client cannot
//! tell a clipboard the compositor took from one it never did: the client was
//! not the desktop's, the compositor offers no data-control, or another
//! application took the selection before the compositor got to this one.
//!
//! This private message is that answer. The server sends one [`answer`] for
//! every provide the client sends, in the order the provides came: taken once
//! the compositor has made the text its selection, and not taken where it will
//! not, a provide that carries no text among them. It has no pseudo-encoding,
//! because there is nothing to ask for: the server sends it to every client
//! whose list carried the protocol version ([`crate::version`]), and to no
//! other, since a client of standard RFB reads the type as an error.

/// The message type; outside every registered type.
pub const MSG_CLIPBOARD_ANSWER: u8 = 0xE9;

/// The bytes of a `ClipboardAnswer`, its type included.
pub const ANSWER_LEN: usize = 2;

/// Server → client `ClipboardAnswer`: the client's next unanswered provide is
/// the desktop's clipboard (`taken`), or will not be.
///
/// | Offset | Type | Field |
/// |---|---|---|
/// | 0 | U8 | `0xE9` |
/// | 1 | U8 | `1` taken, `0` not taken |
pub fn answer(taken: bool) -> [u8; ANSWER_LEN] {
    [MSG_CLIPBOARD_ANSWER, u8::from(taken)]
}

/// The `ClipboardAnswer` at the front of `buf`, whose first byte is
/// [`MSG_CLIPBOARD_ANSWER`]: whether the provide was taken, and its length, or
/// `None` while it is not all there. A byte other than `0` or `1` is read as
/// not taken.
pub fn parse(buf: &[u8]) -> Option<(bool, usize)> {
    debug_assert_eq!(buf.first(), Some(&MSG_CLIPBOARD_ANSWER));
    let &taken = buf.get(1)?;
    Some((taken == 1, ANSWER_LEN))
}

#[cfg(test)]
mod tests;
