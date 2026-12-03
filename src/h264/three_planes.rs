//! H.264 at 4:4:4 for the video stream, each of the picture's three planes
//! a stream at 4:2:0: a colour sample for every pixel, so text keeps the
//! colour 4:2:0 halves, from an encoder that codes 4:2:0 and nothing else,
//! which is what a GPU's H.264 encoder is. It is the video of a client that
//! lists `WLS4` beside the video encoding
//! ([`wlshare_proto::video::Codec::H264Planes`]).
//!
//! **What a stream is.** Three of the daemon's H.264 streams, one a plane:
//! each a picture at 4:2:0 whose luma is the plane, `Y`, `U` or `V`, and
//! whose chroma is 128 throughout and never written, so a grey picture
//! ([`wlshare_proto::video`] says why grey, and has the conversion). Each is
//! coded as the video's own stream is, by the same encoder, every frame at
//! the quantizer its dial asks ([`super::qp`]), and decoded by a decoder of
//! its own. So nothing of an encoder is this codec's: it is the picture's
//! conversion and three streams open where the video has one. Behind an
//! encoding agent, each is a stream of the agent's as the video's is, a
//! connection of its own, so the agent codes the three, by its hardware or
//! its libx264 as the video's, told which are colour differences, and what
//! crosses the link is each plane's rows that changed, beside chroma that
//! never does.
//!
//! **What a frame costs.** The desktop is converted where it changed, a row
//! at a time, straight into the three streams' planes. `U` and `V` are
//! written against what their planes hold, and a frame codes each only
//! where that changed it: a desktop whose colour did not change — black on
//! white typed or scrolled, a grey window dragged — is one stream a frame,
//! `Y`'s, which is about what the video at 4:2:0 costs. Beside that a plane
//! is coded in a keyframe, in a frame that refines, in the frame after one
//! that carried its change, which refines that as `Y`'s next frame does its
//! own, and in a frame asked finer than its last was coded, so that the
//! walk's way back brings all three. `Y` is coded in every frame.
//!
//! Tested against libavcodec's own H.264 decoder ([`crate::decode`]), a
//! decoder a plane, the pixels put back by the protocol's text.

use anyhow::Context as _;
use wlshare_core::h264::{Backend, Format, Planes};
use wlshare_proto::video::{PLANES, PLANES_HEADER_LEN, plane_samples, planes_header};

use super::qp;
use crate::rfb::{CoderError, Rect, VideoStream};
use wlshare_core::h264::x264::Samples;

/// How many frames `U` or `V` is coded in once it has changed: the one that
/// carries the change and one that refines it, as libx264 looks twice at a
/// macroblock before it takes it for constant.
const FRAMES_A_CHANGE: u8 = 2;

/// One plane's stream: its picture at 4:2:0, the plane its luma, and the
/// encoder over it.
struct Plane {
    picture: Planes,
    backend: Box<dyn Backend>,
    /// The frames it is still to be coded in for what changed it.
    owed: u8,
    /// The quantizer its last frame was coded at.
    coded_at: u8,
}

impl Plane {
    /// One frame of the plane appended to `out`, or none.
    fn frame(&mut self, keyframe: bool, quantizer: u8, out: &mut Vec<u8>) -> anyhow::Result<bool> {
        self.backend
            .frame(&mut self.picture, keyframe, quantizer, out)
    }

    /// Its frame at `quantizer` was sent: what it was owed, and its pass of
    /// refinement, is spent only then, and kept for the next frame where the
    /// frame it was coded in was not.
    fn sent(&mut self, quantizer: u8) {
        self.picture.coded_frame();
        self.owed = self.owed.saturating_sub(1);
        self.coded_at = quantizer;
    }
}

/// One stream of H.264 at 4:4:4: the three planes' streams, `Y`, `U` and
/// `V`.
pub(crate) struct Stream {
    /// The desktop's size.
    size: (usize, usize),
    planes: [Plane; PLANES],
    /// A row of each plane's samples, converted.
    rows: [Vec<u8>; PLANES],
    /// The planes hold a picture: one was read whole.
    filled: bool,
    /// The next frame is a keyframe of every plane, asked or not: none has
    /// been sent yet, or a plane's encoder coded a frame that was not, which
    /// its next would otherwise refer to.
    keyframe_owed: bool,
}

impl Stream {
    /// A stream over a `width`×`height` desktop, each plane on an encoder
    /// `open` makes over the size coded, of luma for `Y` and of colour
    /// differences for `U` and `V`.
    pub(crate) fn open(
        width: u16,
        height: u16,
        mut open: impl FnMut((usize, usize), Samples) -> anyhow::Result<Box<dyn Backend>>,
    ) -> anyhow::Result<Self> {
        let coded = Planes::coded_size(Format::Nv12, width, height);
        let mut plane = |name: &str| -> anyhow::Result<Plane> {
            let samples = if name == "Y" {
                Samples::Luma
            } else {
                Samples::ColourDifference
            };
            // The encoder before the planes, as a stream at 4:2:0 has them.
            let mut backend =
                open(coded, samples).with_context(|| format!("opening {name}'s encoder"))?;
            Ok(Plane {
                picture: backend.planes(width, height),
                backend,
                owed: 0,
                coded_at: 0,
            })
        };
        Ok(Self {
            size: (usize::from(width), usize::from(height)),
            planes: [plane("Y")?, plane("U")?, plane("V")?],
            rows: Default::default(),
            filled: false,
            keyframe_owed: true,
        })
    }

    /// Convert `rect` of `pixels` into the three planes, cut to the desktop,
    /// and on into the column and the row a picture of an odd side is coded
    /// past its own: its last again.
    fn read(&mut self, pixels: &[u8], stride: usize, rect: Rect) {
        let (w, h) = self.size;
        let (left, top) = (usize::from(rect.x), usize::from(rect.y));
        let right = (left + usize::from(rect.width)).min(w);
        let bottom = (top + usize::from(rect.height)).min(h);
        if left >= right || top >= bottom {
            return;
        }
        let across = right - left;
        // The samples a row has: one more where it ends an odd width.
        let samples = across + usize::from(right == w && !w.is_multiple_of(2));
        for row in &mut self.rows {
            row.resize(samples, 0);
        }
        // The rows of each plane that changed.
        let mut changed = [None::<(usize, usize)>; PLANES];
        for row in top..bottom {
            let from = &pixels[row * stride + left * 4..][..across * 4];
            let [ys, us, vs] = &mut self.rows;
            for (pixel, ((y, u), v)) in from
                .as_chunks::<4>()
                .0
                .iter()
                .zip(ys.iter_mut().zip(us.iter_mut()).zip(vs.iter_mut()))
            {
                [*y, *u, *v] = plane_samples(pixel[0], pixel[1], pixel[2]);
            }
            // Each row that takes this one: itself, and the one below where
            // it ends an odd height.
            let below = (row == h - 1 && !h.is_multiple_of(2)).then_some(row + 1);
            for ((plane, samples), changed) in
                self.planes.iter_mut().zip(&mut self.rows).zip(&mut changed)
            {
                if samples.len() > across {
                    samples[across] = samples[across - 1];
                }
                let stride = plane.picture.stride;
                for to in std::iter::once(row).chain(below) {
                    let held = &mut plane.picture.y[to * stride + left..][..samples.len()];
                    if *held != **samples {
                        held.copy_from_slice(samples);
                        *changed = Some((changed.map_or(to, |(first, _)| first), to + 1));
                    }
                }
            }
        }
        for (plane, changed) in self.planes.iter_mut().zip(changed) {
            if let Some((first, end)) = changed {
                plane.picture.touch((left, first), (left + samples, end));
                plane.owed = FRAMES_A_CHANGE;
            }
        }
    }
}

impl VideoStream for Stream {
    fn codec(&self) -> wlshare_proto::video::Codec {
        wlshare_proto::video::Codec::H264Planes
    }
    fn read_bgrx(
        &mut self,
        pixels: &[u8],
        stride: usize,
        changed: Option<&[Rect]>,
    ) -> Result<(), CoderError> {
        let (w, h) = self.size;
        if stride < w * 4 || pixels.len() < (h - 1) * stride + w * 4 {
            return Err(format!(
                "a {w}x{h} picture at a stride of {stride} does not fit in {} bytes",
                pixels.len()
            )
            .into());
        }
        match changed.filter(|_| self.filled) {
            Some(rects) => {
                for rect in rects {
                    self.read(pixels, stride, *rect);
                }
            }
            None => {
                self.filled = true;
                let whole = Rect {
                    x: 0,
                    y: 0,
                    width: w as u16,
                    height: h as u16,
                };
                self.read(pixels, stride, whole);
            }
        }
        Ok(())
    }

    fn refine(&mut self) {
        for plane in &mut self.planes {
            plane.picture.refine = true;
        }
    }

    fn encode(
        &mut self,
        keyframe: bool,
        quality: u8,
        out: &mut Vec<u8>,
    ) -> Result<bool, CoderError> {
        let at = out.len();
        let keyframe = keyframe || self.keyframe_owed;
        let quantizer = qp(quality);
        // The planes whose encoders have coded a frame of this one.
        let mut made = [false; PLANES];
        let coded: anyhow::Result<bool> = (|| {
            anyhow::ensure!(
                self.filled,
                "a stream was asked for a frame before any picture was read into it"
            );
            out.extend_from_slice(&planes_header([0; PLANES]));
            let mut lengths = [0; PLANES];
            for (n, (plane, length)) in self.planes.iter_mut().zip(&mut lengths).enumerate() {
                let luma = n == 0;
                let wanted = luma
                    || keyframe
                    || plane.picture.refine
                    || plane.owed > 0
                    || quantizer < plane.coded_at;
                if !wanted {
                    continue;
                }
                let from = out.len();
                let name = ["Y", "U", "V"][n];
                if plane
                    .frame(keyframe, quantizer, out)
                    .with_context(|| format!("coding {name}"))?
                {
                    made[n] = true;
                    *length = u32::try_from(out.len() - from)
                        .with_context(|| format!("a frame of {name} past any length"))?;
                } else if luma || keyframe {
                    // No frame without Y's, and a keyframe is every plane's
                    // or nothing: what was coded of one is not sent, and the
                    // next frame is a keyframe again, whether asked or not.
                    return Ok(false);
                }
            }
            out[at..at + PLANES_HEADER_LEN].copy_from_slice(&planes_header(lengths));
            Ok(true)
        })();
        if matches!(coded, Ok(true)) {
            self.keyframe_owed = false;
            for (plane, _) in self.planes.iter_mut().zip(made).filter(|(_, made)| *made) {
                plane.sent(quantizer);
            }
        } else {
            out.truncate(at);
            // A keyframe not sent is still owed, and so is one where a
            // plane's encoder is past a frame the client never has.
            self.keyframe_owed |= keyframe || made.contains(&true);
        }
        coded.map_err(|e| format!("{e:#}").into())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use wlshare_proto::video::{FRAME_HEADER_LEN, split_planes};

    use super::*;
    use crate::decode::Decoder;
    use crate::h264::{Encoder, ThreePlanes, nal_types, tests as h264};
    use crate::rfb::VideoCoder;
    use crate::rfb::video::VideoEncoder;

    /// A picture of odd sides, coded a pixel larger each way.
    const W: usize = 161;
    const H: usize = 99;

    /// The test picture's pixel, `B, G, R`: a ramp of grey across and down,
    /// and over it four colours of about one luma, one for each pixel of
    /// every 2×2, which only a picture at 4:4:4 keeps apart.
    fn pixel(x: usize, y: usize) -> [u8; 3] {
        let grey = (60 + x / 4 + y / 4) as u8;
        match (x % 2, y % 2) {
            (0, 0) => [grey + 60, grey, grey - 20],
            (1, 0) => [grey - 40, grey, grey + 40],
            (0, _) => [grey - 20, grey, grey + 60],
            _ => [grey + 40, grey, grey - 40],
        }
    }

    /// A picture of `pixel`'s as `B, G, R, X`.
    fn picture(pixel: impl Fn(usize, usize) -> [u8; 3]) -> Vec<u8> {
        let mut pixels = Vec::with_capacity(W * H * 4);
        for y in 0..H {
            for x in 0..W {
                let [b, g, r] = pixel(x, y);
                pixels.extend_from_slice(&[b, g, r, 0]);
            }
        }
        pixels
    }

    /// A grey picture: no colour in it anywhere.
    fn grey() -> Vec<u8> {
        picture(|x, y| [(40 + x / 2 + y) as u8; 3])
    }

    fn paint(pixels: &mut [u8], rect: Rect, colour: [u8; 3]) {
        for y in usize::from(rect.y)..usize::from(rect.y + rect.height) {
            for x in usize::from(rect.x)..usize::from(rect.x + rect.width) {
                pixels[(y * W + x) * 4..][..3].copy_from_slice(&colour);
            }
        }
    }

    /// A pixel's three samples by the protocol's text, in floating point:
    /// BT.601's luma at studio swing and its colour differences at 107
    /// either side of 128, worked out here and not by the conversion the
    /// stream uses.
    fn samples([b, g, r]: [u8; 3]) -> [f64; 3] {
        let (b, g, r) = (f64::from(b), f64::from(g), f64::from(r));
        let luma = 0.299 * r + 0.587 * g + 0.114 * b;
        [
            16.0 + luma * 219.0 / 255.0,
            128.0 + (b - luma) / 1.772 * 214.0 / 255.0,
            128.0 + (r - luma) / 1.402 * 214.0 / 255.0,
        ]
    }

    /// What an encoder that codes nothing was asked: for each frame, its
    /// stream, whether a keyframe, the quantizer and whether to refine.
    type Asked = Arc<Mutex<Vec<(usize, bool, u8, bool)>>>;

    /// An encoder that codes nothing: a frame of it is a byte, its stream's
    /// number, or none where its stream is `dumb`.
    struct Fake {
        stream: usize,
        asked: Asked,
        dumb: Option<usize>,
    }

    impl Backend for Fake {
        fn frame(
            &mut self,
            planes: &mut Planes,
            keyframe: bool,
            quantizer: u8,
            out: &mut Vec<u8>,
        ) -> anyhow::Result<bool> {
            if self.dumb == Some(self.stream) {
                return Ok(false);
            }
            self.asked
                .lock()
                .unwrap()
                .push((self.stream, keyframe, quantizer, planes.refine));
            out.push(self.stream as u8);
            Ok(true)
        }
    }

    /// A stream over the test picture's size on encoders that code nothing,
    /// and what they are asked.
    fn faked(dumb: Option<usize>) -> (Stream, Asked) {
        let asked = Asked::default();
        let mut opened = 0;
        let stream = Stream::open(W as u16, H as u16, |coded, _| {
            assert_eq!(coded, (W + 1, H + 1), "the size coded is even");
            opened += 1;
            Ok(Box::new(Fake {
                stream: opened - 1,
                asked: asked.clone(),
                dumb,
            }))
        })
        .unwrap();
        assert_eq!(opened, PLANES);
        (stream, asked)
    }

    /// Each plane's luma, a picture of the size coded with no stride.
    fn held(stream: &Stream) -> [Vec<u8>; PLANES] {
        stream.planes.each_ref().map(|plane| {
            let picture = &plane.picture;
            assert_eq!(picture.coded, (W + 1, H + 1));
            assert!(
                picture.uv.iter().all(|sample| *sample == 128),
                "a plane's own chroma is flat"
            );
            (0..H + 1)
                .flat_map(|row| &picture.y[row * picture.stride..][..W + 1])
                .copied()
                .collect()
        })
    }

    /// The planes hold the picture's samples as the protocol's text has
    /// them, each plane the luma of a grey picture, and past an odd side its
    /// last column and row again.
    #[test]
    fn each_plane_is_a_grey_picture_of_its_samples() {
        let (mut stream, _) = faked(None);
        let pixels = picture(pixel);
        // The first read is the whole picture whatever it is told changed.
        stream.read_bgrx(&pixels, W * 4, Some(&[])).unwrap();
        for (n, plane) in held(&stream).into_iter().enumerate() {
            for y in 0..H + 1 {
                for x in 0..W + 1 {
                    let want = samples(pixel(x.min(W - 1), y.min(H - 1)))[n];
                    let got = plane[y * (W + 1) + x];
                    assert!(
                        (f64::from(got) - want).abs() <= 1.5,
                        "plane {n} at {x},{y}: {got}, not {want:.1}"
                    );
                    assert!((16..=235).contains(&got), "within luma's swing: {got}");
                }
            }
        }
    }

    /// Damage read by its rectangles leaves the planes as the picture read
    /// whole does, from a buffer whose rows outside them are not the
    /// picture: rectangles inside it, along each edge, at its last corner
    /// and running past it.
    #[test]
    fn damage_is_read_as_the_whole_picture_is() {
        let (mut stream, _) = faked(None);
        let mut pixels = picture(pixel);
        stream.read_bgrx(&pixels, W * 4, None).unwrap();
        let rects = [
            (31, 20, 29, 21),
            (0, 0, 1, 1),
            (W - 1, 0, 1, H),
            (0, H - 1, W, 1),
            (W - 3, H - 2, 3, 2),
            (W - 10, H - 10, 40, 40),
            (W, H, 5, 5),
        ]
        .map(|(x, y, width, height)| Rect {
            x: x as u16,
            y: y as u16,
            width: width as u16,
            height: height as u16,
        });
        for (n, rect) in rects.into_iter().enumerate() {
            let inside = Rect {
                width: rect.width.min((W as u16).saturating_sub(rect.x)),
                height: rect.height.min((H as u16).saturating_sub(rect.y)),
                ..rect
            };
            paint(
                &mut pixels,
                inside,
                [200 - n as u8 * 20, 40 + n as u8 * 25, 90],
            );
            let mut rows = vec![0xAAu8; pixels.len()];
            for y in usize::from(inside.y)..usize::from(inside.y + inside.height) {
                rows[y * W * 4..][..W * 4].copy_from_slice(&pixels[y * W * 4..][..W * 4]);
            }
            stream.read_bgrx(&rows, W * 4, Some(&[rect])).unwrap();
            let (mut whole, _) = faked(None);
            whole.read_bgrx(&pixels, W * 4, None).unwrap();
            assert!(held(&stream) == held(&whole), "after rectangle {n}");
        }
    }

    /// Which planes a frame has, by its lengths.
    fn planes_of(frame: &[u8]) -> [bool; PLANES] {
        split_planes(frame).unwrap().map(|unit| unit.is_some())
    }

    /// A frame codes `Y`, and `U` and `V` each only where it is owed: in a
    /// keyframe, where the plane changed and in the frame after, in a frame
    /// asked finer than the plane's last, and in one that refines. Every
    /// plane coded is asked the frame's quantizer.
    #[test]
    fn a_plane_is_coded_where_it_changed() {
        let (mut stream, asked) = faked(None);
        let mut pixels = grey();
        let frame = |stream: &mut Stream,
                     pixels: &[u8],
                     changed: Option<&[Rect]>,
                     keyframe: bool,
                     quality: u8| {
            stream.read_bgrx(pixels, W * 4, changed).unwrap();
            let mut out = vec![0xEE];
            assert!(stream.encode(keyframe, quality, &mut out).unwrap());
            assert_eq!(out[0], 0xEE, "a frame is appended");
            let coded = planes_of(&out[1..]);
            let asked: Vec<_> = std::mem::take(&mut *asked.lock().unwrap());
            assert_eq!(
                asked,
                (0..PLANES)
                    .filter(|n| coded[*n])
                    .map(|n| (n, keyframe, qp(quality), false))
                    .collect::<Vec<_>>()
            );
            coded
        };
        let rect = Rect {
            x: 20,
            y: 30,
            width: 40,
            height: 10,
        };
        // The stream's first frame is a keyframe of every plane.
        stream.read_bgrx(&pixels, W * 4, None).unwrap();
        let mut first = Vec::new();
        assert!(stream.encode(false, 60, &mut first).unwrap());
        assert_eq!(planes_of(&first), [true; 3]);
        assert_eq!(
            std::mem::take(&mut *asked.lock().unwrap()),
            [0, 1, 2].map(|n| (n, true, qp(60), false))
        );

        // The frame after refines what the first carried, every plane's.
        let coded = frame(&mut stream, &pixels, Some(&[]), false, 60);
        assert_eq!(coded, [true; 3]);

        // Grey over grey: no colour changed, so Y alone.
        paint(&mut pixels, rect, [200; 3]);
        let coded = frame(&mut stream, &pixels, Some(&[rect]), false, 60);
        assert_eq!(coded, [true, false, false]);

        // A colour with no red difference from grey's: U changes, and V's
        // samples stay 128. U is coded in the frame after too, which
        // refines it.
        let blue = [255, 104, 128];
        assert_eq!(plane_samples(blue[0], blue[1], blue[2])[2], 128);
        paint(&mut pixels, rect, blue);
        let coded = frame(&mut stream, &pixels, Some(&[rect]), false, 60);
        assert_eq!(coded, [true, true, false]);
        let coded = frame(&mut stream, &pixels, Some(&[]), false, 60);
        assert_eq!(coded, [true, true, false]);
        let coded = frame(&mut stream, &pixels, Some(&[]), false, 60);
        assert_eq!(coded, [true, false, false]);

        // The same pixels read again change nothing.
        let coded = frame(&mut stream, &pixels, Some(&[rect]), false, 60);
        assert_eq!(coded, [true, false, false]);

        // Asked coarser, Y alone; asked finer than their last, all three,
        // once.
        let coded = frame(&mut stream, &pixels, Some(&[]), false, 30);
        assert_eq!(coded, [true, false, false]);
        let coded = frame(&mut stream, &pixels, Some(&[]), false, 90);
        assert_eq!(coded, [true; 3]);
        let coded = frame(&mut stream, &pixels, Some(&[]), false, 90);
        assert_eq!(coded, [true, false, false]);

        // A keyframe is every plane's.
        let coded = frame(&mut stream, &pixels, Some(&[]), true, 90);
        assert_eq!(coded, [true; 3]);

        // And so is a frame that refines, each plane told to.
        stream.refine();
        let mut out = Vec::new();
        assert!(stream.encode(false, 100, &mut out).unwrap());
        assert_eq!(planes_of(&out), [true; 3]);
        assert_eq!(
            std::mem::take(&mut *asked.lock().unwrap()),
            [0, 1, 2].map(|n| (n, false, qp(100), true))
        );
    }

    /// A keyframe one plane's encoder makes nothing of is no frame, with
    /// nothing appended; so is any frame Y's makes nothing of; and a frame
    /// that is no keyframe goes without a plane whose encoder makes none.
    #[test]
    fn a_keyframe_is_every_plane_s_or_no_frame() {
        let pixels = picture(pixel);
        for dumb in 0..PLANES {
            let (mut stream, asked) = faked(Some(dumb));
            stream.read_bgrx(&pixels, W * 4, None).unwrap();
            let mut out = vec![0xEE];
            assert!(!stream.encode(false, 90, &mut out).unwrap(), "plane {dumb}");
            assert_eq!(out, [0xEE]);
            assert!(!stream.encode(true, 90, &mut out).unwrap());
            assert_eq!(out, [0xEE]);
            // Asked again each time, a keyframe: none has been sent.
            assert!(asked.lock().unwrap().iter().all(|asked| asked.1));
        }
        let (mut stream, _) = faked(None);
        stream.read_bgrx(&pixels, W * 4, None).unwrap();
        let mut out = Vec::new();
        assert!(stream.encode(false, 90, &mut out).unwrap());
        for (dumb, coded) in [(1, Some([true, false, true])), (0, None)] {
            for plane in &mut stream.planes {
                plane.backend = Box::new(Fake {
                    stream: 0,
                    asked: Asked::default(),
                    dumb: None,
                });
            }
            stream.planes[dumb].backend = Box::new(Fake {
                stream: 0,
                asked: Asked::default(),
                dumb: Some(0),
            });
            stream.refine();
            out.clear();
            assert_eq!(stream.encode(false, 90, &mut out).unwrap(), coded.is_some());
            assert_eq!((!out.is_empty()).then(|| planes_of(&out)), coded);
        }
    }

    /// A keyframe asked midstream and not sent, whichever plane's encoder
    /// made nothing of it, leaves the next frame a keyframe of every plane,
    /// though it is not asked for one: the client waits for it, and where `Y`
    /// was coded, `Y`'s next would refer to the one never sent.
    #[test]
    fn a_keyframe_not_sent_is_owed() {
        let pixels = picture(pixel);
        for dumb in 0..PLANES {
            let (mut stream, _) = faked(None);
            stream.read_bgrx(&pixels, W * 4, None).unwrap();
            let mut out = Vec::new();
            assert!(stream.encode(false, 90, &mut out).unwrap());
            let asked = Asked::default();
            let fake = |stream, dumb| {
                Box::new(Fake {
                    stream,
                    asked: asked.clone(),
                    dumb,
                })
            };
            for (n, plane) in stream.planes.iter_mut().enumerate() {
                plane.backend = fake(n, None);
            }
            stream.planes[dumb].backend = fake(dumb, Some(dumb));
            out.clear();
            assert!(!stream.encode(true, 90, &mut out).unwrap(), "plane {dumb}");
            assert!(out.is_empty());
            stream.planes[dumb].backend = fake(dumb, None);
            asked.lock().unwrap().clear();
            assert!(stream.encode(false, 90, &mut out).unwrap());
            assert_eq!(planes_of(&out), [true; 3]);
            assert_eq!(
                std::mem::take(&mut *asked.lock().unwrap())
                    .iter()
                    .map(|asked| (asked.0, asked.1))
                    .collect::<Vec<_>>(),
                [(0, true), (1, true), (2, true)],
                "plane {dumb}"
            );
            // Sent, it is owed no more.
            out.clear();
            assert!(stream.encode(false, 90, &mut out).unwrap());
            assert!(asked.lock().unwrap().iter().all(|asked| !asked.1));
        }
    }

    /// A frame not sent spends nothing of what its planes were owed: a
    /// change of colour is still owed its frames, and a refinement its pass,
    /// by the frame that is sent in its place.
    #[test]
    fn a_frame_not_sent_spends_nothing_its_planes_were_owed() {
        let (mut stream, _) = faked(None);
        let mut pixels = grey();
        stream.read_bgrx(&pixels, W * 4, None).unwrap();
        let mut out = Vec::new();
        // The first frame and the one after spend the first read's.
        for _ in 0..2 {
            out.clear();
            assert!(stream.encode(false, 60, &mut out).unwrap());
            assert_eq!(planes_of(&out), [true; 3]);
        }
        let asked = Asked::default();
        let fake = |stream, dumb| {
            Box::new(Fake {
                stream,
                asked: asked.clone(),
                dumb,
            })
        };
        for (n, plane) in stream.planes.iter_mut().enumerate() {
            plane.backend = fake(n, None);
        }
        // A change of colour, owed a frame twice over in U and V, and a
        // refinement asked, all three made into a keyframe V's encoder makes
        // nothing of.
        let rect = Rect {
            x: 20,
            y: 30,
            width: 40,
            height: 10,
        };
        paint(&mut pixels, rect, [200, 40, 40]);
        stream.read_bgrx(&pixels, W * 4, Some(&[rect])).unwrap();
        stream.refine();
        stream.planes[2].backend = fake(2, Some(2));
        out.clear();
        assert!(!stream.encode(true, 60, &mut out).unwrap());
        stream.planes[2].backend = fake(2, None);
        asked.lock().unwrap().clear();
        // The keyframe sent refines every plane, and leaves U and V the
        // change's second frame.
        assert!(stream.encode(false, 60, &mut out).unwrap());
        assert_eq!(
            std::mem::take(&mut *asked.lock().unwrap()),
            [0, 1, 2].map(|n| (n, true, qp(60), true))
        );
        for coded in [[true; 3], [true, false, false]] {
            out.clear();
            assert!(stream.encode(false, 60, &mut out).unwrap());
            assert_eq!(planes_of(&out), coded);
        }
    }

    /// A window dragged over a desktop of a faint colour, its edge strong in
    /// luma and six levels in `U`, costs `U` about as much at QP 22 as at QP
    /// 18: libx264 searches a colour difference's plane to a fraction of a
    /// pixel, short of which, from QP 20, it codes that edge again every frame,
    /// over twice the bytes.
    #[test]
    fn a_faint_edge_in_colour_costs_no_more_down_the_walk() {
        let (w, h) = (640, 384);
        // The window, 300×200 at the top 40, moved 3 pixels right a frame.
        let (width, height, top, step) = (300, 200, 40, 3);
        // The desktop B 215, G 200, R 200, `U` 134; the window grey with a
        // dark line every fourth row, `U` 128.
        let desktop = |left: usize| -> Vec<u8> {
            let mut pixels = Vec::with_capacity(w * h * 4);
            for y in 0..h {
                for x in 0..w {
                    let window =
                        (left..left + width).contains(&x) && (top..top + height).contains(&y);
                    pixels.extend_from_slice(match (window, y % 4) {
                        (false, _) => &[215, 200, 200, 0],
                        (true, 0) => &[0, 0, 0, 0],
                        (true, _) => &[200, 200, 200, 0],
                    });
                }
            }
            pixels
        };
        let colour_bytes = |quality: u8| -> usize {
            let mut coder = ThreePlanes(Encoder::X264.coder().unwrap());
            let mut stream = coder.open(w as u16, h as u16).unwrap();
            let mut out = Vec::new();
            stream.read_bgrx(&desktop(0), w * 4, None).unwrap();
            assert!(stream.encode(true, quality, &mut out).unwrap());
            let mut bytes = 0;
            for frame in 1..=30 {
                let moved = Rect {
                    x: (step * (frame - 1)) as u16,
                    y: top as u16,
                    width: (width + step) as u16,
                    height: height as u16,
                };
                stream
                    .read_bgrx(&desktop(step * frame), w * 4, Some(&[moved]))
                    .unwrap();
                out.clear();
                assert!(stream.encode(false, quality, &mut out).unwrap());
                bytes += split_planes(&out).unwrap()[1].map_or(0, <[u8]>::len);
            }
            bytes
        };
        assert_eq!((qp(90), qp(75)), (18, 22));
        let (fine, coarse) = (colour_bytes(90), colour_bytes(75));
        assert!(
            coarse * 2 < fine * 3,
            "U: {coarse} bytes at QP 22, {fine} at 18"
        );
    }

    /// A frame before any picture is an error, and so is a picture of no
    /// pixels or one its buffer does not hold.
    #[test]
    fn a_frame_before_any_picture_is_an_error() {
        let (mut stream, _) = faked(None);
        assert!(stream.encode(false, 90, &mut Vec::new()).is_err());
        assert!(stream.read_bgrx(&[0; 16], W * 4, None).is_err());
        let mut coder = ThreePlanes(Encoder::X264.coder().unwrap());
        assert!(coder.open(0, 10).is_err());
    }

    /// A stream's three decoders, one a plane, and the planes each last
    /// decoded: the picture a client holds.
    struct Page {
        decoders: [Decoder; PLANES],
        planes: [Vec<u8>; PLANES],
        /// How far from 128 a plane's own chroma may decode.
        grey: u8,
    }

    impl Page {
        fn new(grey: u8) -> Self {
            Self {
                decoders: std::array::from_fn(|_| Decoder::new().unwrap()),
                planes: Default::default(),
                grey,
            }
        }

        /// Decode a frame's planes, each with its own decoder, and hold the
        /// picture against `pixels`: every sample of every plane within
        /// `tolerance` levels. Which planes the frame had.
        fn takes(&mut self, frame: &[u8], pixels: &[u8], tolerance: f64) -> [bool; PLANES] {
            let units = split_planes(frame).unwrap();
            for ((unit, decoder), plane) in
                units.iter().zip(&mut self.decoders).zip(&mut self.planes)
            {
                let Some(unit) = unit else { continue };
                let mut out = Vec::new();
                let decoded = decoder
                    .decode(unit, &mut out)
                    .unwrap()
                    .expect("a picture for every unit");
                assert_eq!((decoded.width, decoded.height), (W + 1, H + 1));
                let luma = decoded.width * decoded.height;
                let off = out[luma..].iter().map(|sample| sample.abs_diff(128)).max();
                assert!(
                    off <= Some(self.grey),
                    "a plane's picture is grey: its chroma is {off:?} from 128"
                );
                out.truncate(luma);
                *plane = out;
            }
            for (n, plane) in self.planes.iter().enumerate() {
                for y in 0..H {
                    for x in 0..W {
                        let at = (y * W + x) * 4;
                        let want = samples([pixels[at], pixels[at + 1], pixels[at + 2]])[n];
                        let got = f64::from(plane[y * (W + 1) + x]);
                        assert!(
                            (got - want).abs() <= tolerance,
                            "plane {n} at {x},{y}: {got}, not {want:.1}"
                        );
                    }
                }
            }
            units.map(|unit| unit.is_some())
        }
    }

    /// Whether every plane of a frame is an IDR with its parameter sets, or
    /// none is an IDR.
    fn keyframe(frame: &[u8]) -> bool {
        let idrs: Vec<bool> = split_planes(frame)
            .unwrap()
            .into_iter()
            .flatten()
            .map(|unit| {
                let types = nal_types(unit);
                let idr = types.contains(&5);
                assert_eq!(idr, types.contains(&7) && types.contains(&8), "{types:?}");
                assert!(idr || types.contains(&1), "a frame: {types:?}");
                idr
            })
            .collect();
        assert!(idrs.iter().all(|idr| *idr == idrs[0]), "{idrs:?}");
        idrs[0]
    }

    /// The frames `encoder` codes of the three planes decode with
    /// libavcodec's software decoder, a decoder a plane, to the picture they
    /// were coded from, a colour sample for every pixel: the first a
    /// keyframe of every plane, then damage in colour, damage with none,
    /// which is Y's frame alone, a keyframe asked for, and a frame that
    /// refines. Within `tolerance` levels of the picture at the dial's fine
    /// end, each plane's own chroma within `grey` of 128.
    fn frames_decode_to_the_picture(encoder: &Encoder, tolerance: f64, grey: u8) {
        let mut coder = ThreePlanes(encoder.coder().unwrap());
        let mut stream = coder.open(W as u16, H as u16).unwrap();
        let mut page = Page::new(grey);
        let mut pixels = picture(pixel);
        let corner = Rect {
            x: 1,
            y: 1,
            width: 1,
            height: 1,
        };
        stream.read_bgrx(&pixels, W * 4, Some(&[corner])).unwrap();
        let mut frame = Vec::new();
        assert!(stream.encode(false, 100, &mut frame).unwrap());
        assert!(keyframe(&frame), "a stream's first frame is a keyframe");
        assert_eq!(page.takes(&frame, &pixels, tolerance), [true; 3]);

        // A rectangle changes colour, and the frame after it is no keyframe.
        let rect = Rect {
            x: 31,
            y: 20,
            width: 29,
            height: 21,
        };
        paint(&mut pixels, rect, [40, 200, 90]);
        stream.read_bgrx(&pixels, W * 4, Some(&[rect])).unwrap();
        frame.clear();
        assert!(stream.encode(false, 100, &mut frame).unwrap());
        assert!(!keyframe(&frame));
        assert_eq!(page.takes(&frame, &pixels, tolerance), [true; 3]);

        // A rectangle along the bottom edge and to the last column changes
        // colour: its last row and column are the picture's, coded again
        // past them.
        let edge = Rect {
            x: 41,
            y: (H - 3) as u16,
            width: (W - 41) as u16,
            height: 3,
        };
        paint(&mut pixels, edge, [90, 60, 220]);
        stream.read_bgrx(&pixels, W * 4, Some(&[edge])).unwrap();
        frame.clear();
        assert!(stream.encode(false, 100, &mut frame).unwrap());
        assert_eq!(page.takes(&frame, &pixels, tolerance), [true; 3]);
        // The frame after refines the planes that changed, and the one
        // after that has nothing owed but Y's.
        for coded in [[true; 3], [true, false, false]] {
            frame.clear();
            assert!(stream.encode(false, 100, &mut frame).unwrap());
            assert_eq!(page.takes(&frame, &pixels, tolerance), coded);
        }

        // A keyframe asked for is one, which decoders can start from.
        frame.clear();
        assert!(stream.encode(true, 100, &mut frame).unwrap());
        assert!(keyframe(&frame));
        assert_eq!(Page::new(grey).takes(&frame, &pixels, tolerance), [true; 3]);
        assert_eq!(page.takes(&frame, &pixels, tolerance), [true; 3]);

        // And one that refines is every plane's.
        stream.refine();
        frame.clear();
        assert!(stream.encode(false, 100, &mut frame).unwrap());
        assert!(!keyframe(&frame));
        assert_eq!(page.takes(&frame, &pixels, tolerance), [true; 3]);
    }

    /// libx264's three planes decode to the picture, on every machine, and
    /// each plane's own chroma to 128 exactly.
    #[test]
    fn libx264_planes_decode_to_the_picture_with_libavcodecs_software_decoder() {
        frames_decode_to_the_picture(&Encoder::X264, 8.0, 0);
    }

    /// The hardware's three planes decode to the picture, near enough, and
    /// each plane's own chroma to within two levels of 128: testdesktop2's
    /// leaves one sample in thirty a level off and none more than two, the
    /// worst at the corner past an odd picture's last pixel. Passes with a
    /// word where this machine has no encoder.
    #[test]
    fn hardware_planes_decode_to_the_picture_with_libavcodecs_software_decoder() {
        let Some(encoder) = h264::hardware("the hardware's three planes are not exercised") else {
            return;
        };
        frames_decode_to_the_picture(&encoder, 10.0, 2);
    }

    /// Colours a pixel apart stay apart, across and down: the four of every
    /// 2×2 that a picture at 4:2:0 would have averaged into one.
    #[test]
    fn colours_a_pixel_apart_stay_apart() {
        let mut coder = ThreePlanes(Encoder::X264.coder().unwrap());
        let mut stream = coder.open(W as u16, H as u16).unwrap();
        let pixels = picture(pixel);
        stream.read_bgrx(&pixels, W * 4, None).unwrap();
        let mut frame = Vec::new();
        assert!(stream.encode(false, 100, &mut frame).unwrap());
        let mut page = Page::new(0);
        page.takes(&frame, &pixels, 255.0);
        for (n, plane) in page.planes.iter().enumerate().skip(1) {
            let sample = |x: usize, y: usize| f64::from(plane[y * (W + 1) + x]);
            let want = |x: usize, y: usize| samples(pixel(x, y))[n];
            // Each pair across and down is some 40 or 80 levels apart in
            // the picture.
            for y in 0..H - 1 {
                for x in 0..W - 1 {
                    for (nx, ny) in [(x + 1, y), (x, y + 1)] {
                        let apart = want(x, y) - want(nx, ny);
                        assert!(apart.abs() > 30.0, "{apart}");
                        let got = sample(x, y) - sample(nx, ny);
                        assert!(
                            got * apart.signum() > apart.abs() * 0.8,
                            "plane {n}, {x},{y} and {nx},{ny}: {got:.0} apart, not {apart:.0}"
                        );
                    }
                }
            }
        }
    }

    /// A desktop whose change has no colour in it is Y's stream alone, at
    /// libx264's hands: grey typed over grey is one access unit a frame,
    /// and the picture stays the desktop's.
    #[test]
    fn a_change_of_no_colour_is_a_frame_of_y_alone() {
        let mut coder = ThreePlanes(Encoder::X264.coder().unwrap());
        let mut stream = coder.open(W as u16, H as u16).unwrap();
        let mut page = Page::new(0);
        let mut pixels = grey();
        stream.read_bgrx(&pixels, W * 4, None).unwrap();
        let mut frame = Vec::new();
        assert!(stream.encode(false, 100, &mut frame).unwrap());
        assert_eq!(page.takes(&frame, &pixels, 6.0), [true; 3]);
        // The frame after refines every plane, and then none but Y is owed.
        frame.clear();
        assert!(stream.encode(false, 100, &mut frame).unwrap());
        assert_eq!(page.takes(&frame, &pixels, 6.0), [true; 3]);
        for n in 0..4u16 {
            let rect = Rect {
                x: 10 + n * 30,
                y: 12 + n * 9,
                width: 33,
                height: 17,
            };
            paint(&mut pixels, rect, [(60 + n * 40) as u8; 3]);
            stream.read_bgrx(&pixels, W * 4, Some(&[rect])).unwrap();
            frame.clear();
            assert!(stream.encode(false, 100, &mut frame).unwrap());
            assert!(!keyframe(&frame));
            assert_eq!(page.takes(&frame, &pixels, 6.0), [true, false, false]);
        }
    }

    /// The video encoding's frames of the three planes, through its
    /// framing: the length word is the frame's, the frame its planes
    /// behind their lengths, and a settle frame codes all three.
    #[test]
    fn the_video_encodings_frames_are_the_three_planes() {
        let mut coder = ThreePlanes(Encoder::X264.coder().unwrap());
        let mut encoder = VideoEncoder::new(&mut coder, W as u16, H as u16).unwrap();
        let mut page = Page::new(0);
        let pixels = grey();
        encoder.read(&pixels, W * 4, None).unwrap();
        let mut out = Vec::new();
        assert!(
            encoder
                .encode(false, crate::rfb::QUALITY, &mut out)
                .unwrap()
        );
        assert!(encoder.settle_owed());
        let mut frame = |out: &mut Vec<u8>| {
            let (header, frame) = out.split_first_chunk::<FRAME_HEADER_LEN>().unwrap();
            assert_eq!(
                wlshare_proto::video::parse_frame_header(header).unwrap(),
                (wlshare_proto::video::Codec::H264Planes, frame.len())
            );
            let coded = page.takes(frame, &pixels, 8.0);
            out.clear();
            coded
        };
        assert_eq!(frame(&mut out), [true; 3]);
        // Nothing changes: the frame after the first refines every plane,
        // the next is Y's alone, and a settle frame is every plane's.
        for coded in [[true; 3], [true, false, false]] {
            encoder.read(&pixels, W * 4, Some(&[])).unwrap();
            assert!(
                encoder
                    .encode(false, crate::rfb::QUALITY, &mut out)
                    .unwrap()
            );
            assert_eq!(frame(&mut out), coded);
        }
        assert!(encoder.settle(&mut out).unwrap());
        assert_eq!(frame(&mut out), [true; 3]);
    }

    /// The three planes through an encoding agent are what its encoder codes
    /// of them on the daemon's own machine, byte for byte: each plane a
    /// stream of the agent's, its copy of the plane's picture the daemon's.
    /// libx264 behind the agent, told what each plane's samples are, so a
    /// colour difference's plane is searched to a fraction of a pixel there
    /// as at home. A
    /// picture, colour changed in two places a frame down the dial, a frame
    /// of none, one that refines and a keyframe; over the connection, packed
    /// and as they are, and through memory the two share.
    #[test]
    fn the_planes_through_an_agent_are_its_encoders_own() {
        for agent in [
            h264::agent(Encoder::X264),
            h264::copying_agent(Encoder::X264),
            h264::sharing_agent(Encoder::X264),
        ] {
            let mut home = Stream::open(W as u16, H as u16, |coded, samples| {
                super::super::Coder::X264.backend(coded, samples)
            })
            .unwrap();
            let mut coder = ThreePlanes(agent.coder().unwrap());
            let mut away = coder.open(W as u16, H as u16).unwrap();
            let mut pixels = picture(pixel);
            let mut frame = |pixels: &[u8], changed: Option<&[Rect]>, refine, keyframe, quality| {
                let streams: [&mut dyn VideoStream; 2] = [&mut home, &mut *away];
                let [home, away] = streams.map(|stream| {
                    stream.read_bgrx(pixels, W * 4, changed).unwrap();
                    if refine {
                        stream.refine();
                    }
                    let mut frame = Vec::new();
                    assert!(stream.encode(keyframe, quality, &mut frame).unwrap());
                    frame
                });
                assert!(home == away, "the agent's planes are not the encoder's own");
                planes_of(&home)
            };
            assert_eq!(frame(&pixels, None, false, false, 50), [true; 3]);
            let mut state = 0x1234_5678u32;
            for n in 0..8u8 {
                let mut rects = Vec::new();
                for _ in 0..2 {
                    state ^= state << 13;
                    state ^= state >> 17;
                    state ^= state << 5;
                    let rect = Rect {
                        x: (state % 120) as u16,
                        y: (state >> 8) as u16 % 70,
                        width: 1 + (state >> 16) as u16 % 40,
                        height: 1 + (state >> 24) as u16 % 28,
                    };
                    let [b, g, r] = (state >> 4).to_le_bytes()[..3] else {
                        unreachable!()
                    };
                    paint(&mut pixels, rect, [b, g, r]);
                    rects.push(rect);
                }
                assert_eq!(
                    frame(&pixels, Some(&rects), false, false, 90 - n * 7),
                    [true; 3]
                );
                frame(&pixels, Some(&[]), false, false, 100);
                frame(&pixels, Some(&[]), n % 3 == 0, n == 5, 100);
            }
        }
    }

    /// The three planes through an agent decode to the picture with
    /// libavcodec's software decoder, libx264 behind the agent on every
    /// machine.
    #[test]
    fn the_planes_through_an_agent_decode_to_the_picture() {
        frames_decode_to_the_picture(&h264::agent(Encoder::X264), 8.0, 0);
        frames_decode_to_the_picture(&h264::sharing_agent(Encoder::X264), 8.0, 0);
    }

    /// A stream made again, as a resized desktop's is, takes the places in
    /// the memory a daemon shares with its agent that the old stream's three
    /// planes let go, in memory with room for three planes and no more: the
    /// old stream dropped first, as the session does, the new one is opened
    /// in its place and codes; with the old one still held, there is no room.
    #[test]
    fn a_stream_made_again_takes_the_places_its_old_one_lets_go() {
        let plane = wlshare_core::agent::shared::picture_bytes(Format::Nv12, (W + 1, H + 1));
        let mut coder = ThreePlanes(h264::sharing_agent_of(3 * plane as u64).coder().unwrap());
        let pixels = picture(pixel);
        for _ in 0..2 {
            let mut held = VideoEncoder::new(&mut coder, W as u16, H as u16).unwrap();
            held.read(&pixels, W * 4, None).unwrap();
            assert!(held.encode(false, 90, &mut Vec::new()).unwrap());
            assert!(
                VideoEncoder::new(&mut coder, W as u16, H as u16).is_err(),
                "a second stream found room beside the first"
            );
            // As `restart_video` does: the old stream ended, then the new one
            // asked for, a pixel smaller each way.
            drop(held);
            let mut again = VideoEncoder::new(&mut coder, (W - 2) as u16, (H - 2) as u16)
                .expect("the old stream's places");
            again.read(&pixels, W * 4, None).unwrap();
            assert!(again.encode(false, 90, &mut Vec::new()).unwrap());
        }
    }

    /// The hardware's three planes through an agent, as a daemon with no GPU
    /// is sent them and as one that shares memory with the agent has them
    /// read where it wrote them, decode to the picture as the hardware's at
    /// home do. Passes with a word where this machine has no encoder.
    #[test]
    fn hardware_planes_through_an_agent_decode_to_the_picture() {
        let Some(hardware) =
            h264::hardware("the hardware's three planes behind an agent are not exercised")
        else {
            return;
        };
        let Encoder::Vaapi { device, low_power } = &hardware else {
            unreachable!("the hardware is VA-API's")
        };
        let again = Encoder::Vaapi {
            device: device.clone(),
            low_power: *low_power,
        };
        for encoder in [h264::agent(hardware), h264::sharing_agent(again)] {
            frames_decode_to_the_picture(&encoder, 10.0, 2);
        }
    }
}
