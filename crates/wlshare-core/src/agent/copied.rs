//! The daemon's pictures sent to its agent where the kernel has no
//! `MSG_ZEROCOPY`, which is everywhere but Linux: copied into the socket's
//! buffers, as Linux's are where its kernel copies anyway
//! (`zerocopy.rs`, which is this module on Linux). Nothing on the link
//! changes. The daemon runs on Linux alone, so this is its end of the link
//! built for an agent's tests elsewhere (a Mac's), which hold the agent's
//! end to the daemon's own.

use std::io::IoSlice;

use crate::agent::link::{Timed, write_all_vectored};

/// A connection's sends, every one copied: none is ever in the kernel's
/// hands past the call that made it.
#[derive(Debug)]
pub struct ZeroCopy;

impl ZeroCopy {
    /// The sends of `stream`, copied.
    pub fn new(_stream: &std::net::TcpStream) -> std::io::Result<Self> {
        Ok(Self)
    }

    /// In the tests: a failed frame holds no pages, so nothing is told.
    #[cfg(test)]
    pub(crate) fn hold(&mut self, _freed: std::sync::mpsc::Sender<()>) {}

    /// Whether the stream sends zero-copy: never.
    pub fn on(&self) -> bool {
        false
    }

    /// Send every byte of `slices`, in order, copied.
    pub fn send(
        &mut self,
        link: &mut Timed<'_>,
        slices: &mut [IoSlice<'_>],
    ) -> std::io::Result<()> {
        write_all_vectored(link, slices)
    }

    /// Nothing to wait for: the kernel holds no page of what was sent.
    pub fn settle(&mut self, _link: &Timed<'_>) -> std::io::Result<()> {
        Ok(())
    }

    /// Whether pages sent are still in the kernel's hands: never.
    pub fn pending(&self) -> bool {
        false
    }

    /// After a frame has failed: the kernel holds none of `buffers`, which
    /// are freed at once.
    pub fn abandon(&mut self, _stream: &std::net::TcpStream, buffers: Vec<Vec<u8>>) {
        drop(buffers);
    }
}

/// Whether every zero-copy call of the tests is sure to be taken: none is
/// made.
#[cfg(test)]
pub(crate) fn unlimited() -> bool {
    false
}
