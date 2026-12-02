//! VP9 at 4:4:4 for a stream over the whole desktop, by libvpx on the
//! processor: text's colour kept, which the H.264 video's 4:2:0 halves, in a
//! stream a browser's own decoder takes (profile 1, eight bits). It is the
//! video of a client that lists `WLS9` beside the video encoding
//! ([`wlshare_proto::video::Codec::Vp9`]), as zDesk does for a session
//! started with its *VP9 4:4:4 (alpha)*, and `walk-sim --vp9` plays it over a
//! modelled link, so that what it costs and sends is measured on the code
//! that sends it
//! ([measured](../docs/video-performance.md#vp9-at-444-in-software)).
//!
//! **What a stream is.** One as the video's encoder takes one
//! ([`crate::rfb::VideoStream`]), so [`crate::rfb::video::VideoEncoder`]
//! frames and settles it as it does H.264's: the desktop converted to 4:4:4
//! where it changed ([`crate::h264::picture`]), BT.601 at studio swing, at
//! the desktop's own size, and coded by libvpx ([`wlshare_core::vp9`], which
//! says how) every frame at the quantizer its dial asks ([`quantizer`]), the
//! quantizer moving between any two frames with no keyframe, which is what
//! lets the walk ([`crate::walk`]) follow a link on a running stream.
//!
//! **Where it is coded.** On this machine, on at most [`THREADS`] of the
//! threads libx264 would get ([`encoder_threads`]), the machine's less two,
//! so on a machine of three processors or fewer it is one thread, a frame
//! taking half again as long, and the desktop it shares keeps its two; a
//! third costs a quarter more of the processor for no time off a frame. Or,
//! where the daemon is set to an encoding agent, on the agent
//! ([`wlshare_core::agent`]), as its H.264 is, with no fallback: the
//! picture crosses the link at 4:4:4, packed, copied or in shared memory, and
//! the agent codes it by libvpx at the same settings, on at most
//! [`THREADS`] of its own threads.
//!
//! Tested against libavcodec's own VP9 decoder ([`crate::decode`]), which
//! shares nothing with libvpx, and through an agent held byte for byte to
//! libvpx here.

use wlshare_core::agent::client as remote;
use wlshare_core::agent::link::Codec;
use wlshare_core::h264::Backend;

use crate::h264::{encoder_threads, picture, qp};
use crate::rfb::{CoderError, VideoCoder, VideoStream};

/// The most threads the encoder gets, of those libx264 would
/// ([`encoder_threads`]): rows of the picture at a time.
const THREADS: usize = 2;

/// VP9's quantizer, of its 0 to 63, at wlshare's dial
/// ([`crate::rfb::QUALITY`]): within a decibel of what H.264 codes there at
/// QP 18, where chroma is not what decides it.
const ANCHOR: u8 = 16;

/// The step each of VP9's quantizers codes at: libvpx's `ac_qlookup` at
/// `quantizer_to_qindex`, which is four times the quantizer but for its last
/// two.
const STEPS: [u16; 64] = [
    4, 11, 15, 19, 23, 27, 31, 35, 39, 43, 47, 51, 55, 59, 63, 67, 71, 75, 79, 83, 87, 91, 95, 99,
    104, 112, 120, 128, 136, 144, 152, 164, 176, 188, 200, 215, 231, 247, 265, 285, 305, 329, 353,
    380, 408, 440, 474, 510, 550, 593, 639, 689, 743, 801, 864, 933, 1007, 1087, 1173, 1267, 1369,
    1479, 1628, 1828,
];

/// The quantizer a dial asks for, 0 to 63, coarser as the dial falls: the one
/// whose step is to [`ANCHOR`]'s as H.264's at the dial's QP
/// ([`crate::h264::qp`], whose step doubles every six) is to its step at
/// wlshare's dial. 12 at the dial's fine end and 55 at its coarse one, so a
/// step of the walk gives up about what it does of the H.264 video.
pub fn quantizer(quality: u8) -> u8 {
    let from = i32::from(qp(crate::rfb::QUALITY));
    let ratio = 2f64.powf(f64::from(i32::from(qp(quality)) - from) / 6.0);
    let target = f64::from(STEPS[usize::from(ANCHOR)]) * ratio;
    let off = |q: &u8| (f64::from(STEPS[usize::from(*q)]) - target).abs();
    (0..STEPS.len() as u8)
        .min_by(|a, b| off(a).total_cmp(&off(b)))
        .unwrap_or(ANCHOR)
}

/// How many threads a stream's libvpx gets on this machine.
pub(crate) fn threads() -> usize {
    encoder_threads().min(THREADS)
}

/// The coder of VP9 streams: libvpx, on this machine, which any machine
/// has, or on the encoding agent the daemon is set to.
pub struct Coder {
    agent: Option<remote::Agent>,
}

impl Coder {
    /// Streams coded here, or on `agent` where there is one.
    pub fn new(agent: Option<remote::Agent>) -> Self {
        Self { agent }
    }

    /// Where the streams are coded, for the log: `VP9 at 4:4:4 by …`.
    pub fn name(&self) -> &'static str {
        match self.agent {
            None => "libvpx",
            Some(_) => "libvpx on the encoding agent",
        }
    }
}

impl VideoCoder for Coder {
    fn open(&mut self, width: u16, height: u16) -> Result<Box<dyn VideoStream>, CoderError> {
        let opened: anyhow::Result<Box<dyn VideoStream>> = (|| {
            anyhow::ensure!(
                width > 0 && height > 0,
                "a {width}x{height} picture has no pixels"
            );
            let size = (usize::from(width), usize::from(height));
            let backend: Box<dyn Backend> = match &self.agent {
                None => Box::new(wlshare_core::vp9::Stream::open(size, threads())?),
                Some(agent) => Box::new(remote::Stream::open(agent, Codec::Vp9, size)?),
            };
            let stream: Box<dyn VideoStream> =
                Box::new(picture::Stream::new(width, height, backend, quantizer));
            Ok(stream)
        })();
        opened.map_err(|e| format!("{e:#}").into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::Decoder;
    use crate::rfb::Rect;

    /// A picture not a whole number of blocks either way.
    const W: usize = 200;
    const H: usize = 150;

    #[test]
    fn the_dial_maps_onto_quantizers_55_down_to_12() {
        assert_eq!(
            (quantizer(1), quantizer(20), quantizer(60), quantizer(100)),
            (55, 47, 32, 12)
        );
        assert_eq!(quantizer(crate::rfb::QUALITY), ANCHOR);
        assert!(
            (1..100).all(|q| quantizer(q) >= quantizer(q + 1)),
            "finer dial, finer quantizer"
        );
    }

    /// The test picture's pixel, `B, G, R`: a ramp of grey across and down,
    /// and over it two colours of about one luma on alternate columns, which
    /// only a picture at 4:4:4 keeps apart.
    fn pixel(x: usize, y: usize) -> [u8; 3] {
        let grey = (60 + x / 4 + y / 4) as u8;
        if x.is_multiple_of(2) {
            [grey + 60, grey, grey - 20]
        } else {
            [grey - 40, grey, grey + 40]
        }
    }

    fn picture() -> Vec<u8> {
        let mut pixels = Vec::with_capacity(W * H * 4);
        for y in 0..H {
            for x in 0..W {
                let [b, g, r] = pixel(x, y);
                pixels.extend_from_slice(&[b, g, r, 0]);
            }
        }
        pixels
    }

    /// A pixel's three components as BT.601 has them at studio swing.
    fn studio([b, g, r]: [u8; 3]) -> [f64; 3] {
        let (b, g, r) = (f64::from(b), f64::from(g), f64::from(r));
        let luma = 0.299 * r + 0.587 * g + 0.114 * b;
        [
            16.0 + luma * 219.0 / 255.0,
            128.0 + (b - luma) / 1.772 * 224.0 / 255.0,
            128.0 + (r - luma) / 1.402 * 224.0 / 255.0,
        ]
    }

    /// Whether a frame is a keyframe, by its header: the marker, profile 1's
    /// two bits, and then no frame shown again and the frame's type.
    fn keyframe(unit: &[u8]) -> bool {
        assert_eq!(unit[0] >> 3, 0b10100, "a frame of profile 1");
        unit[0] & 0b100 == 0
    }

    /// Decode `unit` with libavcodec's VP9 decoder and compare every plane
    /// with `pixels`, within `tolerance` levels; the planes, for a caller to
    /// compare with another frame's.
    fn decodes_to(decoder: &mut Decoder, unit: &[u8], pixels: &[u8], tolerance: f64) -> Vec<u8> {
        let mut out = Vec::new();
        let decoded = decoder
            .decode(unit, &mut out)
            .unwrap()
            .expect("a picture for every frame");
        assert_eq!((decoded.width, decoded.height), (W, H));
        assert!(decoded.full_chroma, "a picture at 4:4:4");
        for y in 0..H {
            for x in 0..W {
                let at = (y * W + x) * 4;
                let expected = studio([pixels[at], pixels[at + 1], pixels[at + 2]]);
                for (plane, expected) in expected.into_iter().enumerate() {
                    let got = f64::from(out[plane * W * H + y * W + x]);
                    assert!(
                        (got - expected).abs() <= tolerance,
                        "plane {plane} at {x},{y}: {got}, not {expected:.1}"
                    );
                }
            }
        }
        out
    }

    fn paint(pixels: &mut [u8], rect: Rect, colour: [u8; 3]) {
        for y in usize::from(rect.y)..usize::from(rect.y + rect.height) {
            for x in usize::from(rect.x)..usize::from(rect.x + rect.width) {
                pixels[(y * W + x) * 4..][..3].copy_from_slice(&colour);
            }
        }
    }

    #[test]
    fn frames_decode_to_the_picture_at_444() {
        let mut stream = Coder::new(None).open(W as u16, H as u16).unwrap();
        let mut decoder = Decoder::vp9().unwrap();
        let mut pixels = picture();
        // The first read is the whole picture whatever it is told changed.
        let corner = Rect {
            x: 1,
            y: 1,
            width: 1,
            height: 1,
        };
        stream.read_bgrx(&pixels, W * 4, Some(&[corner])).unwrap();
        let mut unit = Vec::new();
        assert!(stream.encode(false, 100, &mut unit).unwrap());
        assert!(keyframe(&unit), "a stream's first frame is a keyframe");
        decodes_to(&mut decoder, &unit, &pixels, 12.0);

        // A rectangle changes, and the frame after it is no keyframe.
        let rect = Rect {
            x: 31,
            y: 20,
            width: 29,
            height: 21,
        };
        paint(&mut pixels, rect, [40, 200, 90]);
        stream.read_bgrx(&pixels, W * 4, Some(&[rect])).unwrap();
        unit.clear();
        assert!(stream.encode(false, 100, &mut unit).unwrap());
        assert!(!keyframe(&unit));
        decodes_to(&mut decoder, &unit, &pixels, 12.0);

        // A keyframe where one is asked, which a decoder can start from.
        unit.clear();
        assert!(stream.encode(true, 100, &mut unit).unwrap());
        assert!(keyframe(&unit));
        decodes_to(&mut Decoder::vp9().unwrap(), &unit, &pixels, 12.0);
    }

    #[test]
    fn alternate_columns_keep_their_colours() {
        let mut stream = Coder::new(None).open(W as u16, H as u16).unwrap();
        let pixels = picture();
        stream.read_bgrx(&pixels, W * 4, None).unwrap();
        let mut unit = Vec::new();
        assert!(stream.encode(false, 100, &mut unit).unwrap());
        let mut out = Vec::new();
        Decoder::vp9().unwrap().decode(&unit, &mut out).unwrap();
        // The two colours' blue differences are about 50 levels apart, which
        // a picture at 4:2:0 would have averaged to nothing.
        let apart = (studio(pixel(0, 0))[1] - studio(pixel(1, 0))[1]).abs();
        assert!(apart > 40.0, "{apart}");
        let cb = &out[W * H..2 * W * H];
        for y in 0..H {
            for x in (0..W - 1).step_by(2) {
                let got = f64::from(cb[y * W + x]) - f64::from(cb[y * W + x + 1]);
                assert!(
                    got > apart / 2.0,
                    "columns {x} and {} of row {y}: {got}",
                    x + 1
                );
            }
        }
    }

    #[test]
    fn the_quantizer_moves_between_frames_with_no_keyframe() {
        let mut stream = Coder::new(None).open(W as u16, H as u16).unwrap();
        let mut decoder = Decoder::vp9().unwrap();
        let mut pixels = picture();
        let rect = Rect {
            x: 0,
            y: 0,
            width: W as u16,
            height: 40,
        };
        for (frame, quality) in [90, 20, 60, 100, 42].into_iter().enumerate() {
            paint(&mut pixels, rect, [frame as u8 * 40, 90, 200]);
            stream.read_bgrx(&pixels, W * 4, Some(&[rect])).unwrap();
            let mut unit = Vec::new();
            assert!(stream.encode(false, quality, &mut unit).unwrap());
            assert_eq!(keyframe(&unit), frame == 0);
            // The frame's own index is four times the quantizer.
            assert_eq!(
                decoder.quantizer(&unit).unwrap(),
                4 * i32::from(quantizer(quality)),
                "frame {frame} at dial {quality}"
            );
        }
    }

    #[test]
    fn what_did_not_change_is_not_looked_at() {
        let mut stream = Coder::new(None).open(W as u16, H as u16).unwrap();
        let mut decoder = Decoder::vp9().unwrap();
        let mut pixels = picture();
        stream.read_bgrx(&pixels, W * 4, None).unwrap();
        let mut unit = Vec::new();
        assert!(stream.encode(false, 60, &mut unit).unwrap());
        let first = decodes_to(&mut decoder, &unit, &pixels, 40.0);

        // Nothing read and nothing asked finer: no frame.
        unit.clear();
        assert!(!stream.encode(false, 60, &mut unit).unwrap());
        assert!(unit.is_empty());
        assert!(!stream.encode(false, 42, &mut unit).unwrap());

        // A change in the top row of superblocks leaves the rows below as the
        // frame before had them, to the level.
        let rect = Rect {
            x: 70,
            y: 10,
            width: 20,
            height: 20,
        };
        paint(&mut pixels, rect, [200, 60, 60]);
        stream.read_bgrx(&pixels, W * 4, Some(&[rect])).unwrap();
        assert!(stream.encode(false, 60, &mut unit).unwrap());
        let second = decodes_to(&mut decoder, &unit, &pixels, 40.0);
        for plane in 0..3 {
            let below = plane * W * H + 64 * W..(plane + 1) * W * H;
            assert_eq!(first[below.clone()], second[below], "plane {plane}");
        }

        // Asked finer, a frame of everything coded coarser, which is closer;
        // and one that refines is a frame though nothing was read.
        unit.clear();
        assert!(stream.encode(false, 100, &mut unit).unwrap());
        decodes_to(&mut decoder, &unit, &pixels, 12.0);
        unit.clear();
        assert!(!stream.encode(false, 100, &mut unit).unwrap());
        stream.refine();
        assert!(stream.encode(false, 100, &mut unit).unwrap());
        decodes_to(&mut decoder, &unit, &pixels, 12.0);
    }

    /// What an encoding agent codes of a stream in VP9 is what libvpx codes
    /// of it here, byte for byte, frame and no frame alike: the agent's copy
    /// of the picture at 4:4:4 is the daemon's, and its libvpx is told the
    /// same of it. A picture of odd sides, damage in two places a frame down
    /// the dial, a frame of none at a finer dial, one of none at the same,
    /// one that refines, and a keyframe. Over the connection, packed and as
    /// they are, and through memory the two share. The coder opens the
    /// stream as a session does, and the agent is asked for VP9 and, where
    /// the two share memory, places its picture there; over the connection,
    /// the first frame's rows cross copied, a byte and the samples a row,
    /// where the daemon is set to copy them, and packed in fewer bytes where
    /// it is not.
    #[test]
    fn an_agent_codes_what_libvpx_codes_at_home() {
        use crate::h264::tests::{KEY, agent_sharing_of, shared_memory};
        use std::sync::atomic::Ordering;
        use std::sync::{Arc, Mutex};
        use wlshare_core::agent::serve;
        use wlshare_core::agent::shared::picture_bytes;
        use wlshare_core::h264::Format;
        // An agent of libvpx, as the agent's binary is, that notes the
        // codec of every stream it is asked for.
        let asked = Arc::new(Mutex::new(Vec::new()));
        let open = {
            let asked = asked.clone();
            Arc::new(move || {
                let asked = asked.clone();
                Ok(Arc::new(move |codec, coded| {
                    asked.lock().unwrap().push(codec);
                    Ok(Box::new(wlshare_core::vp9::Stream::open(coded, threads())?)
                        as Box<dyn Backend>)
                }) as Arc<serve::Streams>)
            }) as Arc<serve::Open>
        };
        let (region, places) = shared_memory(16 << 20);
        let at = |places| agent_sharing_of(places, open.clone());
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
            let (w, h) = (W + 1, H + 1);
            let mut pixels = Vec::with_capacity(w * h * 4);
            for y in 0..h {
                for x in 0..w {
                    let [b, g, r] = pixel(x, y);
                    pixels.extend_from_slice(&[b, g, r, 0]);
                }
            }
            let mut away = Coder::new(Some(lent));
            assert_eq!(away.name(), "libvpx on the encoding agent");
            asked.lock().unwrap().clear();
            let away = away.open(w as u16, h as u16).unwrap();
            assert_eq!(*asked.lock().unwrap(), [Codec::Vp9]);
            if let Some(places) = &places {
                let held = places.held();
                assert!(
                    held.len() == 1
                        && held[0].end - held[0].start
                            >= picture_bytes(Format::I444, (w, h)) as u64,
                    "the agent placed no picture at 4:4:4 in the memory the two share: {held:?}"
                );
            }
            let mut streams = [Coder::new(None).open(w as u16, h as u16).unwrap(), away];
            let mut frame = |pixels: &[u8], changed: Option<&[Rect]>, refine, keyframe, quality| {
                let [home, away] = streams.each_mut().map(|stream| {
                    stream.read_bgrx(pixels, w * 4, changed).unwrap();
                    if refine {
                        stream.refine();
                    }
                    let mut unit = Vec::new();
                    let made = stream.encode(keyframe, quality, &mut unit).unwrap();
                    (made, unit)
                });
                assert!(home == away, "the agent's frame is not libvpx's own");
                home.0
            };
            let before = sent.as_ref().map(|(sent, _)| sent.load(Ordering::SeqCst));
            assert!(frame(&pixels, None, false, false, 60));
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
                assert!(frame(&pixels, Some(&rects), false, false, 90 - n * 7));
                // What stands still: a frame of none at a finer dial, which
                // refines what was coded coarser, and one at the same, which
                // is none unless it refines or is a keyframe.
                assert!(frame(&pixels, Some(&[]), false, false, 100));
                let (refine, keyframe) = (n % 3 == 0, n == 7);
                assert_eq!(
                    frame(&pixels, Some(&[]), refine, keyframe, 100),
                    refine || keyframe
                );
            }
        }
    }

    /// A relay in front of the agent at `to`, counting the bytes the daemon
    /// sends it, which have all crossed by the time the agent's answer is
    /// back; where it listens, and the count.
    fn counted(to: String) -> (String, std::sync::Arc<std::sync::atomic::AtomicU64>) {
        use std::io::{Read, Write};
        use std::net::{Shutdown, TcpListener, TcpStream};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let sent = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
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

    #[test]
    fn a_frame_before_any_picture_is_an_error() {
        let mut stream = Coder::new(None).open(W as u16, H as u16).unwrap();
        assert!(stream.encode(false, 90, &mut Vec::new()).is_err());
        assert!(Coder::new(None).open(0, 10).is_err());
    }
}
