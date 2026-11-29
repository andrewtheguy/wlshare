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
//! ([`VideoStream`]), so [`crate::rfb::video::VideoEncoder`] frames and
//! settles it as it does H.264's: read, then encode, every frame at the
//! quantizer its dial asks ([`quantizer`]) with no bitrate and nothing
//! dropped, the quantizer moving between any two frames with no keyframe,
//! which is what lets the walk ([`crate::walk`]) follow a link on a running
//! stream. libvpx's constant quality with its bounds held to the one
//! quantizer, changed by its configuration between frames. One frame in and
//! one out, no lag, no keyframe but the first and the ones asked for, BT.601
//! at studio swing, said in the stream. The picture is the desktop's own
//! size: 4:4:4 has no side to round up to even.
//!
//! **The settings** are the ones the sweep left standing: the realtime
//! deadline at speed 9, its fastest, which every finer speed pays a fifth to
//! twice the processor time to leave; screen content tuning, without which a
//! page scrolled is sent in nine times the bytes; one tile column, two
//! costing a scroll a third more bytes; the loop filter on; row
//! multithreading on at most [`THREADS`] threads, a third costing a quarter
//! more of the processor for no time off a frame. They are of the threads
//! libx264 would get ([`encoder_threads`]), the machine's less two, so on a
//! machine of three processors or fewer it is one thread, a frame taking half
//! again as long, and the desktop it shares keeps its two.
//!
//! **What did not change is not looked at.** libvpx is handed the whole
//! picture, and the 16×16 blocks worth its look (its active map): those a
//! read wrote into since the last frame, and those last coded coarser than
//! this frame asks, so a frame at a finer quantizer refines what stands
//! still. The rest it copies from the frame before without a search or a
//! transform. The blocks are widened, in each row of 64×64 blocks, to
//! everything from the first to the last: handed only the blocks that
//! changed, a window dragged over a still desktop is sent in two thirds more
//! bytes, its unchanged blocks forced to copies that break up its motion. A
//! frame with no block worth a look is no frame. A keyframe looks at
//! everything, as does a frame that refines ([`VideoStream::refine`]).
//!
//! Tested against libavcodec's own VP9 decoder ([`crate::decode`]), which
//! shares nothing with libvpx.

use std::ffi::{CStr, c_int, c_uint, c_ulong};
use std::ptr;

use wlshare_vpx_sys as v;

use crate::h264::{encoder_threads, qp};
use crate::rfb::{CoderError, Rect, VideoCoder, VideoStream};

/// libvpx's speed, its fastest at the realtime deadline.
const SPEED: c_int = 9;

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

/// The quantizer's control, as an error names it.
const QUANTIZER: &str = "its constant quality level";

/// The side of the blocks the encoder is told of, and how many of them a
/// superblock, 64 pixels, is across.
const BLOCK: usize = 16;
const SPAN: usize = 4;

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

/// The coder of VP9 streams: libvpx, which any machine has.
pub struct Coder;

impl VideoCoder for Coder {
    fn open(&mut self, width: u16, height: u16) -> Result<Box<dyn VideoStream>, CoderError> {
        Ok(Box::new(
            Stream::open(width, height).map_err(|e| format!("{e:#}"))?,
        ))
    }
}

/// One libvpx encoder over a stream's picture, and the picture: three planes
/// of its size, converted from the framebuffer where it changed.
pub struct Stream {
    /// Boxed, so that what libvpx keeps of it stays where it was opened.
    context: Box<v::vpx_codec_ctx_t>,
    config: v::vpx_codec_enc_cfg_t,
    size: (usize, usize),
    /// The quantizer the encoder is set to.
    set: u8,
    pts: i64,
    /// The picture's three planes, Y, U and V, each the picture's size, one
    /// after another in one buffer: what libvpx wraps as a 4:4:4 image at a
    /// stride of the width, whose planes it places so itself.
    yuv: Vec<u8>,
    /// The bottom row of a conversion, copied: `B, G, R, X`, and its planes.
    row: Vec<u8>,
    line: [Vec<u8>; 3],
    /// The planes hold a picture: one was read whole.
    filled: bool,
    /// How many blocks across the picture is.
    cols: usize,
    /// The blocks a read wrote into since the last frame, row by row.
    changed: Vec<u8>,
    /// The quantizer each block was last coded at.
    coded: Vec<u8>,
    /// The blocks the next frame is to look at, written for each.
    active: Vec<u8>,
    /// The next frame looks at every block.
    refine: bool,
}

// SAFETY: the encoder is this value's alone, used from one thread at a time,
// the session's; its own threads are its business.
unsafe impl Send for Stream {}

impl Stream {
    /// An encoder over a `width`×`height` picture.
    pub fn open(width: u16, height: u16) -> anyhow::Result<Self> {
        anyhow::ensure!(
            width > 0 && height > 0,
            "a {width}x{height} picture has no pixels"
        );
        let size = (usize::from(width), usize::from(height));
        let (cols, rows) = (size.0.div_ceil(BLOCK), size.1.div_ceil(BLOCK));
        // SAFETY: the configuration is filled whole by libvpx's own default
        // before it is read or any field set, and the encoder it opens is
        // checked and owned by the value returned, which closes it.
        unsafe {
            let codec = v::vpx_codec_vp9_cx();
            let mut config = std::mem::MaybeUninit::<v::vpx_codec_enc_cfg_t>::uninit();
            anyhow::ensure!(
                v::vpx_codec_enc_config_default(codec, config.as_mut_ptr(), 0)
                    == v::vpx_codec_err_t::VPX_CODEC_OK,
                "libvpx has no VP9 encoder"
            );
            let mut config = config.assume_init();
            // Profile 1 is eight bits at 4:4:4.
            config.g_profile = 1;
            config.g_w = c_uint::from(width);
            config.g_h = c_uint::from(height);
            config.g_timebase.num = 1;
            config.g_timebase.den = 30;
            config.g_threads = encoder_threads().min(THREADS) as c_uint;
            // A frame is on the wire the moment it is coded.
            config.g_lag_in_frames = 0;
            // Every frame at the one quantizer its bounds are held to.
            config.rc_end_usage = v::vpx_rc_mode::VPX_Q;
            config.rc_min_quantizer = c_uint::from(ANCHOR);
            config.rc_max_quantizer = c_uint::from(ANCHOR);
            // Keyframes only where asked, the stream's first among them.
            config.kf_mode = v::vpx_kf_mode::VPX_KF_DISABLED;
            let mut context: Box<v::vpx_codec_ctx_t> = Box::new(std::mem::zeroed());
            anyhow::ensure!(
                v::vpx_codec_enc_init_ver(
                    &mut *context,
                    codec,
                    &config,
                    0,
                    v::VPX_ENCODER_ABI_VERSION as c_int,
                ) == v::vpx_codec_err_t::VPX_CODEC_OK,
                "libvpx opened no VP9 encoder over a {width}x{height} picture: {}",
                error(&mut context)
            );
            let mut stream = Self {
                context,
                config,
                size,
                set: ANCHOR,
                pts: 0,
                yuv: vec![0; 3 * size.0 * size.1],
                row: Vec::new(),
                line: [Vec::new(), Vec::new(), Vec::new()],
                filled: false,
                cols,
                changed: vec![0; cols * rows],
                coded: vec![u8::MAX; cols * rows],
                active: vec![0; cols * rows],
                refine: false,
            };
            use v::vp8e_enc_control_id as id;
            for (what, control, value) in [
                ("its speed", id::VP8E_SET_CPUUSED, SPEED),
                (QUANTIZER, id::VP8E_SET_CQ_LEVEL, c_int::from(ANCHOR)),
                (
                    "screen content tuning",
                    id::VP9E_SET_TUNE_CONTENT,
                    v::vp9e_tune_content::VP9E_CONTENT_SCREEN.0 as c_int,
                ),
                ("its tile columns", id::VP9E_SET_TILE_COLUMNS, 0),
                ("row multithreading", id::VP9E_SET_ROW_MT, 1),
                // Every block at its frame's quantizer.
                ("its adaptive quantization", id::VP9E_SET_AQ_MODE, 0),
                (
                    "its colour space",
                    id::VP9E_SET_COLOR_SPACE,
                    v::vpx_color_space::VPX_CS_BT_601.0 as c_int,
                ),
                // Studio swing.
                ("its colour range", id::VP9E_SET_COLOR_RANGE, 0),
            ] {
                stream.control(what, control, value)?;
            }
            Ok(stream)
        }
    }

    /// Set one of the encoder's integer controls, `what` its name where it
    /// is refused.
    fn control(
        &mut self,
        what: &str,
        control: v::vp8e_enc_control_id,
        value: c_int,
    ) -> anyhow::Result<()> {
        // SAFETY: the encoder is open, and each control named here takes an
        // integer.
        let set = unsafe { v::vpx_codec_control_(&mut *self.context, control.0 as c_int, value) };
        anyhow::ensure!(
            set == v::vpx_codec_err_t::VPX_CODEC_OK,
            "libvpx refused {what} at {value}: {}",
            error(&mut self.context)
        );
        Ok(())
    }

    /// Read `changed` of `pixels` into the planes, or the whole picture where
    /// it is `None` or none has been read yet, and note the blocks written.
    fn read(
        &mut self,
        pixels: &[u8],
        stride: usize,
        changed: Option<&[Rect]>,
    ) -> anyhow::Result<()> {
        let (w, h) = self.size;
        anyhow::ensure!(
            stride >= w * 4 && pixels.len() >= (h - 1) * stride + w * 4,
            "a {w}x{h} picture at a stride of {stride} does not fit in {} bytes",
            pixels.len()
        );
        let whole = [Rect {
            x: 0,
            y: 0,
            width: w as u16,
            height: h as u16,
        }];
        let rects = match changed.filter(|_| self.filled) {
            Some(rects) => rects,
            None => {
                self.filled = true;
                &whole[..]
            }
        };
        for rect in rects {
            let (left, top) = (usize::from(rect.x).min(w), usize::from(rect.y).min(h));
            let right = (left + usize::from(rect.width)).min(w);
            let bottom = (top + usize::from(rect.height)).min(h);
            if left >= right || top >= bottom {
                continue;
            }
            self.convert(pixels, stride, (left, top), (right, bottom))?;
            for row in top / BLOCK..=(bottom - 1) / BLOCK {
                let at = row * self.cols;
                self.changed[at + left / BLOCK..=at + (right - 1) / BLOCK].fill(1);
            }
        }
        Ok(())
    }

    /// Convert the rectangle from `(left, top)` to `(right, bottom)` of
    /// `pixels` into the planes.
    ///
    /// The converter takes each plane's rows a whole stride long, and the
    /// last as the end of its slice; so every row but the last is converted
    /// where it lies, with slices of exactly those rows, and the last from a
    /// copy of it.
    fn convert(
        &mut self,
        pixels: &[u8],
        stride: usize,
        (left, top): (usize, usize),
        (right, bottom): (usize, usize),
    ) -> anyhow::Result<()> {
        let w = self.size.0;
        let (y, chroma) = self.yuv.split_at_mut(w * self.size.1);
        let (u, v) = chroma.split_at_mut(w * self.size.1);
        let (width, last) = (right - left, bottom - 1);
        if last > top {
            let span = top * w + left..last * w + left;
            planes(
                [&mut y[span.clone()], &mut u[span.clone()], &mut v[span]],
                w,
                &pixels[top * stride + left * 4..last * stride + left * 4],
                stride,
                (width, last - top),
            )?;
        }
        self.row.clear();
        self.row
            .extend_from_slice(&pixels[last * stride + left * 4..last * stride + right * 4]);
        for plane in &mut self.line {
            plane.resize(width, 0);
        }
        let [line_y, line_u, line_v] = &mut self.line;
        planes(
            [line_y, line_u, line_v],
            width,
            &self.row,
            width * 4,
            (width, 1),
        )?;
        let span = last * w + left..last * w + right;
        y[span.clone()].copy_from_slice(&self.line[0]);
        u[span.clone()].copy_from_slice(&self.line[1]);
        v[span].copy_from_slice(&self.line[2]);
        Ok(())
    }

    /// Write [`Self::active`] for a frame at quantizer `q`: in each row of
    /// superblocks, every block from the first worth a look to the last.
    /// Whether any is.
    fn look(&mut self, q: u8) -> bool {
        let rows = self.changed.len() / self.cols;
        let mut any = false;
        for band in (0..rows).step_by(SPAN) {
            let end = (band + SPAN).min(rows);
            let (mut first, mut last) = (self.cols, 0);
            for row in band..end {
                for col in 0..self.cols {
                    let block = row * self.cols + col;
                    if self.changed[block] != 0 || self.coded[block] > q {
                        first = first.min(col);
                        last = last.max(col);
                    }
                }
            }
            self.active[band * self.cols..end * self.cols].fill(0);
            if first < self.cols {
                any = true;
                let (from, to) = (first / SPAN * SPAN, (last | (SPAN - 1)).min(self.cols - 1));
                for row in band..end {
                    self.active[row * self.cols + from..=row * self.cols + to].fill(1);
                }
            }
        }
        any
    }

    /// One frame of the picture as last read, at the dial `quality`.
    fn frame(&mut self, keyframe: bool, quality: u8, out: &mut Vec<u8>) -> anyhow::Result<bool> {
        anyhow::ensure!(
            self.filled,
            "a stream was asked for a frame before any picture was read into it"
        );
        let q = quantizer(quality);
        // The stream's first frame is a keyframe whatever is asked, and a
        // keyframe predicts from nothing, so nothing of it is a copy.
        let whole = keyframe || self.pts == 0 || std::mem::take(&mut self.refine);
        if !whole && !self.look(q) {
            return Ok(false);
        }
        if q != self.set {
            self.config.rc_min_quantizer = c_uint::from(q);
            self.config.rc_max_quantizer = c_uint::from(q);
            // SAFETY: the encoder is open, and the configuration is the one
            // it was opened with but for the quantizer.
            let set = unsafe { v::vpx_codec_enc_config_set(&mut *self.context, &self.config) };
            anyhow::ensure!(
                set == v::vpx_codec_err_t::VPX_CODEC_OK,
                "libvpx refused quantizer {q}: {}",
                error(&mut self.context)
            );
            self.control(
                QUANTIZER,
                v::vp8e_enc_control_id::VP8E_SET_CQ_LEVEL,
                c_int::from(q),
            )?;
            self.set = q;
        }
        let (w, h) = self.size;
        let rows = self.changed.len() / self.cols;
        // SAFETY: the map is a flag for each of the picture's blocks, read
        // within the call; no map at all has every block looked at. The
        // picture wraps the one buffer of the three planes, which is the
        // whole of what libvpx lays a 4:4:4 image of this size out over at a
        // stride of its width, so every plane it points at is inside it; the
        // buffer outlives the encode, and libvpx reads it and does not keep
        // it. The packet it returns is its own until its next call, read
        // within the size it says.
        unsafe {
            let mut map = v::vpx_active_map_t {
                active_map: if whole {
                    ptr::null_mut()
                } else {
                    self.active.as_mut_ptr()
                },
                rows: rows as c_uint,
                cols: self.cols as c_uint,
            };
            anyhow::ensure!(
                v::vpx_codec_control_(
                    &mut *self.context,
                    v::vp8e_enc_control_id::VP8E_SET_ACTIVEMAP.0 as c_int,
                    &mut map as *mut v::vpx_active_map_t,
                ) == v::vpx_codec_err_t::VPX_CODEC_OK,
                "libvpx refused its map of {}x{rows} blocks: {}",
                self.cols,
                error(&mut self.context)
            );
            let mut picture: v::vpx_image_t = std::mem::zeroed();
            let wrapped = v::vpx_img_wrap(
                &mut picture,
                v::vpx_img_fmt::VPX_IMG_FMT_I444,
                w as c_uint,
                h as c_uint,
                1,
                self.yuv.as_mut_ptr(),
            );
            anyhow::ensure!(
                !wrapped.is_null() && picture.stride[..3] == [w as c_int; 3],
                "libvpx did not wrap a {w}x{h} picture at 4:4:4 as three planes at a stride of its width"
            );
            let flags = if keyframe { v::VPX_EFLAG_FORCE_KF } else { 0 };
            let coded = v::vpx_codec_encode(
                &mut *self.context,
                &picture,
                self.pts,
                1,
                flags as v::vpx_enc_frame_flags_t,
                c_ulong::from(v::VPX_DL_REALTIME),
            );
            anyhow::ensure!(
                coded == v::vpx_codec_err_t::VPX_CODEC_OK,
                "libvpx failed to code a frame: {}",
                error(&mut self.context)
            );
            self.pts += 1;
            let before = out.len();
            let mut iter: v::vpx_codec_iter_t = ptr::null();
            loop {
                let packet = v::vpx_codec_get_cx_data(&mut *self.context, &mut iter);
                if packet.is_null() {
                    break;
                }
                if (*packet).kind == v::vpx_codec_cx_pkt_kind::VPX_CODEC_CX_FRAME_PKT {
                    let frame = (*packet).data.frame;
                    out.extend_from_slice(std::slice::from_raw_parts(
                        frame.buf as *const u8,
                        frame.sz,
                    ));
                }
            }
            anyhow::ensure!(out.len() > before, "libvpx made no frame of a picture");
        }
        for (block, coded) in self.coded.iter_mut().enumerate() {
            if whole || self.active[block] != 0 {
                *coded = q;
            }
        }
        self.changed.fill(0);
        Ok(true)
    }
}

impl VideoStream for Stream {
    fn read_bgrx(
        &mut self,
        pixels: &[u8],
        stride: usize,
        changed: Option<&[Rect]>,
    ) -> Result<(), CoderError> {
        self.read(pixels, stride, changed)
            .map_err(|e| format!("{e:#}").into())
    }

    fn refine(&mut self) {
        self.refine = true;
    }

    fn encode(
        &mut self,
        keyframe: bool,
        quality: u8,
        out: &mut Vec<u8>,
    ) -> Result<bool, CoderError> {
        self.frame(keyframe, quality, out)
            .map_err(|e| format!("{e:#}").into())
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: the encoder is this value's, opened and not yet closed.
        unsafe {
            v::vpx_codec_destroy(&mut *self.context);
        }
    }
}

/// What libvpx says went wrong with `context`'s last call.
fn error(context: &mut v::vpx_codec_ctx_t) -> String {
    // SAFETY: libvpx's own strings, NUL-terminated and never null for the
    // first, null or one of its own for the second.
    unsafe {
        let mut text = CStr::from_ptr(v::vpx_codec_error(context))
            .to_string_lossy()
            .into_owned();
        let detail = v::vpx_codec_error_detail(context);
        if !detail.is_null() {
            text.push_str(": ");
            text.push_str(&CStr::from_ptr(detail).to_string_lossy());
        }
        text
    }
}

/// Convert `height` rows of `width` pixels, `B, G, R, X` rows `rgba_stride`
/// apart, into the three planes of a 4:4:4 picture `stride` apart: BT.601 at
/// studio swing. Each slice is exactly its rows.
fn planes(
    [y, u, v]: [&mut [u8]; 3],
    stride: usize,
    rgba: &[u8],
    rgba_stride: usize,
    (width, height): (usize, usize),
) -> anyhow::Result<()> {
    use yuv::{BufferStoreMut, YuvConversionMode, YuvPlanarImageMut, YuvRange, YuvStandardMatrix};
    let mut image = YuvPlanarImageMut {
        y_plane: BufferStoreMut::Borrowed(y),
        y_stride: stride as u32,
        u_plane: BufferStoreMut::Borrowed(u),
        u_stride: stride as u32,
        v_plane: BufferStoreMut::Borrowed(v),
        v_stride: stride as u32,
        width: width as u32,
        height: height as u32,
    };
    yuv::bgra_to_yuv444(
        &mut image,
        rgba,
        rgba_stride as u32,
        YuvRange::Limited,
        YuvStandardMatrix::Bt601,
        YuvConversionMode::Professional,
    )
    .map_err(|e| anyhow::anyhow!("converting a {width}x{height} rectangle to 4:4:4: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::Decoder;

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
        let mut stream = Coder.open(W as u16, H as u16).unwrap();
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
        let mut stream = Coder.open(W as u16, H as u16).unwrap();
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
        let mut stream = Coder.open(W as u16, H as u16).unwrap();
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
        let mut stream = Coder.open(W as u16, H as u16).unwrap();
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

    #[test]
    fn a_frame_before_any_picture_is_an_error() {
        let mut stream = Coder.open(W as u16, H as u16).unwrap();
        assert!(stream.encode(false, 90, &mut Vec::new()).is_err());
        assert!(Stream::open(0, 10).is_err());
    }
}
