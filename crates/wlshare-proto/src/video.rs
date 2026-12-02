//! The video encoding: the whole framebuffer as one stream, for a client that
//! would rather have a picture that moves than one that is lossless.
//!
//! A private encoding, [`crate::ENCODING_VIDEO`], which only a client that
//! lists it is ever sent. The stream is H.264; or VP9 at 4:4:4 where the
//! client lists [`crate::ENCODING_VP9`] beside it; or H.264 at 4:4:4 in
//! three planes where it lists [`crate::ENCODING_PLANES`] ([`Codec`]), and
//! nothing else in the list says what it is to be: the dial and every setting
//! are the server's. Its rectangle always covers the whole framebuffer, and
//! its body is a length word and one frame ([`frame_header`]):
//!
//! ```text
//! u32 length   the frame's bytes, at most MAX_BODY
//! u8[length]   one H.264 access unit, Annex B, or one VP9 frame, or the
//!              three planes' access units behind their lengths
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
//!
//! # H.264 at 4:4:4, in three planes
//!
//! A colour sample for every pixel from an encoder that codes 4:2:0 and
//! nothing else, which is every hardware H.264 encoder, in streams any H.264
//! decoder takes. The picture at 4:4:4 is three planes, `Y`, `U` and `V`,
//! each the framebuffer's size, and each is a stream of its own, coded as
//! the H.264 above is: a picture at 4:2:0 whose luma is the plane and whose
//! chroma is 128 throughout, so a grey picture, of the framebuffer's size
//! rounded up to even sides, the plane's last column and row again past
//! them. A client decodes each with a decoder of its own and puts the three
//! back together a sample a pixel, with no sample of one worked out from
//! another's.
//!
//! The planes are grey pictures so that a decoder's own conversion to RGB
//! leaves them whole: grey is grey under any matrix and however chroma is
//! filled in between its samples, so a client that is handed its decoder's
//! picture already converted, as a browser is, reads each sample back off
//! the converted pixel, and need never be handed the samples themselves.
//! For that every sample of every plane is within luma's studio swing, 16
//! to 235, which each stream's VUI declares and a conversion spreads over 0
//! to 255 without clipping. `Y` is BT.601's luma at that swing. `U` and `V`
//! are its colour differences at 107 either side of 128, 21 to 235, where
//! studio swing would have them 112 either side, which runs past 235; so
//! they are this encoding's own, and no stream says what they are
//! ([`plane_samples`], which is the conversion):
//!
//! ```text
//! Y = 16  + (  66 R + 129 G +  25 B + 128 >> 8 )
//! U = 128 + ( -36 R -  71 G + 107 B + 128 >> 8 )
//! V = 128 + ( 107 R -  90 G -  17 B + 128 >> 8 )
//! ```
//!
//! and back, a pixel's `R`, `G` and `B` of 0 to 255 from its three samples:
//!
//! ```text
//! y = (Y - 16) / 219    u = (U - 128) / 214    v = (V - 128) / 214
//! R = 255 (y + 1.402 v)
//! G = 255 (y - 0.344136 u - 0.714136 v)
//! B = 255 (y + 1.772 u)
//! ```
//!
//! A plane's chroma is 128 as it is coded, and near it as it is decoded: an
//! encoder's loss can leave a sample of it a level or two off, as a
//! hardware encoder's does, so a converted pixel's three channels are not
//! always one value. Its sample is the pixel's luma under the matrix the
//! stream declares, BT.601's, which chroma has no part in; one channel
//! alone is the sample to within what that chroma moves it.
//!
//! A frame is the three planes' access units behind their lengths
//! ([`planes_header`], [`split_planes`]):
//!
//! ```text
//! u32 y, u32 u, u32 v   each plane's bytes: y never none, and the three
//!                       together the rest of the frame
//! u8[y]                 Y's access unit, Annex B
//! u8[u]                 U's access unit, or nothing
//! u8[v]                 V's access unit, or nothing
//! ```
//!
//! Every frame has `Y`'s. One without `U`'s or `V`'s leaves that plane as
//! its stream last had it: nothing of it changed, as nothing of either does
//! where a desktop's change has no colour in it. The picture after a frame
//! is the three planes as each last decoded. A keyframe is an IDR of all
//! three.

use thiserror::Error;

/// What a client's list asks the video stream to be coded as, beside
/// [`crate::ENCODING_VIDEO`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    /// The encoding alone: H.264 at 4:2:0.
    H264,
    /// `WLS9` ([`crate::ENCODING_VP9`]) beside it: VP9 at 4:4:4, profile 1.
    Vp9,
    /// `WLS4` ([`crate::ENCODING_PLANES`]) beside it: H.264 at 4:4:4, each
    /// of the picture's three planes a stream at 4:2:0.
    H264Planes,
}

/// Why a list's video stream is not one.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum VideoListError {
    #[error(
        "the list names both WLS9 and WLS4 beside the video, which are two codecs for one stream"
    )]
    TwoCodecs,
}

impl Codec {
    /// The codec `encodings` asks for, or `None` where the list does not name
    /// the video encoding. A list that names two codecs beside it is fatal:
    /// the stream is one.
    pub fn listed(encodings: &[i32]) -> Result<Option<Self>, VideoListError> {
        let has = |e: i32| encodings.contains(&e);
        if !has(crate::ENCODING_VIDEO) {
            return Ok(None);
        }
        Ok(Some(
            match (has(crate::ENCODING_VP9), has(crate::ENCODING_PLANES)) {
                (false, false) => Self::H264,
                (true, false) => Self::Vp9,
                (false, true) => Self::H264Planes,
                (true, true) => return Err(VideoListError::TwoCodecs),
            },
        ))
    }

    /// The list that asks for this stream: the encoding, and `WLS9` where it
    /// is VP9 or `WLS4` where it is H.264 in three planes. A client puts it
    /// ahead of the rest of its list, and lists no tiles beside it.
    pub fn encodings(self) -> Vec<i32> {
        match self {
            Self::H264 => vec![crate::ENCODING_VIDEO],
            Self::Vp9 => vec![crate::ENCODING_VIDEO, crate::ENCODING_VP9],
            Self::H264Planes => vec![crate::ENCODING_VIDEO, crate::ENCODING_PLANES],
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
    #[error("a frame of three planes in {0} bytes, which has no room for their lengths")]
    NoPlanes(usize),
    #[error("a frame of three planes with no Y plane")]
    NoLuma,
    #[error("planes of {planes} bytes in a frame that has {left} after their lengths")]
    PlanesNotTheFrame { planes: u64, left: usize },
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

/// The planes of a picture at 4:4:4, and so the streams of
/// [`Codec::H264Planes`]: `Y`, `U` and `V`, in that order everywhere.
pub const PLANES: usize = 3;

/// The bytes of a frame of three planes before the first's access unit: the
/// three lengths.
pub const PLANES_HEADER_LEN: usize = 4 * PLANES;

/// A pixel's three samples under [`Codec::H264Planes`], `Y`, `U` and `V`:
/// BT.601's luma at studio swing, 16 to 235, and its colour differences at
/// 107 either side of 128, 21 to 235, so that each is within luma's swing. A
/// grey pixel's `U` and `V` are 128 exactly.
#[inline]
pub fn plane_samples(b: u8, g: u8, r: u8) -> [u8; PLANES] {
    let (b, g, r) = (i32::from(b), i32::from(g), i32::from(r));
    [
        16 + ((66 * r + 129 * g + 25 * b + 128) >> 8),
        128 + ((-36 * r - 71 * g + 107 * b + 128) >> 8),
        128 + ((107 * r - 90 * g - 17 * b + 128) >> 8),
    ]
    .map(|sample| sample as u8)
}

/// The head of a frame of three planes: the length of each plane's access
/// unit, none for a plane the frame has nothing of.
pub fn planes_header(lengths: [u32; PLANES]) -> [u8; PLANES_HEADER_LEN] {
    let mut header = [0; PLANES_HEADER_LEN];
    for (word, length) in header.as_chunks_mut::<4>().0.iter_mut().zip(lengths) {
        *word = length.to_be_bytes();
    }
    header
}

/// A frame of three planes apart: each plane's access unit, `Y`'s always
/// and the others' where the frame has them. An error for a frame with no
/// `Y`, or whose planes are not the whole of it, which a server never
/// sends.
pub fn split_planes(frame: &[u8]) -> Result<[Option<&[u8]>; PLANES], VideoFrameError> {
    let Some((header, mut units)) = frame.split_first_chunk::<PLANES_HEADER_LEN>() else {
        return Err(VideoFrameError::NoPlanes(frame.len()));
    };
    let lengths: [usize; PLANES] = std::array::from_fn(|n| crate::u32_at(header, 4 * n) as usize);
    if lengths[0] == 0 {
        return Err(VideoFrameError::NoLuma);
    }
    let planes: u64 = lengths.iter().map(|length| *length as u64).sum();
    if planes != units.len() as u64 {
        return Err(VideoFrameError::PlanesNotTheFrame {
            planes,
            left: units.len(),
        });
    }
    Ok(lengths.map(|length| {
        let (unit, rest) = units.split_at(length);
        units = rest;
        (length > 0).then_some(unit)
    }))
}

#[cfg(test)]
mod tests;
