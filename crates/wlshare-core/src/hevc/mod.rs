//! HEVC at 4:4:4: Main 4:4:4, the range extensions' profile
//! (`general_profile_idc` 4) with a colour sample for every pixel
//! (`chroma_format_idc` 3) at eight bits, in the one shape hevc-wasm decodes
//! in the page ([`shape`]), every frame at the quantizer it is handed,
//! HEVC's 0 to 51, one frame in and one out, as the hardware's H.264 is
//! coded.
//!
//! **Its encoder** is a Mac's hardware, through VideoToolbox
//! ([`crate::videotoolbox`]), an encoding agent's there: it codes the shape
//! in low-latency mode (`docs/video-performance.md`, HEVC at 4:4:4 in
//! hevc-wasm's shape). No encoder of it is written for Linux, whose
//! hardware encoders found so far code other shapes (NVENC's), or were not
//! tried (Intel's `VAProfileHEVCMain444`).
//!
//! A daemon codes it for a client that takes it (`WLH4` beside `WLS4`) where
//! its encoding agent says it codes it, one on a Mac whose VideoToolbox does
//! ([`crate::agent::link::Codes`]), and sends it as the video encoding's
//! frames in HEVC (`wlshare-proto`'s `video::Codec::Hevc`).
//!
//! **The mock** ([`Mock`]) is the tests': an encoder behind the agent's
//! stream at 4:4:4 ([`crate::agent::link::Codec::Hevc`]) on Linux, where
//! there is none, so that what the link at 4:4:4 tells that encoder is
//! tested there, and a daemon's choice of it with it. No agent's binary
//! codes by it. A stream a decoder takes is libx265's in the daemon's tests
//! (its `h264/x265.rs`), which hold the video's whole way to it.
//! The mock takes a stream's picture as that encoder does, three planes at the
//! picture's own size ([`Format::I444`]), and makes of every frame a record
//! of what it was handed ([`Frame`]): what was asked of it, which of its
//! stream's frames it is, how many of the picture's blocks changed, and a
//! digest of every sample. It is no HEVC and nothing a decoder takes, and it
//! starts with [`MAGIC`], which no Annex B stream does. Two mocks handed the
//! same pictures and asked the same of them make the same bytes, which is
//! what holds an agent's copy of a picture to the daemon's.

pub mod shape;

use crate::h264::{Backend, Format, Planes};

/// What every mock frame starts with.
pub const MAGIC: [u8; 4] = *b"MOCK";

/// Main 4:4:4 as a stream's parameter sets name it: `general_profile_idc`,
/// the range extensions'.
pub const PROFILE_IDC: u8 = 4;

/// Main 4:4:4's `chroma_format_idc`: 4:4:4.
pub const CHROMA_FORMAT_IDC: u8 = 3;

/// Main 4:4:4's bits a sample.
pub const BIT_DEPTH: u8 = 8;

/// The coarsest of HEVC's quantizers.
pub const COARSEST: u8 = 51;

/// A mock frame's bytes.
pub const FRAME: usize = 29;

/// [`Frame::bytes`]' flags.
const KEYFRAME: u8 = 1;
const REFINE: u8 = 2;

/// What a mock makes of a frame, big-endian as the agent's link is: [`MAGIC`];
/// the profile it stands for, [`PROFILE_IDC`], [`CHROMA_FORMAT_IDC`] and
/// [`BIT_DEPTH`], a byte each; a flags byte, 1 for a keyframe and 2 for a
/// refinement; the quantizer; the frame's number, a `u32`; the picture's
/// width and height, each `u16`; the blocks that changed, a `u32`; and the
/// digest, a `u64`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    /// A keyframe: one asked for, or a stream's first.
    pub keyframe: bool,
    /// The encoder was to look at every block again
    /// ([`Planes::refine`]).
    pub refine: bool,
    /// The quantizer asked, 0 to [`COARSEST`].
    pub quantizer: u8,
    /// Which of its stream's frames this is, the first 0.
    pub number: u32,
    /// The picture's size.
    pub size: (u16, u16),
    /// How many of the picture's 16×16 blocks were written into since the
    /// frame before ([`Planes::still`]): all of them for a stream's first.
    pub changed: u32,
    /// Every sample of the picture, luma and then U and then V, row by row.
    pub digest: u64,
}

impl Frame {
    /// The frame as a mock writes it.
    pub fn bytes(&self) -> [u8; FRAME] {
        let mut bytes = [0; FRAME];
        bytes[..4].copy_from_slice(&MAGIC);
        bytes[4..7].copy_from_slice(&[PROFILE_IDC, CHROMA_FORMAT_IDC, BIT_DEPTH]);
        bytes[7] = if self.keyframe { KEYFRAME } else { 0 } | if self.refine { REFINE } else { 0 };
        bytes[8] = self.quantizer;
        bytes[9..13].copy_from_slice(&self.number.to_be_bytes());
        bytes[13..15].copy_from_slice(&self.size.0.to_be_bytes());
        bytes[15..17].copy_from_slice(&self.size.1.to_be_bytes());
        bytes[17..21].copy_from_slice(&self.changed.to_be_bytes());
        bytes[21..].copy_from_slice(&self.digest.to_be_bytes());
        bytes
    }

    /// A mock's frame read: an error for bytes that are none, which a
    /// stream of HEVC's is, and for a quantizer or a picture's size no
    /// mock takes.
    pub fn read(bytes: &[u8]) -> anyhow::Result<Self> {
        let bytes: &[u8; FRAME] = bytes
            .try_into()
            .map_err(|_| anyhow::anyhow!("{} bytes are no mock frame's {FRAME}", bytes.len()))?;
        anyhow::ensure!(bytes[..4] == MAGIC, "a frame that is no mock's");
        anyhow::ensure!(
            bytes[4..7] == [PROFILE_IDC, CHROMA_FORMAT_IDC, BIT_DEPTH],
            "a mock frame of profile {}, chroma format {} and {} bits, which is not Main 4:4:4",
            bytes[4],
            bytes[5],
            bytes[6]
        );
        anyhow::ensure!(
            bytes[7] & !(KEYFRAME | REFINE) == 0,
            "a mock frame's flags are not {}",
            bytes[7]
        );
        let u16_at = |at: usize| u16::from_be_bytes([bytes[at], bytes[at + 1]]);
        let u32_at = |at: usize| {
            u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
        };
        anyhow::ensure!(
            bytes[8] <= COARSEST,
            "a mock frame at {}, which is no HEVC quantizer",
            bytes[8]
        );
        let size = (u16_at(13), u16_at(15));
        anyhow::ensure!(
            size.0 > 0 && size.1 > 0,
            "a mock frame of a {}x{} picture, which is none HEVC codes",
            size.0,
            size.1
        );
        Ok(Self {
            keyframe: bytes[7] & KEYFRAME != 0,
            refine: bytes[7] & REFINE != 0,
            quantizer: bytes[8],
            number: u32_at(9),
            size,
            changed: u32_at(17),
            digest: u64::from(u32_at(21)) << 32 | u64::from(u32_at(25)),
        })
    }
}

/// The NAL units of an Annex B access unit, in order, each from its
/// two-byte header to the start code after it, trailing zeros and all.
pub fn nal_units(unit: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut at = 0;
    while at + 3 <= unit.len() {
        if unit[at..at + 3] == [0, 0, 1] {
            starts.push(at + 3);
            at += 3;
        } else {
            at += 1;
        }
    }
    starts
        .iter()
        .enumerate()
        .map(|(n, &start)| {
            let end = starts.get(n + 1).map_or(unit.len(), |next| next - 3);
            &unit[start..end.max(start)]
        })
        .collect()
}

/// The NAL unit types of an Annex B access unit of HEVC, in order.
pub fn nal_types(unit: &[u8]) -> Vec<u8> {
    nal_units(unit)
        .into_iter()
        .filter_map(|nal| nal.first().map(|header| header >> 1 & 0x3f))
        .collect()
}

/// Whether an access unit of HEVC holds an IDR picture, of either of its
/// types (`IDR_W_RADL`, `IDR_N_LP`): what a keyframe is in the shape.
pub fn is_idr(unit: &[u8]) -> bool {
    nal_types(unit)
        .iter()
        .any(|&t| t == IDR_W_RADL || t == IDR_N_LP)
}

/// The NAL unit types of an IDR picture's slices.
pub const IDR_W_RADL: u8 = 19;
pub const IDR_N_LP: u8 = 20;

/// The NAL unit types of a predicted picture's slices, the two the shape
/// has after its IDR: `TRAIL_N` and `TRAIL_R`.
pub const TRAIL: [u8; 2] = [0, 1];

/// The mock of one stream's encoder: the picture's size, and how many
/// frames it has made.
pub struct Mock {
    size: (u16, u16),
    frames: u32,
}

impl Mock {
    /// A mock over a `width`×`height` picture.
    pub fn open((width, height): (usize, usize)) -> anyhow::Result<Self> {
        match (u16::try_from(width), u16::try_from(height)) {
            (Ok(width @ 1..), Ok(height @ 1..)) => Ok(Self {
                size: (width, height),
                frames: 0,
            }),
            _ => anyhow::bail!("a {width}x{height} picture is none HEVC codes"),
        }
    }
}

impl Backend for Mock {
    fn planes(&mut self, width: u16, height: u16) -> Planes {
        Planes::new(Format::I444, width, height)
    }

    fn frame(
        &mut self,
        planes: &mut Planes,
        keyframe: bool,
        quantizer: u8,
        out: &mut Vec<u8>,
    ) -> anyhow::Result<bool> {
        let (w, h) = (usize::from(self.size.0), usize::from(self.size.1));
        anyhow::ensure!(
            planes.format == Format::I444 && planes.coded == (w, h),
            "planes of a {}x{} picture in {:?} were handed to an HEVC stream of a {w}x{h} one at 4:4:4",
            planes.coded.0,
            planes.coded.1,
            planes.format
        );
        anyhow::ensure!(quantizer <= COARSEST, "{quantizer} is no HEVC quantizer");
        let frame = Frame {
            // A stream's first frame predicts from nothing, whatever is
            // asked.
            keyframe: keyframe || self.frames == 0,
            refine: planes.refine,
            quantizer,
            number: self.frames,
            size: self.size,
            changed: planes.still.iter().filter(|frames| **frames == 0).count() as u32,
            digest: digest(planes),
        };
        out.extend_from_slice(&frame.bytes());
        self.frames = self.frames.wrapping_add(1);
        Ok(true)
    }
}

/// A digest of every sample of `planes`' picture, each plane's rows in
/// turn and nothing of what lies past a row's end: eight samples at a time,
/// then a row's last few one by one.
fn digest(planes: &Planes) -> u64 {
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let (w, h) = planes.coded;
    let mut digest: u64 = 0xcbf2_9ce4_8422_2325;
    let mut take = |word: u64| {
        digest = (digest ^ word).wrapping_mul(PRIME);
        digest ^= digest >> 29;
    };
    for plane in planes.split() {
        for row in plane.chunks(planes.stride).take(h) {
            let (words, rest) = row[..w].as_chunks::<8>();
            for word in words {
                take(u64::from_le_bytes(*word));
            }
            for sample in rest {
                take(u64::from(*sample));
            }
        }
    }
    digest
}

#[cfg(test)]
mod tests {
    use super::*;

    /// NAL units and their types are read off the start codes, three
    /// bytes or four, an IDR of either type known as one.
    #[test]
    fn nal_units_are_read_off_annex_b_start_codes() {
        let unit = [
            0, 0, 0, 1, 0x40, 1, 0xAA, 0, 0, 1, 0x42, 1, 0, 0, 0, 1, 0x28, 1, 0x80,
        ];
        assert_eq!(
            nal_units(&unit),
            [&[0x40, 1, 0xAA][..], &[0x42, 1, 0], &[0x28, 1, 0x80]]
        );
        assert_eq!(nal_types(&unit), [32, 33, 20]);
        assert!(is_idr(&unit));
        assert!(is_idr(&[0, 0, 1, 0x26, 1]));
        assert!(!is_idr(&[0, 0, 1, 0x02, 1]));
        assert!(nal_types(&[1, 2, 3]).is_empty());
    }

    /// A frame's bytes are the layout's, field by field, and read back as
    /// they were written; bytes that are no mock's, an HEVC stream's among
    /// them, are refused, as a quantizer past HEVC's and a picture with no
    /// width or no height are, which a mock takes none of.
    #[test]
    fn a_frame_is_its_layouts_bytes() {
        let frame = Frame {
            keyframe: true,
            refine: false,
            quantizer: 26,
            number: 0x0102_0304,
            size: (1921, 1081),
            changed: 0x0A0B_0C0D,
            digest: 0x1112_1314_1516_1718,
        };
        let bytes = frame.bytes();
        assert_eq!(
            bytes,
            [
                b'M', b'O', b'C', b'K', 4, 3, 8, 1, 26, 1, 2, 3, 4, 0x07, 0x81, 0x04, 0x39, 0x0A,
                0x0B, 0x0C, 0x0D, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18
            ]
        );
        assert_eq!(Frame::read(&bytes).unwrap(), frame);
        let refining = Frame {
            keyframe: false,
            refine: true,
            ..frame
        };
        assert_eq!(refining.bytes()[7], 2);
        assert_eq!(Frame::read(&refining.bytes()).unwrap(), refining);

        assert!(Frame::read(&bytes[..FRAME - 1]).is_err());
        // A parameter set behind a start code, as a stream of HEVC opens.
        let mut stream = bytes;
        stream[..6].copy_from_slice(&[0, 0, 0, 1, 0x40, 1]);
        assert!(Frame::read(&stream).is_err());
        for (at, value) in [(4, 1), (5, 1), (6, 10), (7, 4), (8, COARSEST + 1)] {
            let mut other = bytes;
            other[at] = value;
            assert!(Frame::read(&other).is_err(), "byte {at} at {value}");
        }
        let mut coarsest = bytes;
        coarsest[8] = COARSEST;
        assert_eq!(Frame::read(&coarsest).unwrap().quantizer, COARSEST);
        for side in [13, 15] {
            let mut flat = bytes;
            flat[side..side + 2].copy_from_slice(&[0, 0]);
            assert!(Frame::read(&flat).is_err(), "no side at byte {side}");
        }
    }

    /// A mock takes its own picture at 4:4:4 and no other, at HEVC's
    /// quantizers, and makes a frame of every one: the first a keyframe
    /// whatever is asked, each numbered, and each saying what was asked of
    /// it and how many blocks changed.
    #[test]
    fn a_mock_makes_a_frame_of_what_it_is_handed() {
        let mut mock = Mock::open((33, 17)).unwrap();
        let mut out = Vec::new();
        for mut wrong in [
            Planes::new(Format::Nv12, 33, 17),
            Planes::new(Format::I444, 34, 17),
        ] {
            assert!(mock.frame(&mut wrong, false, 20, &mut out).is_err());
        }
        let mut planes = mock.planes(33, 17);
        assert_eq!((planes.format, planes.coded), (Format::I444, (33, 17)));
        assert!(mock.frame(&mut planes, false, 52, &mut out).is_err());
        assert!(out.is_empty(), "nothing of a frame refused");

        let mut next = |planes: &mut Planes, keyframe, quantizer| {
            let mut out = vec![7];
            assert!(mock.frame(planes, keyframe, quantizer, &mut out).unwrap());
            assert_eq!(out[0], 7, "a frame is appended");
            planes.coded_frame();
            Frame::read(&out[1..]).unwrap()
        };
        let first = next(&mut planes, false, 51);
        assert_eq!(
            first,
            Frame {
                keyframe: true,
                refine: false,
                quantizer: 51,
                number: 0,
                size: (33, 17),
                // Three blocks across and two down, every one new.
                changed: 6,
                digest: first.digest,
            }
        );
        // Nothing changed: a frame all the same, as the hardware makes one.
        let second = next(&mut planes, false, 0);
        assert_eq!(
            (second.keyframe, second.quantizer, second.number),
            (false, 0, 1)
        );
        assert_eq!((second.changed, second.digest), (0, first.digest));
        planes.refine = true;
        planes.touch((32, 16), (33, 17));
        let third = next(&mut planes, true, 30);
        assert!(third.keyframe && third.refine);
        assert_eq!((third.number, third.changed), (2, 1));
        assert!(!planes.refine);

        for none in [(0, 10), (10, 0), (65536, 10)] {
            assert!(Mock::open(none).is_err(), "{none:?}");
        }
    }

    /// The digest is of every sample of the picture, whichever plane and
    /// wherever in its row, and of nothing past a row's end.
    #[test]
    fn the_digest_is_every_sample_of_the_picture() {
        // A row of two words and five samples more.
        let (w, h) = (21, 3);
        let mut planes = Planes::new(Format::I444, w, h);
        assert!(planes.stride > usize::from(w));
        let mut seen = vec![digest(&planes)];
        let stride = planes.stride;
        for plane in 0..3 {
            for row in 0..usize::from(h) {
                for x in 0..usize::from(w) {
                    planes.split_mut()[plane][row * stride + x] ^= 0x40;
                    let now = digest(&planes);
                    assert!(
                        !seen.contains(&now),
                        "plane {plane}, row {row}, sample {x} is not in the digest"
                    );
                    seen.push(now);
                }
                // Past the row's end is no sample of the picture's.
                let last = *seen.last().unwrap();
                planes.split_mut()[plane][row * stride + usize::from(w)] ^= 0x40;
                assert_eq!(digest(&planes), last);
            }
        }
        // And the same picture again is the same digest.
        let again = Planes::new(Format::I444, w, h);
        assert_eq!(digest(&again), seen[0]);
    }
}
