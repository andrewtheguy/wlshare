//! H.264 for the video stream and for the tiles picture's moving regions: the
//! host's hardware encoder through libva itself ([`vaapi`]), where the host
//! has one, and libx264 through its own API ([`x264`]) where it has none; or,
//! experimentally, the same encoders on another machine, through the agent
//! that machine runs ([`remote`]). The encoders and the agent's link are
//! `wlshare-core`'s, which the agent is built on too; the choice between
//! them and the picture's conversion are here, and with them the choice of
//! HEVC at 4:4:4 over H.264 in three planes for the picture at 4:4:4, where
//! the client takes it and the agent, a Mac's, codes it ([`FullChroma`]).
//!
//! The video stream is one stream over the whole desktop
//! ([`crate::rfb::video`]), and a region of the tiles picture one over its
//! rectangle alone ([`crate::rfb::tiles`]), each coded by the [`VideoCoder`]
//! the daemon hands its encoder. This is that coder. On a host whose GPU has
//! an H.264 encoder a VA-API driver reaches — Intel's iHD, AMD's Mesa — a
//! picture that moves costs the processor its conversion to NV12 and nothing
//! of the search. On a host with none, libx264 at `superfast`, its motion
//! searched over 128 pixels, codes it, set for the processor's time ahead of
//! the bytes ([`x264`]): in about two fifths of `ultrafast`'s bytes for about
//! a quarter more of its processor time.
//!
//! **What a stream is.** Every frame at the quantizer its encode is handed,
//! from the dial it is asked at, with no bitrate and nothing dropped: the
//! 1–100 dial maps onto QP 40 down to 16, finest last ([`qp`]). The quantizer
//! moves between any two frames with no keyframe, which is what lets the walk
//! ([`crate::walk`]) give a link's quality up and take it back on a running
//! stream. Neither library's usual wrapper does this: libavcodec fixes the
//! quantizer when it opens an encoder, its `h264_vaapi` and its libx264 alike,
//! so each backend here is the library's own API. No B-frames, one frame in
//! and one out, so a frame is on the wire the moment it is coded: the
//! hardware's at High profile with CABAC, one slice, the frame before as its
//! one reference; libx264's at High profile too, with CAVLC, its
//! `zerolatency` tuning, no scene cut, and
//! [`wlshare_core::h264::encoder_threads`] threads, as slices. BT.601 at studio swing, said in
//! the stream's VUI. The picture coded is the stream's rounded up to even
//! sides, which libx264 requires and 4:2:0 cannot crop below: a picture of an
//! odd width or height is coded a pixel larger, its last row again below it
//! and black to its right, and the gateway clips it. Each frame is one Annex B
//! access unit, the parameter sets ahead of every IDR, and the first frame of
//! a stream is one. No AUD; no SEI from the hardware, and from libx264 the one
//! naming its version and options, ahead of a stream's first IDR, which a
//! decoder passes over.
//!
//! **Which encoder.** The daemon looks once, at startup ([`Encoder::find`]):
//! with `video_encoder` at `prefer-hardware`, its default, each render node
//! in turn, the shader encoder
//! first, which sends the fewer bytes for the closer picture, and the
//! low-power one after it, Intel's fixed-function block, each at the
//! highest quality level its driver has ([`vaapi`]) and each tried on two
//! frames of a small picture at two quantizers, since a driver lists more
//! than it will code; with none working, or at `prefer-software`, libx264,
//! tried the
//! same way. What works is what every session uses; with nothing working the
//! daemon does not start, since neither the video stream nor a region has
//! another codec. The low-power block codes a constant quantizer without the
//! HuC firmware, which only bitrate control needs. A daemon whose
//! `[enc_agent]` table is enabled looks for nothing here: every stream is
//! the agent's, which chooses between its own hardware and libx264 as the
//! daemon would, by `video_encoder` ([`remote::Agent::software`]); its
//! encoder is tried the same way, and a daemon whose agent is away starts
//! all the same and says so, since the agent may be back before a session
//! needs it; one whose agent answers with an encoder that fails the trial
//! does not start, having no other. A daemon whose table is not enabled
//! asks the agent for nothing, whatever this machine lacks.
//!
//! **Failure ends the session.** A coder that cannot be opened, refuses a
//! stream or fails one midway fails the encode of the picture it codes
//! ([`crate::rfb::video::VideoEncoder`], [`crate::rfb::tiles::TilesEncoder`]),
//! and with it the session that asked for the picture. Each session opens
//! the device itself ([`Encoder::coder`]), so a VA display is one session's and
//! the sessions share nothing of it. An agent is no exception and has no
//! stand-in: away, or failing a frame, it fails the stream, and the next
//! session asks it again. Falling back to this machine's encoders while it
//! is away is on the roadmap.
//!
//! Tested against libavcodec's own H.264 decoder ([`crate::decode`]), which
//! shares nothing with either encoder: libx264's on every machine, the
//! hardware's where there is one, its test saying so and passing where there
//! is not, since the machines that build this seldom have one, or failing
//! there where the machine is said to have one ([`vaapi::required`]). An agent's
//! stream with libx264 behind the agent, on loopback, on every machine: held
//! byte for byte to libx264's own, so the link adds and loses nothing. HEVC
//! at 4:4:4, which only a Mac's hardware codes, by libx265 in the tests alone
//! (`x265`), behind an agent, and read back by libavcodec.

pub(crate) mod picture;
mod three_planes;
#[cfg(test)]
mod x265;

use std::path::PathBuf;
use std::sync::Arc;

use crate::rfb::{CoderError, VideoCoder, VideoStream};
use anyhow::Context as _;
use log::{info, warn};
use wlshare_core::agent::client as remote;
use wlshare_core::agent::link::Codec;
pub use wlshare_core::h264::nal_types;
use wlshare_core::h264::{Backend, Format, Planes, vaapi, x264};
use wlshare_proto::video::Codec as VideoCodec;

/// The H.264 encoder the startup found, which every session's coder opens.
#[derive(Debug)]
pub enum Encoder {
    /// The host's GPU, through libva.
    Vaapi {
        /// The render node, `/dev/dri/renderD128` or a sibling.
        device: PathBuf,
        /// Whether the low-power encoder is the one that works.
        low_power: bool,
    },
    /// libx264, on the processor.
    X264,
    /// Another machine's encoders, through the agent it runs.
    Remote(remote::Agent),
}

/// The picture the probe codes two frames of, small enough for any encoder.
const PROBE_SIZE: (u16, u16) = (64, 64);

impl Encoder {
    /// The encoder the video stream and the tiles' regions are coded by: the
    /// hardware's where `hardware` asks for it and [`vaapi::find`] finds one,
    /// libx264 otherwise, each tried on two frames first. An error with
    /// neither working.
    ///
    /// With an `agent`, the agent's and no other, asked for its hardware
    /// where `hardware` asks for it and for libx264 where not, whether or
    /// not it answers now: an agent that opens no stream — away, of another
    /// key, or with no encoder it can open, which it says before a stream is
    /// one — is said to, and is the encoder all the same, since a session is
    /// what finds out whether it is there when needed. One that
    /// opens a stream is there, and its encoder is tried as any is: failing
    /// the trial it is no encoder, and with no other the daemon does not
    /// start, as it does not on a host where nothing works. The trial waits
    /// no longer on an agent that says nothing than the link's own limits on
    /// a connection, a handshake and a frame.
    pub fn find(hardware: bool, agent: Option<remote::Agent>) -> anyhow::Result<Self> {
        if let Some(agent) = agent {
            let agent = if hardware { agent } else { agent.software() };
            let encoder = Self::Remote(agent.clone());
            match encoder.trial_stream() {
                Err(e) => warn!(
                    "{e:#}: a session that needs H.264 fails until it answers, since a daemon set to an agent has no other encoder"
                ),
                Ok(stream) => {
                    Self::trial(stream).with_context(|| {
                        format!(
                            "the encoding agent at {} answers and its encoder fails its trial, and a daemon set to an agent has no other",
                            agent.address()
                        )
                    })?;
                    info!(
                        "H.264: the agent at {}, experimental, by {}",
                        agent.address(),
                        if hardware {
                            "its hardware where it has some, libx264 where not"
                        } else {
                            "libx264, video_encoder being prefer-software"
                        }
                    );
                }
            }
            return Ok(encoder);
        }
        if !hardware {
            info!("video_encoder is prefer-software: the hardware H.264 encoder is not looked for");
        } else if let Some(encoder) = Self::hardware() {
            return Ok(encoder);
        }
        Self::X264
            .try_frames()
            .context("no H.264 encoder: libx264 codes nothing here")?;
        info!("software H.264: libx264 at {}", x264::PRESET);
        Ok(Self::X264)
    }

    /// This host's hardware encoder, where VA-API has one that works: each
    /// render node's in turn, tried on two frames ([`vaapi::find`]).
    fn hardware() -> Option<Self> {
        let vaapi = |device: &std::path::Path, low_power| Self::Vaapi {
            device: device.to_owned(),
            low_power,
        };
        vaapi::find(|device, low_power| vaapi(device, low_power).try_frames())
            .map(|(device, low_power)| vaapi(&device, low_power))
    }

    /// What codes the streams, for the log: `H.264 by …`.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Vaapi { .. } => "the hardware",
            Self::X264 => "libx264",
            Self::Remote(_) => "the encoding agent",
        }
    }

    /// Open a coder and code two frames of a small picture of noise with it:
    /// an IDR at the dial's middle and a P frame at its fine end, each decoded
    /// by libavcodec and its median macroblock held to the QP asked, so an
    /// encoder that cannot move its quantizer between frames is not one.
    fn try_frames(&self) -> anyhow::Result<()> {
        Self::trial(self.trial_stream()?)
    }

    /// A stream over the trial's picture, opened: for an agent, that it is
    /// there, holds the key and has an encoder.
    fn trial_stream(&self) -> anyhow::Result<Box<dyn VideoStream>> {
        let (w, h) = PROBE_SIZE;
        self.coder()?.open(w, h).map_err(|e| anyhow::anyhow!("{e}"))
    }

    /// The trial of an encoder, on a stream of it over the trial's picture
    /// ([`Self::try_frames`]).
    fn trial(mut stream: Box<dyn VideoStream>) -> anyhow::Result<()> {
        let (w, h) = PROBE_SIZE;
        let mut decoder = crate::decode::Decoder::with_qps()?;
        for (n, (quality, nal, kind)) in [(50, 5, "an IDR picture"), (100, 1, "a P frame")]
            .into_iter()
            .enumerate()
        {
            // A new picture each frame, so the P frame's macroblocks are coded
            // and not skipped at the first's quantizer.
            stream
                .read_bgrx(
                    &noise(w.into(), h.into(), 0x9E37_79B9 + n as u32),
                    usize::from(w) * 4,
                    None,
                )
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            let mut out = Vec::new();
            anyhow::ensure!(
                stream
                    .encode(n == 0, quality, &mut out)
                    .map_err(|e| anyhow::anyhow!("{e}"))?,
                "the encoder made no frame {n}"
            );
            anyhow::ensure!(nal_types(&out).contains(&nal), "frame {n} is not {kind}");
            let mut blocks = decoder.qps(&out).context("decoding a trial frame")?;
            blocks.sort_unstable();
            let asked = i32::from(qp(quality));
            let median = blocks.get(blocks.len() / 2).copied();
            anyhow::ensure!(
                median == Some(asked),
                "frame {n} was asked QP {asked} and coded at {median:?}"
            );
        }
        Ok(())
    }

    /// A coder for one session: for the hardware, its own VA display on the
    /// device.
    pub fn coder(&self) -> anyhow::Result<Coder> {
        Ok(match self {
            Self::Vaapi { device, low_power } => {
                Coder::Vaapi(Arc::new(vaapi::Display::open(device)?), *low_power)
            }
            Self::X264 => Coder::X264,
            Self::Remote(agent) => Coder::Remote(agent.clone()),
        })
    }
}

/// One session's H.264 coder: for the hardware, a VA display, which each of
/// its streams takes an encoder on; for libx264, nothing until a stream; for
/// an agent, where it is, each stream a connection to it.
pub enum Coder {
    Vaapi(Arc<vaapi::Display>, bool),
    X264,
    Remote(remote::Agent),
}

impl Coder {
    /// This coder for the tiles' regions: on an encoding agent, each stream
    /// said to be a region, which a Mac's agent codes by libx264 whatever
    /// `video_encoder` says ([`wlshare_core::agent::link::REGION`]); here,
    /// as it is.
    pub fn for_regions(self) -> Self {
        match self {
            Self::Remote(agent) => Self::Remote(agent.regions()),
            coder => coder,
        }
    }

    /// An encoder over a `coded` picture, both sides even, of `samples`,
    /// which libx264 alone follows, here or on the agent.
    fn backend(
        &mut self,
        coded: (usize, usize),
        samples: x264::Samples,
    ) -> anyhow::Result<Box<dyn Backend>> {
        Ok(match self {
            Self::Vaapi(display, low_power) => {
                Box::new(vaapi::Stream::open(display.clone(), *low_power, coded)?)
            }
            Self::X264 => Box::new(x264::Stream::open(coded, samples)?),
            Self::Remote(agent) => {
                Box::new(remote::Stream::open_of(agent, Codec::H264, samples, coded)?)
            }
        })
    }
}

impl VideoCoder for Coder {
    fn open(&mut self, width: u16, height: u16) -> Result<Box<dyn VideoStream>, CoderError> {
        let opened: anyhow::Result<Box<dyn VideoStream>> = (|| {
            anyhow::ensure!(
                width > 0 && height > 0,
                "a {width}x{height} picture has no pixels"
            );
            // The encoder before the planes, so that a picture no encoder
            // takes, as one past an agent's longest side is, is refused
            // before it is made room for.
            let backend = self.backend(
                Planes::coded_size(Format::Nv12, width, height),
                x264::Samples::Luma,
            )?;
            let stream: Box<dyn VideoStream> = Box::new(picture::Stream::new(
                width,
                height,
                backend,
                qp,
                VideoCodec::H264,
            ));
            Ok(stream)
        })();
        opened.map_err(|e| format!("{e:#}").into())
    }
}

/// One session's coder of H.264 at 4:4:4 in three planes
/// ([`three_planes`]), the video of a client that asks for it: each plane a
/// stream of the session's H.264 coder, the hardware's, libx264's or an
/// encoding agent's, where each plane is a stream of its own, a connection.
pub struct ThreePlanes(pub Coder);

impl VideoCoder for ThreePlanes {
    fn open(&mut self, width: u16, height: u16) -> Result<Box<dyn VideoStream>, CoderError> {
        let opened: anyhow::Result<Box<dyn VideoStream>> = (|| {
            anyhow::ensure!(
                width > 0 && height > 0,
                "a {width}x{height} picture has no pixels"
            );
            let stream = three_planes::Stream::open(width, height, |coded, samples| {
                self.0.backend(coded, samples)
            })?;
            Ok(Box::new(stream) as Box<dyn VideoStream>)
        })();
        opened.map_err(|e| format!("{e:#}").into())
    }
}

/// One session's coder of the picture at 4:4:4, for a client that lists
/// `WLS4` beside the video: HEVC at 4:4:4 where the client takes it
/// (`WLH4`) and the daemon's encoding agent codes it, which only an agent on
/// a Mac whose VideoToolbox codes it does, one stream of the agent's in the
/// shape hevc-wasm decodes; H.264 in three planes otherwise ([`ThreePlanes`]),
/// as every other daemon codes it, and where the daemon prefers software, a
/// Mac's HEVC being its hardware's alone, or the picture is larger than
/// hevc-wasm decodes ([`wlshare_core::hevc::shape::fits`]). Which is asked again each time a stream
/// opens, so the frame says which ([`VideoStream::codec`]): an agent that
/// says it codes no HEVC is asked for no stream of it, and the planes are
/// asked of it in its place; one away fails the stream either way.
pub struct FullChroma {
    planes: ThreePlanes,
    hevc: bool,
}

impl FullChroma {
    /// The coder of the picture at 4:4:4 on the session's H.264 `coder`, in
    /// HEVC where `hevc`, the client taking it, and the coder's agent codes
    /// it.
    pub fn new(coder: Coder, hevc: bool) -> Self {
        Self {
            planes: ThreePlanes(coder),
            hevc,
        }
    }
}

impl VideoCoder for FullChroma {
    fn open(&mut self, width: u16, height: u16) -> Result<Box<dyn VideoStream>, CoderError> {
        if width == 0 || height == 0 {
            return Err(format!("a {width}x{height} picture has no pixels").into());
        }
        let coded = Planes::coded_size(Format::I444, width, height);
        if let (true, Coder::Remote(agent)) = (self.hevc, &self.planes.0)
            && agent.prefers_hardware()
            && wlshare_core::hevc::shape::fits(coded.0 as u64, coded.1 as u64)
        {
            let opened = remote::Stream::open_if_coded(agent, Codec::Hevc, coded)
                .map_err(|e| CoderError::from(format!("{e:#}")))?;
            if let Some(stream) = opened {
                return Ok(Box::new(picture::Stream::new(
                    width,
                    height,
                    Box::new(stream),
                    qp,
                    VideoCodec::Hevc,
                )));
            }
        }
        self.planes.open(width, height)
    }
}

/// The QP a dial asks for: 40 at 1, 16 at 100, finer as the dial rises;
/// H.264's step doubles every six.
pub(crate) fn qp(quality: u8) -> u8 {
    let quality = i32::from(quality.clamp(1, 100));
    (40 - ((quality - 1) * 24 + 49) / 99) as u8
}

/// A picture of noise as `B, G, R, X`, which no prediction codes for free.
fn noise(w: usize, h: usize, seed: u32) -> Vec<u8> {
    let mut state = seed;
    (0..w * h)
        .flat_map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let [b, g, r, _] = state.to_le_bytes();
            [b, g, r, 0]
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::rfb::Rect;

    #[test]
    fn the_dial_maps_onto_qp_40_down_to_16() {
        assert_eq!((qp(1), qp(50), qp(100)), (40, 28, 16));
        assert!((1..100).all(|q| qp(q) >= qp(q + 1)), "finer dial, lower QP");
    }

    /// The luma of the test picture: a ramp across and down, which a
    /// quantizer at the fine end of the dial keeps within a few levels.
    fn luma(x: usize, y: usize) -> u8 {
        (40 + x / 2 + y) as u8
    }

    /// A grey picture of that luma as `B, G, R, X`: equal channels, so BT.601
    /// gives the luma back as itself at studio swing's scale.
    fn picture(w: usize, h: usize) -> Vec<u8> {
        let mut pixels = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let grey = luma(x, y);
                pixels.extend_from_slice(&[grey, grey, grey, 0]);
            }
        }
        pixels
    }

    /// Decode `unit` with libavcodec's software decoder and compare its luma
    /// with `pixels`'s grey, within `tolerance` levels after studio swing: a
    /// picture of the region's size rounded up to even sides.
    fn decodes_to(
        decoder: &mut crate::decode::Decoder,
        unit: &[u8],
        pixels: &[u8],
        w: usize,
        h: usize,
        tolerance: u8,
    ) {
        let mut out = Vec::new();
        let decoded = decoder
            .decode(unit, &mut out)
            .unwrap()
            .expect("a picture for every unit");
        assert_eq!(
            (decoded.width, decoded.height),
            (w.next_multiple_of(2), h.next_multiple_of(2))
        );
        for y in 0..h {
            for x in 0..w {
                let grey = pixels[(y * w + x) * 4];
                let expected = 16.0 + f64::from(grey) * 219.0 / 255.0;
                let got = f64::from(out[y * decoded.width + x]);
                assert!(
                    (got - expected).abs() <= f64::from(tolerance),
                    "luma at {x},{y}: {got}, not {expected:.1}"
                );
            }
        }
    }

    /// Frames `encoder` codes decode with libavcodec's software decoder to
    /// the picture they were coded from: the first an IDR with its parameter
    /// sets, the next a P frame of the damage alone, and a keyframe asked for
    /// one. Within a few levels of the picture, and `slack` more: none for
    /// libx264, whose deblocking filter is off and so moves no pixel beside
    /// a macroblock's edge, and more for the hardware, whose pixels are not
    /// held to libx264's, only to a rectangle's being coded where it changed.
    fn frames_decode_to_the_picture(encoder: &Encoder, (w, h): (usize, usize), slack: u8) {
        let mut coder = encoder.coder().unwrap();
        let mut stream = coder.open(w as u16, h as u16).unwrap();
        let mut pixels = picture(w, h);
        let mut decoder = crate::decode::Decoder::new().unwrap();

        stream
            .read_bgrx(
                &pixels,
                w * 4,
                Some(&[Rect {
                    x: 1,
                    y: 1,
                    width: 1,
                    height: 1,
                }]),
            )
            .unwrap();
        let mut unit = Vec::new();
        assert!(
            stream.encode(false, 100, &mut unit).unwrap(),
            "a frame of the first picture"
        );
        let types = nal_types(&unit);
        assert!(
            types.contains(&7) && types.contains(&8) && types.contains(&5),
            "the first frame carries SPS, PPS and an IDR: {types:?}"
        );
        decodes_to(&mut decoder, &unit, &pixels, w, h, 6 + slack);

        // A rectangle changes, and the frame after it is a P frame.
        for y in 20..40 {
            for x in 31..60 {
                pixels[(y * w + x) * 4..][..3].copy_from_slice(&[200, 200, 200]);
            }
        }
        stream
            .read_bgrx(
                &pixels,
                w * 4,
                Some(&[Rect {
                    x: 31,
                    y: 20,
                    width: 29,
                    height: 20,
                }]),
            )
            .unwrap();
        unit.clear();
        assert!(stream.encode(false, 100, &mut unit).unwrap());
        let types = nal_types(&unit);
        assert!(
            types.contains(&1) && !types.contains(&5),
            "a P frame: {types:?}"
        );
        decodes_to(&mut decoder, &unit, &pixels, w, h, 6 + slack);

        // A rectangle along the bottom edge, away from the left one, changes:
        // its last rows are the picture's, with nothing after them.
        for y in h - 3..h {
            for x in 41..w {
                pixels[(y * w + x) * 4..][..3].copy_from_slice(&[180, 180, 180]);
            }
        }
        stream
            .read_bgrx(
                &pixels,
                w * 4,
                Some(&[Rect {
                    x: 41,
                    y: (h - 3) as u16,
                    width: (w - 41) as u16,
                    height: 3,
                }]),
            )
            .unwrap();
        unit.clear();
        assert!(stream.encode(false, 100, &mut unit).unwrap());
        decodes_to(&mut decoder, &unit, &pixels, w, h, 6 + slack);

        // A keyframe asked for is one, with its parameter sets.
        unit.clear();
        assert!(stream.encode(true, 100, &mut unit).unwrap());
        let types = nal_types(&unit);
        assert!(
            types.contains(&7) && types.contains(&8) && types.contains(&5),
            "an IDR with its parameter sets where one was asked: {types:?}"
        );
        decodes_to(&mut decoder, &unit, &pixels, w, h, 6 + slack);
    }

    /// The QP each frame is coded at, as libavcodec's decoder reads it back:
    /// one stream of noise walked across the dial, a new picture of noise every
    /// frame so none is free, with no keyframe but the first. Every frame is
    /// at the QP its dial asks, and the coarse end codes it in well under half
    /// the bytes of the fine end, so the dial does set the quantizer frame by
    /// frame. Every macroblock is at that QP, or, short of `exact`, its median
    /// is and each is within [`MACROBLOCK_SLACK`] of it: a hardware encoder's
    /// macroblocks are its driver's, and are not held to libx264's.
    fn the_quantizer_moves_frame_by_frame(encoder: &Encoder, exact: bool) {
        let (w, h) = (96usize, 64usize);
        let mut coder = encoder.coder().unwrap();
        let mut stream = coder.open(w as u16, h as u16).unwrap();
        let mut decoder = crate::decode::Decoder::with_qps().unwrap();
        let walk = [90u8, 90, 50, 1, 100, 20, 70, 1, 100];
        let mut sizes = Vec::new();
        for (n, &quality) in walk.iter().enumerate() {
            stream
                .read_bgrx(&noise(w, h, 0x9E37_79B9 + n as u32), w * 4, None)
                .unwrap();
            let mut unit = Vec::new();
            assert!(stream.encode(false, quality, &mut unit).unwrap());
            let idr = nal_types(&unit).contains(&5);
            assert_eq!(idr, n == 0, "frame {n}: an IDR only first");
            let asked = i32::from(qp(quality));
            let mut blocks = decoder.qps(&unit).unwrap();
            blocks.sort_unstable();
            assert_eq!(
                blocks.get(blocks.len() / 2),
                Some(&asked),
                "frame {n} at quality {quality}: the median macroblock's QP"
            );
            let slack = if exact { 0 } else { MACROBLOCK_SLACK };
            assert!(
                !blocks.is_empty() && blocks.iter().all(|&q| q.abs_diff(asked) <= slack),
                "frame {n} at quality {quality}: macroblocks from {:?} to {:?}, not {asked} within {slack}",
                blocks.iter().min(),
                blocks.iter().max()
            );
            sizes.push((quality, unit.len()));
        }
        let fine = sizes
            .iter()
            .filter(|(q, _)| *q == 100)
            .map(|(_, s)| *s)
            .min()
            .unwrap();
        let coarse = sizes
            .iter()
            .filter(|(q, _)| *q == 1)
            .map(|(_, s)| *s)
            .max()
            .unwrap();
        assert!(
            coarse * 2 < fine,
            "the dial at 1 codes noise in under half the bytes of 100: {sizes:?}"
        );
    }

    /// How far a hardware encoder's macroblock may stand from its slice's QP.
    const MACROBLOCK_SLACK: u32 = 3;

    /// The hardware encoder these tests run on: `None`, with a word, on a
    /// machine with none that works, which `unexercised` says the cost of;
    /// and a failure there instead where the machine is said to have one
    /// ([`vaapi::required`]), with what each encoder tried came to.
    pub(crate) fn hardware(unexercised: &str) -> Option<Encoder> {
        let tried = std::cell::RefCell::new(Vec::new());
        let vaapi = |device: &std::path::Path, low_power| Encoder::Vaapi {
            device: device.to_owned(),
            low_power,
        };
        let found = vaapi::find(|device, low_power| {
            vaapi(device, low_power).try_frames().inspect_err(|e| {
                tried.borrow_mut().push(format!(
                    "{} (low power: {low_power}): {e:#}",
                    device.display()
                ));
            })
        })
        .map(|(device, low_power)| vaapi(&device, low_power));
        if found.is_none() {
            assert!(
                !vaapi::required(),
                "WLSHARE_REQUIRE_VAAPI is set, and no VA-API H.264 encoder works on this machine: {:?}",
                tried.borrow()
            );
            eprintln!("no VA-API H.264 encoder on this machine; {unexercised}");
        }
        found
    }

    /// The hardware's frames decode to the picture, near enough, and its
    /// quantizer follows the dial frame by frame. Passes with a word where
    /// this machine has no encoder.
    #[test]
    fn hardware_frames_decode_to_the_picture_with_libavcodecs_software_decoder() {
        let Some(encoder) = hardware("the hardware coder is not exercised") else {
            return;
        };
        frames_decode_to_the_picture(&encoder, (96, 70), 18);
        frames_decode_to_the_picture(&encoder, (95, 69), 18);
        the_quantizer_moves_frame_by_frame(&encoder, false);
    }

    /// libx264's frames decode to the picture, on every machine: it is what a
    /// host without a GPU codes its streams with.
    #[test]
    fn libx264_frames_decode_to_the_picture_with_libavcodecs_software_decoder() {
        Encoder::X264
            .try_frames()
            .expect("libx264 through its own API");
        frames_decode_to_the_picture(&Encoder::X264, (96, 70), 0);
    }

    /// libx264's quantizer follows the dial frame by frame.
    #[test]
    fn libx264_moves_its_quantizer_frame_by_frame() {
        the_quantizer_moves_frame_by_frame(&Encoder::X264, true);
    }

    /// How far a pixel coded at wlshare's dial may decode from its picture:
    /// a step coarser than the fine end the other pictures are coded at, and
    /// a rectangle's edge inside a macroblock rings a level or two more.
    const AT_THE_DIAL: u8 = 8;

    /// The video encoding's frames, through their framing, decode with
    /// libavcodec's software decoder to the desktop they were read from: the
    /// first an IDR with its parameter sets, a frame of
    /// damage read from a buffer whose other rows are not the picture a P
    /// frame of the whole desktop, and an IDR where one is asked. A desktop of
    /// odd sides, coded a pixel larger.
    #[test]
    fn the_video_encodings_frames_decode_to_the_desktop() {
        use crate::rfb::video::VideoEncoder;
        let (w, h) = (161usize, 99usize);
        let mut coder = Encoder::X264.coder().unwrap();
        let mut encoder = VideoEncoder::new(&mut coder, w as u16, h as u16).unwrap();
        let mut decoder = crate::decode::Decoder::new().unwrap();
        let frame = |encoder: &mut VideoEncoder,
                     pixels: &[u8],
                     changed: Option<&[Rect]>,
                     keyframe: bool| {
            encoder.read(pixels, w * 4, changed).unwrap();
            let mut out = Vec::new();
            assert!(
                encoder
                    .encode(keyframe, crate::rfb::QUALITY, &mut out)
                    .unwrap(),
                "a frame"
            );
            assert_eq!(out[0], 0, "H.264's byte");
            assert_eq!(
                u32::from_be_bytes(out[1..5].try_into().unwrap()) as usize,
                out.len() - 5,
                "the length word is the access unit's"
            );
            out.split_off(5)
        };

        let mut pixels = picture(w, h);
        let unit = frame(&mut encoder, &pixels, None, false);
        let types = nal_types(&unit);
        assert!(
            types.contains(&7) && types.contains(&8) && types.contains(&5),
            "the first frame is an IDR with its parameter sets: {types:?}"
        );
        decodes_to(&mut decoder, &unit, &pixels, w, h, AT_THE_DIAL);

        // Damage, in a buffer whose rows outside it are not the picture.
        let damage = Rect {
            x: 40,
            y: 20,
            width: 60,
            height: 30,
        };
        let mut rows = vec![0xAAu8; w * h * 4];
        for y in 20..50 {
            for x in 40..100 {
                pixels[(y * w + x) * 4..][..3].copy_from_slice(&[210, 210, 210]);
            }
            rows[y * w * 4..][..w * 4].copy_from_slice(&pixels[y * w * 4..][..w * 4]);
        }
        let unit = frame(&mut encoder, &rows, Some(&[damage]), false);
        let types = nal_types(&unit);
        assert!(
            types.contains(&1) && !types.contains(&5),
            "a P frame: {types:?}"
        );
        decodes_to(&mut decoder, &unit, &pixels, w, h, AT_THE_DIAL);

        let unit = frame(&mut encoder, &pixels, None, true);
        assert!(nal_types(&unit).contains(&5), "an IDR where one was asked");
        decodes_to(&mut decoder, &unit, &pixels, w, h, AT_THE_DIAL);
    }

    /// A region of odd sides, as one clipped to the edge of an odd desktop
    /// is, is coded by libx264 a pixel larger rather than refused, and the
    /// region's own pixels decode to the picture.
    #[test]
    fn libx264_codes_a_region_of_odd_sides() {
        frames_decode_to_the_picture(&Encoder::X264, (95, 69), 0);
    }

    /// libx264's stream is High profile, the hardware's, its entropy coding
    /// CAVLC, with no B-frames to hold a picture back: each frame in is one
    /// frame out.
    #[test]
    fn libx264_codes_high_one_frame_in_one_out() {
        let (w, h) = (64usize, 48usize);
        let mut coder = Encoder::X264.coder().unwrap();
        let mut stream = coder.open(w as u16, h as u16).unwrap();
        let pixels = picture(w, h);
        stream.read_bgrx(&pixels, w * 4, None).unwrap();
        let mut unit = Vec::new();
        assert!(stream.encode(false, 90, &mut unit).unwrap());
        let sps = unit
            .windows(4)
            .position(|s| s[..3] == [0, 0, 1] && s[3] & 0x1f == 7)
            .expect("an SPS");
        assert_eq!(unit[sps + 4], 100, "High");
        // A picture parameter set begins with its own id and its sequence's,
        // each 0 and so one bit, and then `entropy_coding_mode_flag`.
        let pps = unit
            .windows(4)
            .position(|s| s[..3] == [0, 0, 1] && s[3] & 0x1f == 8)
            .expect("a PPS");
        assert_eq!(unit[pps + 4] >> 5, 0b110, "both ids 0, and CAVLC");
        for _ in 0..5 {
            unit.clear();
            assert!(
                stream.encode(false, 90, &mut unit).unwrap(),
                "every frame in is a frame out"
            );
        }
    }

    /// The four colours of [`quadrants`], `B, G, R`: each Cb and Cr far apart,
    /// and far from the others', so a chroma swapped or misplaced shows.
    const QUADRANT_COLOURS: [[u8; 3]; 4] =
        [[40, 40, 220], [220, 60, 40], [220, 200, 40], [40, 200, 220]];

    /// A picture of four flat quadrants of [`QUADRANT_COLOURS`] as
    /// `B, G, R, X`, each on whole macroblocks, so 4:2:0 keeps every one's
    /// colour away from its edges.
    fn quadrants(w: usize, h: usize) -> Vec<u8> {
        let mut pixels = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let [b, g, r] =
                    QUADRANT_COLOURS[usize::from(x >= w / 2) + 2 * usize::from(y >= h / 2)];
                pixels.extend_from_slice(&[b, g, r, 0]);
            }
        }
        pixels
    }

    /// `B, G, R` as BT.601 at studio swing, `Y, Cb, Cr`, worked out here from
    /// the standard's coefficients and not by the conversion the encoder is
    /// handed.
    pub(crate) fn bt601([b, g, r]: [u8; 3]) -> [f64; 3] {
        let (b, g, r) = (f64::from(b), f64::from(g), f64::from(r));
        let luma = 0.299 * r + 0.587 * g + 0.114 * b;
        [
            16.0 + luma * 219.0 / 255.0,
            128.0 + (b - luma) / 1.772 * 224.0 / 255.0,
            128.0 + (r - luma) / 1.402 * 224.0 / 255.0,
        ]
    }

    /// A coloured picture through libx264 at 4:2:0 decodes with libavcodec's
    /// software decoder to its own luma and both its chromas, each in its own
    /// plane: Cb as Cb and Cr as Cr, away from the quadrants' edges, where
    /// 4:2:0 blends one colour into the next.
    #[test]
    fn libx264_keeps_a_coloured_pictures_chroma_at_420() {
        let (w, h) = (96usize, 64usize);
        let expected = QUADRANT_COLOURS.map(bt601);
        for [_, cb, cr] in expected {
            assert!(
                (cb - cr).abs() > 30.0,
                "a swap would show: {cb:.1} and {cr:.1}"
            );
        }
        let mut coder = Encoder::X264.coder().unwrap();
        let mut stream = coder.open(w as u16, h as u16).unwrap();
        stream.read_bgrx(&quadrants(w, h), w * 4, None).unwrap();
        let mut unit = Vec::new();
        assert!(stream.encode(false, 100, &mut unit).unwrap());
        let mut out = Vec::new();
        let decoded = crate::decode::Decoder::new()
            .unwrap()
            .decode(&unit, &mut out)
            .unwrap()
            .expect("a picture");
        let (pw, ph) = (decoded.width, decoded.height);
        let (cw, ch) = decoded.chroma();
        assert_eq!(out.len(), pw * ph + 2 * cw * ch, "three planes");
        let (luma, chroma) = out.split_at(pw * ph);
        let (cb, cr) = chroma.split_at(cw * ch);
        // A sample this far from an edge between quadrants is one colour's.
        const MARGIN: usize = 8;
        let inside =
            |x: usize, y: usize| x.abs_diff(w / 2) >= MARGIN && y.abs_diff(h / 2) >= MARGIN;
        let quadrant = |x: usize, y: usize| usize::from(x >= w / 2) + 2 * usize::from(y >= h / 2);
        let near = |got: u8, want: f64, what: &str, x: usize, y: usize| {
            assert!(
                (f64::from(got) - want).abs() <= 4.0,
                "{what} at {x},{y}: {got}, not {want:.1}"
            );
        };
        for y in (0..h).filter(|y| y.abs_diff(h / 2) >= MARGIN) {
            for x in (0..w).filter(|x| inside(*x, y)) {
                near(luma[y * pw + x], expected[quadrant(x, y)][0], "luma", x, y);
            }
        }
        for y in 0..h / 2 {
            for x in (0..w / 2).filter(|x| inside(x * 2, y * 2)) {
                let [_, want_cb, want_cr] = expected[quadrant(x * 2, y * 2)];
                near(cb[y * cw + x], want_cb, "Cb", x, y);
                near(cr[y * cw + x], want_cr, "Cr", x, y);
            }
        }
    }

    /// A picture with texture a coarse quantizer loses: a luma that steps
    /// from pixel to pixel, grey.
    fn textured(w: usize, h: usize) -> Vec<u8> {
        let mut pixels = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let grey = (60 + (x * 37 + y * 59) % 120) as u8;
                pixels.extend_from_slice(&[grey, grey, grey, 0]);
            }
        }
        pixels
    }

    /// How far, on average, the luma `unit` decodes to is from `pixels`'s
    /// grey at studio swing.
    fn luma_error(
        decoder: &mut crate::decode::Decoder,
        unit: &[u8],
        pixels: &[u8],
        (w, h): (usize, usize),
    ) -> f64 {
        let mut out = Vec::new();
        let decoded = decoder
            .decode(unit, &mut out)
            .unwrap()
            .expect("a picture for every unit");
        let mut sum = 0.0;
        for y in 0..h {
            for x in 0..w {
                let expected = 16.0 + f64::from(pixels[(y * w + x) * 4]) * 219.0 / 255.0;
                sum += (f64::from(out[y * decoded.width + x]) - expected).abs();
            }
        }
        sum / (w * h) as f64
    }

    /// libx264 is told which macroblocks the reads left alone, and takes
    /// that on trust; what it is told is what happened. A frame of no damage
    /// at a finer dial than the last still refines the whole picture; two
    /// reads before one frame are both in it; and a frame at a coarser dial,
    /// its damage in one corner, leaves the rest as fine as it stood.
    #[test]
    fn libx264_is_told_what_did_not_change() {
        told_what_did_not_change(&Encoder::X264);
    }

    /// As much through an agent: its copy of the picture is told what the
    /// daemon's was, rectangle by rectangle, and its libx264 the same.
    #[test]
    fn libx264_behind_an_agent_is_told_what_did_not_change() {
        told_what_did_not_change(&agent(Encoder::X264));
    }

    fn told_what_did_not_change(encoder: &Encoder) {
        let (w, h) = (160usize, 96usize);
        let mut coder = encoder.coder().unwrap();
        let mut stream = coder.open(w as u16, h as u16).unwrap();
        let mut decoder = crate::decode::Decoder::new().unwrap();
        let mut pixels = textured(w, h);
        let mut unit = Vec::new();

        stream.read_bgrx(&pixels, w * 4, None).unwrap();
        assert!(stream.encode(false, 1, &mut unit).unwrap());
        let coarse = luma_error(&mut decoder, &unit, &pixels, (w, h));

        // Nothing changed, and the dial is at its fine end.
        stream.read_bgrx(&pixels, w * 4, Some(&[])).unwrap();
        unit.clear();
        assert!(stream.encode(false, 100, &mut unit).unwrap());
        assert!(!nal_types(&unit).contains(&5), "a P frame");
        let fine = luma_error(&mut decoder, &unit, &pixels, (w, h));
        assert!(
            fine * 2.0 < coarse,
            "a finer frame of no damage refined the picture: {coarse:.2} to {fine:.2}"
        );

        // Two reads, each of its own damage, then one frame of both.
        let paint = |pixels: &mut Vec<u8>, rect: Rect, grey: u8| {
            for y in usize::from(rect.y)..usize::from(rect.y + rect.height) {
                for x in usize::from(rect.x)..usize::from(rect.x + rect.width) {
                    pixels[(y * w + x) * 4..][..3].copy_from_slice(&[grey; 3]);
                }
            }
        };
        let (first, second) = (
            Rect {
                x: 3,
                y: 5,
                width: 40,
                height: 20,
            },
            Rect {
                x: 100,
                y: 60,
                width: 50,
                height: 30,
            },
        );
        paint(&mut pixels, first, 200);
        stream.read_bgrx(&pixels, w * 4, Some(&[first])).unwrap();
        paint(&mut pixels, second, 90);
        stream.read_bgrx(&pixels, w * 4, Some(&[second])).unwrap();
        unit.clear();
        assert!(stream.encode(false, 100, &mut unit).unwrap());
        let both = luma_error(&mut decoder, &unit, &pixels, (w, h));
        assert!(
            both < fine + 1.0,
            "both reads are in the frame: {both:.2}, where the picture stood at {fine:.2}"
        );

        // Damage in one corner at the coarse end: the rest stays as fine.
        let corner = Rect {
            x: 0,
            y: 80,
            width: 16,
            height: 16,
        };
        paint(&mut pixels, corner, 30);
        stream.read_bgrx(&pixels, w * 4, Some(&[corner])).unwrap();
        unit.clear();
        assert!(stream.encode(false, 1, &mut unit).unwrap());
        let after = luma_error(&mut decoder, &unit, &pixels, (w, h));
        assert!(
            after < fine + 1.0,
            "what did not change kept its picture at a coarser dial: {after:.2}, from {fine:.2}"
        );
    }

    use wlshare_core::agent::{
        link::{Codes, MIN_KEY},
        serve, shared,
    };

    /// The key the tests' agents and their daemons share.
    pub(crate) const KEY: [u8; MIN_KEY] = [0x5a; MIN_KEY];

    /// An agent on loopback whose streams are what `open` makes its daemon,
    /// for as long as the tests run, saying it codes H.264 alone; where it
    /// listens.
    fn agent_of(open: Arc<serve::Open>) -> String {
        agent_sharing_of(None, open, Codes::default())
    }

    /// [`agent_of`], sharing the memory `places` are in, saying it codes
    /// `codes`.
    pub(crate) fn agent_sharing_of(
        places: Option<Arc<shared::Places>>,
        open: Arc<serve::Open>,
        codes: Codes,
    ) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            serve::serve(
                listener,
                KEY.into(),
                vec!["127.0.0.0/8".parse().unwrap()],
                places,
                open,
                codes,
            )
        });
        address
    }

    /// Memory a daemon and its agent share, a file of `bytes` mapped twice,
    /// as two machines map it: the daemon's region and the agent's places.
    /// The file goes once both are mapped.
    pub(crate) fn shared_memory(bytes: u64) -> (Arc<shared::Region>, Arc<shared::Places>) {
        static FILES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "wlshare-h264-shared-{}-{}",
            std::process::id(),
            FILES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::File::create(&path)
            .unwrap()
            .set_len(bytes)
            .unwrap();
        let ends = (
            shared::Region::open(&path).unwrap(),
            shared::Places::new(shared::Region::open(&path).unwrap()),
        );
        std::fs::remove_file(&path).unwrap();
        ends
    }

    /// An agent on loopback that codes as the agent's binary does, its
    /// hardware `encoder`'s where that is the hardware and libx264 where it
    /// is libx264; where it listens.
    fn agent_at(encoder: Encoder) -> String {
        agent_sharing_at(None, encoder)
    }

    /// [`agent_at`], sharing the memory `places` are in.
    fn agent_sharing_at(places: Option<Arc<shared::Places>>, encoder: Encoder) -> String {
        let h264 = match encoder {
            Encoder::Vaapi { device, low_power } => Some((device, low_power)),
            Encoder::X264 => None,
            Encoder::Remote(_) => unreachable!("an agent codes on its own machine"),
        };
        let hardware = wlshare_core::agent::encoders::Hardware { h264 };
        let codes = hardware.codes();
        agent_sharing_of(
            places,
            wlshare_core::agent::encoders::encoders(hardware),
            codes,
        )
    }

    /// The encoder of a daemon set to an agent that opens no stream: a
    /// listener on loopback that closes every connection it is made, and
    /// how many it has been made, each counted before it is closed. The
    /// listener is a task of the runtime this is called on, a test's, and
    /// goes with it.
    pub(crate) async fn agent_hanging_up() -> (Encoder, Arc<std::sync::atomic::AtomicUsize>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let connections = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = connections.clone();
        tokio::spawn(async move {
            while let Ok((connection, _)) = listener.accept().await {
                counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                drop(connection);
            }
        });
        let agent = remote::Agent::new(address, KEY.to_vec());
        (Encoder::Remote(agent), connections)
    }

    /// The encoder of a daemon set to an agent that codes by `encoder`.
    pub(crate) fn agent(encoder: Encoder) -> Encoder {
        Encoder::Remote(remote::Agent::new(agent_at(encoder), KEY.to_vec()))
    }

    /// The encoder of a daemon set to an agent that says it codes HEVC at
    /// 4:4:4 and codes it by the mock ([`wlshare_core::hevc::Mock`]), as a
    /// Mac's by its hardware, and H.264 by libx264.
    pub(crate) fn agent_of_hevc() -> Encoder {
        let open = Arc::new(|| {
            Ok(
                Arc::new(|codec, coding: wlshare_core::agent::link::Coding, coded| {
                    Ok(match codec {
                        Codec::H264 => {
                            Box::new(x264::Stream::open(coded, coding.samples)?) as Box<dyn Backend>
                        }
                        Codec::Hevc => Box::new(wlshare_core::hevc::Mock::open(coded)?),
                    })
                }) as Arc<serve::Streams>,
            )
        }) as Arc<serve::Open>;
        let address = agent_sharing_of(None, open, Codes { hevc: true });
        Encoder::Remote(remote::Agent::new(address, KEY.to_vec()))
    }

    /// [`agent`], sent its pictures as they are, none packed.
    pub(crate) fn copying_agent(encoder: Encoder) -> Encoder {
        Encoder::Remote(remote::Agent::new(agent_at(encoder), KEY.to_vec()).copying())
    }

    /// The encoder of a daemon set to an agent that codes by libx264, the
    /// two sharing `bytes` of memory for their pictures.
    pub(crate) fn sharing_agent_of(bytes: u64) -> Encoder {
        let (region, places) = shared_memory(bytes);
        let address = agent_sharing_at(Some(places), Encoder::X264);
        Encoder::Remote(remote::Agent::new(address, KEY.to_vec()).sharing(region))
    }

    /// [`agent`], the two sharing 16 MiB of memory for their pictures: a
    /// stream opened on it has its picture there, and does not cross the
    /// connection unseen.
    pub(crate) fn sharing_agent(encoder: Encoder) -> Encoder {
        let (region, places) = shared_memory(16 << 20);
        let address = agent_sharing_at(Some(places), encoder);
        let agent = remote::Agent::new(address, KEY.to_vec()).sharing(region);
        let stream = remote::Stream::open(&agent, Codec::H264, (64, 64)).unwrap();
        assert!(
            stream.shares(),
            "the stream's picture is not in shared memory"
        );
        Encoder::Remote(agent)
    }

    /// A daemon set to an agent asks it for every stream, coded as it would
    /// code it here: the trial's H.264 and the three planes' each told
    /// whether `video_encoder` prefers the hardware, and the planes'
    /// which of them are colour differences, so the agent's libx264 is set
    /// for them as this machine's would be; and a stream of the tiles' told
    /// it is a region, which a Mac's agent codes by libx264.
    #[test]
    fn an_agent_is_asked_for_every_stream_as_the_daemon_would_code_it() {
        use std::sync::Mutex;
        use wlshare_core::agent::link::Coding;
        use x264::Samples::{ColourDifference, Luma};
        let asked = Arc::new(Mutex::new(Vec::new()));
        let open = {
            let asked = asked.clone();
            let encoders = wlshare_core::agent::encoders::encoders(Default::default());
            Arc::new(move || {
                let (asked, streams) = (asked.clone(), encoders()?);
                Ok(Arc::new(move |codec, coding, coded| {
                    asked.lock().unwrap().push((codec, coding));
                    streams(codec, coding, coded)
                }) as Arc<serve::Streams>)
            }) as Arc<serve::Open>
        };
        let address = agent_of(open);
        for hardware in [true, false] {
            asked.lock().unwrap().clear();
            let lent = remote::Agent::new(address.clone(), KEY.to_vec());
            let encoder = Encoder::find(hardware, Some(lent)).unwrap();
            let planes = ThreePlanes(encoder.coder().unwrap()).open(64, 48).unwrap();
            let coding = |samples| Coding {
                hardware,
                samples,
                region: false,
            };
            assert_eq!(
                *asked.lock().unwrap(),
                [
                    (Codec::H264, coding(Luma)),
                    (Codec::H264, coding(Luma)),
                    (Codec::H264, coding(ColourDifference)),
                    (Codec::H264, coding(ColourDifference)),
                ],
                "hardware preferred: {hardware}"
            );
            drop(planes);
            // The tiles' coder asks for each of its streams as a region.
            asked.lock().unwrap().clear();
            let region = encoder.coder().unwrap().for_regions().open(64, 48).unwrap();
            let region_coding = Coding {
                region: true,
                ..coding(Luma)
            };
            assert_eq!(
                *asked.lock().unwrap(),
                [(Codec::H264, region_coding)],
                "hardware preferred: {hardware}"
            );
            drop(region);
        }
    }

    /// A daemon set to an agent starts with the agent away, since it may be
    /// back, and with one that is there and opens it no encoder, which the
    /// agent says in place of a stream, since it may open one for a session;
    /// and does not start with an agent whose encoder opens and fails the
    /// trial, here one deaf to the quantizer, since that encoder is the only
    /// one it would have.
    #[test]
    fn a_daemon_starts_with_its_agent_away_and_not_with_its_encoder_failing() {
        // A port of loopback's that was listened on and is no longer.
        let was = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = was.local_addr().unwrap().to_string();
        drop(was);
        let away = remote::Agent::new(address, KEY.to_vec());
        assert!(matches!(
            Encoder::find(true, Some(away)),
            Ok(Encoder::Remote(_))
        ));

        let there = remote::Agent::new(agent_at(Encoder::X264), KEY.to_vec());
        assert!(matches!(
            Encoder::find(true, Some(there)),
            Ok(Encoder::Remote(_))
        ));

        /// An encoder that codes every frame at one quantizer.
        struct Deaf(Box<dyn Backend>);
        impl Backend for Deaf {
            fn frame(
                &mut self,
                planes: &mut Planes,
                keyframe: bool,
                _: u8,
                out: &mut Vec<u8>,
            ) -> anyhow::Result<bool> {
                self.0.frame(planes, keyframe, 28, out)
            }
        }
        // No encoder for a stream, and nothing for a daemon's streams at all.
        let no_stream: Arc<serve::Open> = Arc::new(|| {
            Ok(Arc::new(|_, _, _| anyhow::bail!("the GPU is busy")) as Arc<serve::Streams>)
        });
        let no_daemon: Arc<serve::Open> = Arc::new(|| anyhow::bail!("the GPU is gone"));
        for (open, said) in [
            (no_stream, "the GPU is busy"),
            (no_daemon, "the GPU is gone"),
        ] {
            let unable = remote::Agent::new(agent_of(open), KEY.to_vec());
            let why = Encoder::Remote(unable.clone()).trial_stream().err();
            let why = format!("{:#}", why.expect("no stream"));
            assert!(why.contains(said), "{why}");
            assert!(matches!(
                Encoder::find(true, Some(unable)),
                Ok(Encoder::Remote(_))
            ));
        }

        let address = agent_of(Arc::new(|| {
            Ok(Arc::new(|_, _, coded| {
                let deaf = Deaf(Encoder::X264.coder()?.backend(coded, x264::Samples::Luma)?);
                Ok(Box::new(deaf) as Box<dyn Backend>)
            }) as Arc<serve::Streams>)
        }));
        let deaf = remote::Agent::new(address.clone(), KEY.to_vec());
        let why = format!("{:#}", Encoder::find(true, Some(deaf)).unwrap_err());
        assert!(why.contains(&address) && why.contains("QP 16"), "{why}");
    }

    /// A stream through an agent is a stream: its frames decode to the
    /// picture with libavcodec's software decoder, at even sides and odd,
    /// and its quantizer follows the dial frame by frame. libx264 behind the
    /// agent, so that the link is held to this on every machine.
    #[test]
    fn an_agents_frames_decode_to_the_picture_with_libavcodecs_software_decoder() {
        let encoder = agent(Encoder::X264);
        encoder.try_frames().expect("libx264 behind an agent");
        frames_decode_to_the_picture(&encoder, (96, 70), 0);
        frames_decode_to_the_picture(&encoder, (95, 69), 0);
        the_quantizer_moves_frame_by_frame(&encoder, true);
    }

    /// The hardware's frames through an agent, as a daemon with no GPU is
    /// sent them, and as one that shares memory with the agent has the
    /// encoder read them where it wrote them. Passes with a word where this
    /// machine has no encoder.
    #[test]
    fn hardware_frames_through_an_agent_decode_to_the_picture() {
        let Some(hardware) = hardware("the hardware behind an agent is not exercised") else {
            return;
        };
        let Encoder::Vaapi { device, low_power } = &hardware else {
            unreachable!("the hardware is VA-API's")
        };
        let again = Encoder::Vaapi {
            device: device.clone(),
            low_power: *low_power,
        };
        for encoder in [agent(hardware), sharing_agent(again)] {
            encoder.try_frames().expect("the hardware behind an agent");
            frames_decode_to_the_picture(&encoder, (96, 70), 18);
            frames_decode_to_the_picture(&encoder, (95, 69), 18);
            the_quantizer_moves_frame_by_frame(&encoder, false);
        }
    }

    /// What an agent codes is what its encoder codes of the same pictures on
    /// the daemon's own machine, byte for byte: the agent's copy of the
    /// picture is the daemon's, and its encoder is told the same of it. A
    /// picture, damage in two places, a frame of none at a finer dial, one
    /// that refines, a keyframe, and a walk down the dial under more damage.
    /// Over the connection, packed and as they are, and through memory the
    /// two share.
    #[test]
    fn an_agent_codes_what_its_encoder_codes_at_home() {
        an_agent_codes_what_its_encoder_codes_at_home_by(agent(Encoder::X264));
        an_agent_codes_what_its_encoder_codes_at_home_by(copying_agent(Encoder::X264));
        an_agent_codes_what_its_encoder_codes_at_home_by(sharing_agent(Encoder::X264));
    }

    fn an_agent_codes_what_its_encoder_codes_at_home_by(agent: Encoder) {
        let (w, h) = (163usize, 101usize);
        let mut home = Encoder::X264.coder().unwrap();
        let mut away = agent.coder().unwrap();
        let mut streams = [
            home.open(w as u16, h as u16).unwrap(),
            away.open(w as u16, h as u16).unwrap(),
        ];
        let mut pixels = textured(w, h);
        let mut frame = |pixels: &[u8], changed: Option<&[Rect]>, refine, keyframe, quality| {
            let [home, away] = streams.each_mut().map(|stream| {
                stream.read_bgrx(pixels, w * 4, changed).unwrap();
                if refine {
                    stream.refine();
                }
                let mut unit = Vec::new();
                assert!(stream.encode(keyframe, quality, &mut unit).unwrap());
                unit
            });
            assert!(home == away, "the agent's frame is not the encoder's own");
            home.len()
        };
        frame(&pixels, None, false, false, 50);
        let mut state = 0x1234_5678u32;
        for n in 0..12 {
            let mut rects = Vec::new();
            for _ in 0..2 {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                let rect = Rect {
                    x: (state % 120) as u16,
                    y: (state >> 8) as u16 % 70,
                    width: 1 + (state >> 16) as u16 % 40,
                    height: 1 + (state >> 24) as u16 % 30,
                };
                for y in usize::from(rect.y)..usize::from(rect.y + rect.height) {
                    for x in usize::from(rect.x)..usize::from(rect.x + rect.width) {
                        pixels[(y * w + x) * 4..][..3].copy_from_slice(&[(state >> 4) as u8; 3]);
                    }
                }
                rects.push(rect);
            }
            frame(&pixels, Some(&rects), false, false, 90 - n * 7);
            // What stands still: a frame of no damage, and one that refines.
            frame(&pixels, Some(&[]), false, false, 100);
            frame(&pixels, Some(&[]), n % 3 == 0, n == 7, 100);
        }
    }

    /// What an encoding agent's mock of the hardware HEVC encoder at 4:4:4
    /// makes of a stream is what the mock makes of it here, byte for byte:
    /// the agent's copy of the picture at 4:4:4 is the daemon's, sample for
    /// sample, and its encoder is told the same of it, what changed, a
    /// refinement, a keyframe and the quantizer. A picture of odd sides,
    /// damage in two places a frame down the dial, a frame of none, and
    /// one of none that refines or is a keyframe. Over the connection,
    /// packed and as they are, and through memory the two share. The agent
    /// is asked for HEVC and, where the two share memory, places its
    /// picture there; over the connection, the first frame's rows cross
    /// copied, a byte and the samples a row, where the daemon is set to
    /// copy them, and packed in fewer bytes where it is not.
    #[test]
    fn an_agents_mock_at_444_is_handed_what_one_at_home_is() {
        use std::sync::Mutex;
        use std::sync::atomic::Ordering;
        use wlshare_core::agent::shared::picture_bytes;
        use wlshare_core::hevc;
        // An agent of the mock, as the agent's binary is, that notes the
        // codec of every stream it is asked for.
        let asked = Arc::new(Mutex::new(Vec::new()));
        let open = {
            let asked = asked.clone();
            Arc::new(move || {
                let asked = asked.clone();
                Ok(Arc::new(move |codec, _, coded| {
                    asked.lock().unwrap().push(codec);
                    Ok(Box::new(hevc::Mock::open(coded)?) as Box<dyn Backend>)
                }) as Arc<serve::Streams>)
            }) as Arc<serve::Open>
        };
        let (region, places) = shared_memory(16 << 20);
        let at = |places| agent_sharing_of(places, open.clone(), Codes { hevc: true });
        let (packing, packed) = counted(at(None));
        let (copying, copied) = counted(at(None));
        for (lent, places, sent) in [
            (
                remote::Agent::new(packing, KEY.to_vec()),
                None,
                Some((packed, false)),
            ),
            (
                remote::Agent::new(copying, KEY.to_vec()).copying(),
                None,
                Some((copied, true)),
            ),
            (
                remote::Agent::new(at(Some(places.clone())), KEY.to_vec()).sharing(region.clone()),
                Some(places.clone()),
                None,
            ),
        ] {
            let (w, h) = (201usize, 151usize);
            // A ramp of grey, and over it two colours of about one luma on
            // alternate columns, which only a picture at 4:4:4 keeps apart.
            let mut pixels = Vec::with_capacity(w * h * 4);
            for y in 0..h {
                for x in 0..w {
                    let grey = (60 + x / 4 + y / 4) as u8;
                    pixels.extend_from_slice(&if x.is_multiple_of(2) {
                        [grey + 60, grey, grey - 20, 0]
                    } else {
                        [grey - 40, grey, grey + 40, 0]
                    });
                }
            }
            asked.lock().unwrap().clear();
            let away = remote::Stream::open(&lent, Codec::Hevc, (w, h)).unwrap();
            assert_eq!(*asked.lock().unwrap(), [Codec::Hevc]);
            if let Some(places) = &places {
                let held = places.held();
                assert!(
                    held.len() == 1
                        && held[0].end - held[0].start
                            >= picture_bytes(Format::I444, (w, h)) as u64,
                    "the agent placed no picture at 4:4:4 in the memory the two share: {held:?}"
                );
            }
            let home = hevc::Mock::open((w, h)).unwrap();
            let backends: [Box<dyn Backend>; 2] = [Box::new(home), Box::new(away)];
            let mut streams = backends.map(|backend| {
                picture::Stream::new(w as u16, h as u16, backend, qp, VideoCodec::Hevc)
            });
            let mut frame = |pixels: &[u8], changed: Option<&[Rect]>, refine, keyframe, quality| {
                let [home, away] = streams.each_mut().map(|stream| {
                    stream.read_bgrx(pixels, w * 4, changed).unwrap();
                    if refine {
                        stream.refine();
                    }
                    let mut unit = Vec::new();
                    assert!(stream.encode(keyframe, quality, &mut unit).unwrap());
                    unit
                });
                assert!(
                    home == away,
                    "the agent's mock was handed another picture than the one at home, or asked another frame of it"
                );
                hevc::Frame::read(&home).unwrap()
            };
            let before = sent.as_ref().map(|(sent, _)| sent.load(Ordering::SeqCst));
            let first = frame(&pixels, None, false, false, 60);
            assert_eq!(
                first,
                hevc::Frame {
                    keyframe: true,
                    refine: false,
                    quantizer: qp(60),
                    number: 0,
                    size: (w as u16, h as u16),
                    changed: (w.div_ceil(16) * h.div_ceil(16)) as u32,
                    digest: first.digest,
                }
            );
            if let (Some((sent, copies)), Some(before)) = (&sent, before) {
                // The whole picture, three planes of `h` rows, every one a
                // byte and `w` samples copied.
                let rows = (3 * h * (w + 1)) as u64;
                let first = sent.load(Ordering::SeqCst) - before;
                if *copies {
                    assert!(first >= rows, "{first} bytes are no copied rows");
                } else {
                    assert!(first < rows / 2, "{first} bytes are no packed rows");
                }
            }
            let mut state = 0x1234_5678u32;
            let mut last = first;
            for n in 0..10u8 {
                let mut rects = Vec::new();
                for _ in 0..2 {
                    state ^= state << 13;
                    state ^= state >> 17;
                    state ^= state << 5;
                    let rect = Rect {
                        x: (state % 160) as u16,
                        y: (state >> 8) as u16 % 110,
                        width: 1 + (state >> 16) as u16 % 40,
                        height: 1 + (state >> 24) as u16 % 40,
                    };
                    for y in usize::from(rect.y)..usize::from(rect.y + rect.height) {
                        for x in usize::from(rect.x)..usize::from(rect.x + rect.width) {
                            pixels[(y * w + x) * 4..][..3].copy_from_slice(&[
                                (state >> 4) as u8,
                                90,
                                (state >> 12) as u8,
                            ]);
                        }
                    }
                    rects.push(rect);
                }
                let moved = frame(&pixels, Some(&rects), false, false, 90 - n * 7);
                assert!(!moved.keyframe && moved.changed > 0, "{moved:?}");
                assert_eq!(moved.quantizer, qp(90 - n * 7));
                assert_ne!(moved.digest, last.digest, "frame {}", moved.number);
                // What stands still is a frame all the same, of nothing
                // changed, and one that refines or is a keyframe says so.
                let still = frame(&pixels, Some(&[]), false, false, 100);
                assert_eq!((still.changed, still.digest), (0, moved.digest));
                let (refine, keyframe) = (n % 3 == 0, n == 7);
                last = frame(&pixels, Some(&[]), refine, keyframe, 100);
                assert_eq!((last.refine, last.keyframe), (refine, keyframe));
                assert_eq!(last.number, 3 * (u32::from(n) + 1));
            }
        }
    }

    /// A relay in front of the agent at `to`, counting the bytes the daemon
    /// sends it, which have all crossed by the time the agent's answer is
    /// back; where it listens, and the count.
    pub(crate) fn counted(to: String) -> (String, Arc<std::sync::atomic::AtomicU64>) {
        use std::io::{Read, Write};
        use std::net::{Shutdown, TcpListener, TcpStream};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let sent = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let counter = sent.clone();
        std::thread::spawn(move || {
            for daemon in listener.incoming() {
                let (Ok(daemon), Ok(agent)) = (daemon, TcpStream::connect(&to)) else {
                    return;
                };
                let (mut from, mut onto) =
                    (daemon.try_clone().unwrap(), agent.try_clone().unwrap());
                let counter = counter.clone();
                std::thread::spawn(move || {
                    let mut buffer = vec![0; 1 << 16];
                    while let Ok(n @ 1..) = from.read(&mut buffer) {
                        counter.fetch_add(n as u64, std::sync::atomic::Ordering::SeqCst);
                        if onto.write_all(&buffer[..n]).is_err() {
                            break;
                        }
                    }
                    let _ = onto.shutdown(Shutdown::Write);
                });
                let (mut back, mut daemon) = (agent, daemon);
                std::thread::spawn(move || {
                    let _ = std::io::copy(&mut back, &mut daemon);
                    let _ = daemon.shutdown(Shutdown::Write);
                });
            }
        });
        (address, sent)
    }
}
