//! The video encoding: the whole framebuffer as one stream, for a client that
//! would rather have a picture that moves than one that is lossless.
//!
//! A private encoding, [`crate::ENCODING_VIDEO`], which only a client that
//! lists it is ever sent. The stream is H.264, or VP9 at 4:4:4 where the
//! client lists [`crate::ENCODING_VP9`] beside it ([`Codec`]), and nothing
//! else in the list says what it is to be: the dial and every setting are the
//! server's. Its rectangle always covers the whole framebuffer, and its body
//! is a length word and one frame ([`frame_header`]):
//!
//! ```text
//! u32 length   the frame's bytes, at most MAX_BODY
//! u8[length]   one H.264 access unit, Annex B, or one VP9 frame
//! ```
//!
//! The rectangles of successive updates are one stream, each frame coded
//! against the frames before it, so none of them means anything alone. The
//! stream begins with a keyframe, H.264's an IDR picture with its sequence
//! and picture parameter sets ahead of it, and so does every picture a
//! decoder has to be able to start from: the first after the encoding is
//! listed or its codec changes, the first at a new framebuffer size, and the
//! one that answers a non-incremental request. No frame is held back for
//! another: each one in is one out, in the order coded.
//!
//! Every H.264 frame is 8-bit 4:2:0 converted from the framebuffer as BT.601
//! at studio swing, which the stream's VUI says so a decoder does not guess,
//! of the framebuffer's size rounded up to even sides: a decoder draws the
//! picture at the rectangle, cut to it from its top-left. Every VP9 frame is
//! profile 1, 8-bit 4:4:4, the same conversion, which its header says
//! (BT.601, studio swing), of the framebuffer's own size, one frame a
//! rectangle with none hidden. The client's pixel format does not apply to
//! this encoding; what it decodes to is its own business.
//!
//! A stream whose desktop has stopped changing is sent frames of no damage
//! that refine the picture it was left with, as any other frame of the
//! stream: nothing in the rectangle tells them apart, and a decoder decodes
//! them as it does the rest.

use thiserror::Error;

/// What a client's list asks the video stream to be coded as, beside
/// [`crate::ENCODING_VIDEO`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    /// The encoding alone: H.264 at 4:2:0.
    H264,
    /// `WLS9` ([`crate::ENCODING_VP9`]) beside it: VP9 at 4:4:4, profile 1.
    Vp9,
}

impl Codec {
    /// The codec `encodings` asks for, or `None` where the list does not name
    /// the video encoding.
    pub fn listed(encodings: &[i32]) -> Option<Self> {
        let has = |e: i32| encodings.contains(&e);
        has(crate::ENCODING_VIDEO).then(|| {
            if has(crate::ENCODING_VP9) {
                Self::Vp9
            } else {
                Self::H264
            }
        })
    }

    /// The list that asks for this stream: the encoding, and `WLS9` where it
    /// is VP9. A client puts it ahead of the rest of its list, and lists no
    /// tiles beside it.
    pub fn encodings(self) -> Vec<i32> {
        match self {
            Self::H264 => vec![crate::ENCODING_VIDEO],
            Self::Vp9 => vec![crate::ENCODING_VIDEO, crate::ENCODING_VP9],
        }
    }
}

/// The bytes of a rectangle's body before its frame: the length.
pub const FRAME_HEADER_LEN: usize = 4;

/// Why a video rectangle's body is not one.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum VideoFrameError {
    #[error("a video frame of {0} bytes, past the {max} bytes one can be", max = crate::MAX_BODY)]
    TooLong(usize),
}

/// The head of a video rectangle's body: the length of the frame that
/// follows.
pub fn frame_header(len: u32) -> [u8; FRAME_HEADER_LEN] {
    len.to_be_bytes()
}

/// The frame's length a video rectangle's body begins with: an error for a
/// length past [`crate::MAX_BODY`], which a server never sends.
pub fn parse_frame_header(header: &[u8; FRAME_HEADER_LEN]) -> Result<usize, VideoFrameError> {
    let len = crate::u32_at(header, 0) as usize;
    if len > crate::MAX_BODY {
        return Err(VideoFrameError::TooLong(len));
    }
    Ok(len)
}

#[cfg(test)]
mod tests;
