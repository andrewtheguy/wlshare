//! HEVC at 4:4:4 by libx265, for the tests alone: an encoder that makes a
//! stream a decoder takes where the hardware's, a Mac's, is not there, so
//! that the video's way from the desktop's pixels to HEVC's bytes, through
//! an encoding agent, is run whole on Linux. Nothing the daemon or the agent
//! ships codes by it or links it, and it is set to be right, not quick: the
//! one shape hevc-wasm decodes ([`wlshare_core::hevc::shape`]), each frame at
//! the quantizer it is handed, one in and one out.
//!
//! It codes the picture whole, whatever [`Planes`] says stood still or is to
//! be refined: that an encoder is told as much is the mock's to hold
//! ([`wlshare_core::hevc::Mock`]).
//!
//! The bindings are what of `x265.h` this calls, through the table of its
//! functions `x265_api_query` hands out, whose name, unlike the encoder's
//! own, is not each build's. libx265 moves what is in that table and in its
//! picture from build to build under one major version, and hands its table
//! to whoever asks, so a build other than the bindings' is refused before
//! either is read.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr;

use wlshare_core::h264::{Backend, Format, Planes};

/// The build of `x265.h` the bindings are written from, 4.1's, and the one
/// they are used with.
const BUILD: c_int = 215;

const TYPE_AUTO: c_int = 0;
const TYPE_IDR: c_int = 1;

/// The start of `x265_api`, as far as this calls it; what it does not is
/// named for its place alone.
#[repr(C)]
struct Api {
    _major_version: c_int,
    _build: c_int,
    _sizes: [c_int; 5],
    _bit_depth: c_int,
    _version: *const c_char,
    _build_info: *const c_char,
    param_alloc: unsafe extern "C" fn() -> *mut c_void,
    param_free: unsafe extern "C" fn(*mut c_void),
    _param_default: *const c_void,
    param_parse: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
    _scenecut_aware_qp_param_parse: *const c_void,
    _param_apply_profile: *const c_void,
    param_default_preset: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
    picture_alloc: unsafe extern "C" fn() -> *mut Picture,
    picture_free: unsafe extern "C" fn(*mut Picture),
    picture_init: unsafe extern "C" fn(*mut c_void, *mut Picture),
    encoder_open: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    _encoder_parameters: *const c_void,
    _encoder_reconfig: *const c_void,
    _encoder_reconfig_zone: *const c_void,
    _encoder_headers: *const c_void,
    _configure_vbv_end: *const c_void,
    encoder_encode: unsafe extern "C" fn(
        *mut c_void,
        *mut *mut Nal,
        *mut u32,
        *mut Picture,
        *mut Picture,
    ) -> c_int,
    _encoder_get_stats: *const c_void,
    _encoder_log: *const c_void,
    encoder_close: unsafe extern "C" fn(*mut c_void),
}

/// The start of `x265_picture`, which libx265 allocates whole.
#[repr(C)]
struct Picture {
    pts: i64,
    _dts: i64,
    _vbv_end: c_int,
    _user_data: *mut c_void,
    planes: [*mut c_void; 4],
    stride: [c_int; 4],
    _bit_depth: c_int,
    slice_type: c_int,
    _poc: c_int,
    _colour_space: c_int,
    force_qp: c_int,
}

#[repr(C)]
struct Nal {
    _type: u32,
    bytes: u32,
    payload: *const u8,
}

#[link(name = "x265")]
unsafe extern "C" {
    fn x265_api_query(bit_depth: c_int, build: c_int, error: *mut c_int) -> *const Api;
}

/// What makes the stream hevc-wasm's shape, and one libx265 codes the same
/// every time: one slice a picture, a wavefront's row for each row of blocks,
/// I and P pictures, and none of the tools it refuses. The quantizer is the
/// constant rate control's, never used, each picture's being forced.
const SETTINGS: [(&CStr, &CStr); 21] = [
    (c"qp", c"28"),
    (c"slices", c"1"),
    (c"wpp", c"1"),
    (c"pools", c"2"),
    (c"frame-threads", c"1"),
    (c"keyint", c"-1"),
    (c"scenecut", c"0"),
    (c"open-gop", c"0"),
    (c"bframes", c"0"),
    (c"repeat-headers", c"1"),
    (c"info", c"0"),
    (c"amp", c"0"),
    (c"sao", c"0"),
    (c"temporal-mvp", c"0"),
    (c"signhide", c"0"),
    (c"weightp", c"0"),
    (c"tskip", c"0"),
    (c"strong-intra-smoothing", c"0"),
    (c"psy-rd", c"0"),
    (c"psy-rdoq", c"0"),
    (c"log-level", c"error"),
];

/// One libx265 encoder over a stream's picture at 4:4:4.
pub(super) struct Stream {
    api: &'static Api,
    param: *mut c_void,
    picture: *mut Picture,
    encoder: *mut c_void,
    pts: i64,
}

// SAFETY: what the pointers are to is this value's alone, used from one
// thread at a time; libx265's own threads are its business.
unsafe impl Send for Stream {}

impl Stream {
    /// An encoder over a `width`×`height` picture.
    pub(super) fn open((width, height): (usize, usize)) -> anyhow::Result<Self> {
        // SAFETY: the table is libx265's own, there for the process's life;
        // each allocation is checked before use, and what came before a
        // failure is freed by `Drop`. The strings are read in the call.
        unsafe {
            let mut error = 0;
            let api = x265_api_query(8, BUILD, &mut error);
            anyhow::ensure!(
                !api.is_null(),
                "libx265 has no 8-bit encoder of build {BUILD} ({error})"
            );
            // The table's first two numbers, its major version and its build,
            // which every build has there.
            let [_, build] = *api.cast::<[c_int; 2]>();
            anyhow::ensure!(
                build == BUILD,
                "libx265 is build {build}, and these bindings are of {BUILD} (4.1) alone"
            );
            let api = &*api;
            let mut stream = Self {
                api,
                param: (api.param_alloc)(),
                picture: (api.picture_alloc)(),
                encoder: ptr::null_mut(),
                pts: 0,
            };
            anyhow::ensure!(
                !stream.param.is_null() && !stream.picture.is_null(),
                "libx265 could not allocate an encoder"
            );
            anyhow::ensure!(
                (api.param_default_preset)(
                    stream.param,
                    c"ultrafast".as_ptr(),
                    c"zerolatency".as_ptr()
                ) == 0,
                "libx265 has no such preset"
            );
            let size = std::ffi::CString::new(format!("{width}x{height}"))?;
            let picture = [
                (c"input-res", size.as_c_str()),
                (c"input-csp", c"i444"),
                (c"fps", c"60"),
            ];
            for (name, value) in picture.into_iter().chain(SETTINGS) {
                anyhow::ensure!(
                    (api.param_parse)(stream.param, name.as_ptr(), value.as_ptr()) == 0,
                    "libx265 takes no {name:?} of {value:?}"
                );
            }
            (api.picture_init)(stream.param, stream.picture);
            stream.encoder = (api.encoder_open)(stream.param);
            anyhow::ensure!(
                !stream.encoder.is_null(),
                "libx265 opened no encoder over a {width}x{height} picture"
            );
            Ok(stream)
        }
    }
}

impl Backend for Stream {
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
        // SAFETY: the picture is this value's, and points into the planes,
        // which outlive the call and which libx265 copies; the NAL units it
        // returns are its own, each read within the size it says.
        unsafe {
            let picture = &mut *self.picture;
            for (at, plane) in planes.split().into_iter().enumerate() {
                picture.planes[at] = plane.as_ptr().cast_mut().cast();
                picture.stride[at] = planes.stride as c_int;
            }
            picture.slice_type = if keyframe { TYPE_IDR } else { TYPE_AUTO };
            picture.force_qp = c_int::from(quantizer) + 1;
            picture.pts = self.pts;
            self.pts += 1;
            let (mut nals, mut count) = (ptr::null_mut(), 0);
            let made = (self.api.encoder_encode)(
                self.encoder,
                &mut nals,
                &mut count,
                picture,
                ptr::null_mut(),
            );
            anyhow::ensure!(made >= 0, "libx265 failed to code a frame ({made})");
            if made == 0 || count == 0 {
                return Ok(false);
            }
            for nal in std::slice::from_raw_parts(nals, count as usize) {
                out.extend_from_slice(std::slice::from_raw_parts(nal.payload, nal.bytes as usize));
            }
            Ok(true)
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: each is this value's, and freed once.
        unsafe {
            if !self.encoder.is_null() {
                (self.api.encoder_close)(self.encoder);
            }
            if !self.picture.is_null() {
                (self.api.picture_free)(self.picture);
            }
            if !self.param.is_null() {
                (self.api.param_free)(self.param);
            }
        }
    }
}

mod tests {
    use std::io::Write as _;
    use std::process::{Command, Output, Stdio};
    use std::sync::Arc;

    use wlshare_core::agent::link::{Codec, Codes};
    use wlshare_core::agent::{client as remote, serve};
    use wlshare_core::hevc;
    use wlshare_proto::video::{Codec as VideoCodec, FRAME_HEADER_LEN, parse_frame_header};

    use super::super::tests::{KEY, agent_sharing_of, bt601, shared_memory};
    use super::super::{Coder, Encoder, FullChroma, picture, qp};
    use super::*;
    use crate::rfb::video::VideoEncoder;
    use crate::rfb::{CoderError, Rect, VideoCoder, VideoStream};

    /// The coder with no agent before it: libx265 over the picture the
    /// daemon converted.
    struct AtHome;

    impl VideoCoder for AtHome {
        fn open(&mut self, width: u16, height: u16) -> Result<Box<dyn VideoStream>, CoderError> {
            let stream = Stream::open((width.into(), height.into())).unwrap();
            Ok(Box::new(picture::Stream::new(
                width,
                height,
                Box::new(stream),
                qp,
                VideoCodec::Hevc,
            )))
        }
    }

    /// `ffmpeg` on the path, run with `args` over an Annex B stream of HEVC.
    fn ffmpeg(loglevel: &str, args: &[&str], stream: &[u8]) -> Output {
        let mut ffmpeg = Command::new("ffmpeg")
            // Its log is read, and is not to be coloured.
            .env_remove("AV_LOG_FORCE_COLOR")
            .env("AV_LOG_FORCE_NOCOLOR", "1")
            .args(["-hide_banner", "-loglevel", loglevel])
            .args(["-f", "hevc", "-i", "pipe:0"])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the HEVC tests decode with ffmpeg, which must be installed");
        let (mut stdin, stream) = (ffmpeg.stdin.take().unwrap(), stream.to_vec());
        let writer = std::thread::spawn(move || stdin.write_all(&stream));
        let output = ffmpeg.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        writer.join().unwrap().unwrap();
        output
    }

    /// The quantizer of every slice of `stream`, in order, as ffmpeg's
    /// `trace_headers` reads the picture parameter set's and each slice's
    /// difference from it.
    fn quantizers(stream: &[u8]) -> Vec<i64> {
        let args = ["-c", "copy", "-bsf:v", "trace_headers", "-f", "null", "-"];
        let trace = ffmpeg("trace", &args, stream).stderr;
        let (mut initial, mut slices) = (None, Vec::new());
        // `[trace_headers @ 0x…] <bit> <field> <bits> = <value>`.
        for line in String::from_utf8_lossy(&trace).lines() {
            let mut words = line.split_whitespace();
            if words.next() != Some("[trace_headers") {
                continue;
            }
            let value = || line.rsplit('=').next().unwrap().trim().parse::<i64>();
            match words.nth(3) {
                Some("init_qp_minus26") => initial = Some(26 + value().unwrap()),
                Some("slice_qp_delta") => {
                    slices.push(initial.expect("a parameter set first") + value().unwrap());
                }
                _ => {}
            }
        }
        slices
    }

    /// Peak signal to noise, in decibels, of a decoded plane against what
    /// `pixels` are at `component` of BT.601.
    fn psnr(pixels: &[u8], component: usize, plane: &[u8]) -> f64 {
        let error: f64 = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(plane)
            .map(|(pixel, &got)| {
                (bt601([pixel[0], pixel[1], pixel[2]])[component] - f64::from(got)).powi(2)
            })
            .sum();
        10.0 * (255.0f64.powi(2) * plane.len() as f64 / error).log10()
    }

    /// The video at 4:4:4 in HEVC, from the desktop's pixels to a decoder's:
    /// the daemon's choice of it, its conversion and its framing, the link to
    /// an agent that codes it, and an encoder that makes a stream of it. A
    /// desktop of odd sides, in colours only 4:4:4 keeps apart, whole, then
    /// damaged in a buffer that holds nothing else of it, then standing still
    /// and damaged again as the dial walks, with a keyframe asked for once.
    /// Over the connection, packed and as it is, and through memory the two
    /// share, every frame is byte for byte what libx265 makes with no agent;
    /// it says it is HEVC, an IDR where one was asked and nowhere else, each
    /// in the shape hevc-wasm decodes, one slice a frame at the dial's
    /// quantizer; and libavcodec decodes every one to the desktop as it stood.
    #[test]
    fn hevc_goes_from_the_desktop_through_an_agent_to_a_decoder() {
        let (w, h) = (201usize, 151usize);
        let open = Arc::new(|| {
            Ok(Arc::new(|codec, _, coded| {
                assert_eq!(codec, Codec::Hevc, "the stream the daemon asks for");
                Ok(Box::new(Stream::open(coded)?) as Box<dyn Backend>)
            }) as Arc<serve::Streams>)
        }) as Arc<serve::Open>;
        let agent = |places| {
            let address = agent_sharing_of(places, open.clone(), Codes { hevc: true });
            remote::Agent::new(address, KEY.to_vec())
        };
        let (region, places) = shared_memory(16 << 20);
        let agents = [
            agent(None),
            agent(None).copying(),
            agent(Some(places)).sharing(region),
        ];
        let coders = agents.map(|agent| -> Box<dyn VideoCoder> {
            let coder: Coder = Encoder::Remote(agent).coder().unwrap();
            Box::new(FullChroma::new(coder, true))
        });
        let mut encoders: Vec<VideoEncoder> = std::iter::once(Box::new(AtHome) as _)
            .chain(coders)
            .map(|mut coder| VideoEncoder::new(&mut *coder, w as u16, h as u16).unwrap())
            .collect();

        // A ramp of grey, and over it two colours of about one luma on
        // alternate columns.
        let mut desktop = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let grey = (60 + x / 4 + y / 4) as u8;
                desktop.extend_from_slice(&if x.is_multiple_of(2) {
                    [grey + 60, grey, grey - 20, 0]
                } else {
                    [grey - 40, grey, grey + 40, 0]
                });
            }
        }
        let rect = |x, y, width, height| Rect {
            x,
            y,
            width,
            height,
        };
        // What changes before each frame, its red and blue changing places;
        // whether a keyframe is asked; and the dial.
        let frames = [
            (None, false, 100),
            (Some(vec![rect(31, 21, 60, 40)]), false, 100),
            (Some(vec![]), false, 40),
            (
                Some(vec![rect(0, 100, 9, 51), rect(150, 140, 51, 11)]),
                false,
                70,
            ),
            (Some(vec![]), true, 20),
            (Some(vec![rect(5, 5, 100, 3)]), false, 1),
            (Some(vec![]), false, 100),
        ];
        let (mut stream, mut desktops) = (Vec::new(), Vec::new());
        for (n, (changed, keyframe, quality)) in frames.iter().enumerate() {
            // Outside what changed, the buffer is not the desktop.
            let mut buffer = desktop.clone();
            if let Some(rects) = changed {
                buffer.fill(0xaa);
                for rect in rects {
                    for y in usize::from(rect.y)..usize::from(rect.y + rect.height) {
                        let row = (y * w + usize::from(rect.x)) * 4;
                        let row = row..row + usize::from(rect.width) * 4;
                        for pixel in desktop[row.clone()].as_chunks_mut::<4>().0 {
                            pixel.swap(0, 2);
                        }
                        buffer[row.clone()].copy_from_slice(&desktop[row]);
                    }
                }
            }
            let mut made = encoders.iter_mut().map(|encoder| {
                encoder.read(&buffer, w * 4, changed.as_deref()).unwrap();
                let mut out = Vec::new();
                assert!(encoder.encode(*keyframe, *quality, &mut out).unwrap());
                out
            });
            let home = made.next().unwrap();
            for (away, how) in made.zip(["packed", "copied", "in shared memory"]) {
                assert!(
                    home == away,
                    "frame {n}, its picture {how}: the agent's is not the one made with no agent"
                );
            }
            let (header, unit) = home.split_first_chunk::<FRAME_HEADER_LEN>().unwrap();
            assert_eq!(
                parse_frame_header(header).unwrap(),
                (VideoCodec::Hevc, unit.len())
            );
            let idr = n == 0 || *keyframe;
            assert_eq!(hevc::is_idr(unit), idr, "frame {n}");
            if idr {
                assert_eq!(hevc::shape::check(unit), Ok(()), "frame {n}");
            }
            stream.extend_from_slice(unit);
            desktops.push(desktop.clone());
        }

        let asked: Vec<i64> = frames.iter().map(|f| qp(f.2).into()).collect();
        assert_eq!(quantizers(&stream), asked, "one slice a frame, at its dial");

        let args = ["-f", "rawvideo", "-pix_fmt", "yuv444p", "pipe:1"];
        let decoded = ffmpeg("error", &args, &stream).stdout;
        assert_eq!(decoded.len(), frames.len() * 3 * w * h, "frames decoded");
        for (n, (picture, desktop)) in decoded.chunks(3 * w * h).zip(&desktops).enumerate() {
            for (component, plane) in picture.chunks(w * h).enumerate() {
                let near = psnr(desktop, component, plane);
                // What a dial's coarse end is held to, and the rest.
                let floor = if frames[n].2 < 40 { 33.0 } else { 46.0 };
                assert!(
                    near > floor,
                    "frame {n}, {}: {near:.1} dB, not over {floor}",
                    ["luma", "Cb", "Cr"][component]
                );
            }
        }
    }
}
