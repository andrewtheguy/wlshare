//! VP9 at 4:4:4 by libvpx, on the processor: the encoder of a stream a
//! client asked for in VP9, over its picture at 4:4:4 ([`Format::I444`]),
//! on the daemon's own machine, or on the encoding agent's where the daemon
//! is set to one, at the same settings either way. Profile 1, eight bits,
//! BT.601 at studio swing, said in the stream; the picture is coded at its
//! own size, 4:4:4 having no side to round up to even.
//!
//! **What a stream is.** One frame in and one out, no lag, no keyframe but
//! the first and the ones asked for, every frame at the quantizer it is
//! handed (VP9's 0 to 63) with no bitrate and nothing dropped, the quantizer
//! moving between any two frames with no keyframe: libvpx's constant quality
//! with its bounds held to the one quantizer, changed by its configuration
//! between frames.
//!
//! **The settings** are the ones the daemon's sweep left standing
//! (`docs/video-performance.md`): the realtime deadline at speed 9, its
//! fastest; screen content tuning, without which a page scrolled is sent in
//! nine times the bytes; one tile column, two costing a scroll a third more
//! bytes; the loop filter on; row multithreading on as many threads as the
//! caller gives it ([`threads`]), no adaptive quantization.
//!
//! **What did not change is not looked at.** libvpx is handed the whole
//! picture, and the 16×16 blocks worth its look (its active map): those
//! written into since the last frame ([`Planes::still`]), and those last
//! coded coarser than this frame asks, so a frame at a finer quantizer
//! refines what stands still. The rest it copies from the frame before
//! without a search or a transform. The blocks are widened, in each row of
//! 64×64 superblocks, to everything from the first to the last: handed only
//! the blocks that changed, a window dragged over a still desktop is sent in
//! two thirds more bytes, its unchanged blocks forced to copies that break
//! up its motion. A frame with no block worth a look is no frame. A
//! keyframe looks at everything, as does a frame that refines
//! ([`Planes::refine`]).
//!
//! Tested with the daemon's coder of it (`src/vp9.rs`), against
//! libavcodec's own VP9 decoder, which shares nothing with libvpx, and
//! through an agent, held byte for byte to libvpx without one.

use std::ffi::{CStr, c_int, c_uint, c_ulong};
use std::ptr;

use wlshare_vpx_sys as v;

use crate::h264::{Backend, Format, Planes, encoder_threads};

/// The most threads a stream's encoder gets, of those libx264 would
/// ([`encoder_threads`]): rows of the picture at a time. Two, since on a
/// machine of three processors or fewer it is one, a frame taking half again
/// as long, and the rest of the machine keeps its two; a third costs a
/// quarter more of the processor for no time off a frame.
const THREADS: usize = 2;

/// How many threads a stream's libvpx gets on this machine.
pub fn threads() -> usize {
    encoder_threads().min(THREADS)
}

/// libvpx's speed, its fastest at the realtime deadline.
const SPEED: c_int = 9;

/// The quantizer an encoder is opened at, before its first frame asks for
/// its own.
const OPENED_AT: u8 = 16;

/// The quantizer's control, as an error names it.
const QUANTIZER: &str = "its constant quality level";

/// The side of the blocks the encoder is told of, and how many of them a
/// superblock, 64 pixels, is across: [`Planes::still`]'s blocks.
const BLOCK: usize = 16;
const SPAN: usize = 4;

/// One libvpx encoder over a stream's picture.
pub struct Stream {
    /// Boxed, so that what libvpx keeps of it stays where it was opened.
    context: Box<v::vpx_codec_ctx_t>,
    config: v::vpx_codec_enc_cfg_t,
    size: (usize, usize),
    /// The quantizer the encoder is set to.
    set: u8,
    pts: i64,
    /// How many blocks across the picture is.
    cols: usize,
    /// The quantizer each block was last coded at.
    coded: Vec<u8>,
    /// The blocks the next frame is to look at, written for each.
    active: Vec<u8>,
}

// SAFETY: the encoder is this value's alone, used from one thread at a time,
// its stream's; its own threads are its business.
unsafe impl Send for Stream {}

impl Stream {
    /// An encoder over a `width`×`height` picture, on at most `threads`
    /// threads.
    pub fn open((width, height): (usize, usize), threads: usize) -> anyhow::Result<Self> {
        anyhow::ensure!(
            width > 0
                && height > 0
                && width <= usize::from(u16::MAX)
                && height <= usize::from(u16::MAX),
            "a {width}x{height} picture is none VP9 codes"
        );
        let (cols, rows) = (width.div_ceil(BLOCK), height.div_ceil(BLOCK));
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
            config.g_w = width as c_uint;
            config.g_h = height as c_uint;
            config.g_timebase.num = 1;
            config.g_timebase.den = 30;
            config.g_threads = threads.max(1) as c_uint;
            // A frame is on the wire the moment it is coded.
            config.g_lag_in_frames = 0;
            // Every frame at the one quantizer its bounds are held to.
            config.rc_end_usage = v::vpx_rc_mode::VPX_Q;
            config.rc_min_quantizer = c_uint::from(OPENED_AT);
            config.rc_max_quantizer = c_uint::from(OPENED_AT);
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
                size: (width, height),
                set: OPENED_AT,
                pts: 0,
                cols,
                coded: vec![u8::MAX; cols * rows],
                active: vec![0; cols * rows],
            };
            use v::vp8e_enc_control_id as id;
            for (what, control, value) in [
                ("its speed", id::VP8E_SET_CPUUSED, SPEED),
                (QUANTIZER, id::VP8E_SET_CQ_LEVEL, c_int::from(OPENED_AT)),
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

    /// Write [`Self::active`] for a frame of `planes` at quantizer `q`: in
    /// each row of superblocks, every block from the first worth a look to
    /// the last. Whether any is.
    fn look(&mut self, planes: &Planes, q: u8) -> bool {
        let rows = self.coded.len() / self.cols;
        let mut any = false;
        for band in (0..rows).step_by(SPAN) {
            let end = (band + SPAN).min(rows);
            let (mut first, mut last) = (self.cols, 0);
            for row in band..end {
                for col in 0..self.cols {
                    let block = row * self.cols + col;
                    if planes.still[block] == 0 || self.coded[block] > q {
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

    /// Move the encoder to quantizer `q`, where it is at another.
    fn quantize(&mut self, q: u8) -> anyhow::Result<()> {
        if q == self.set {
            return Ok(());
        }
        self.config.rc_min_quantizer = c_uint::from(q);
        self.config.rc_max_quantizer = c_uint::from(q);
        // SAFETY: the encoder is open, and the configuration is the one it
        // was opened with but for the quantizer.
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
        Ok(())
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
        let (w, h) = self.size;
        anyhow::ensure!(
            planes.format == Format::I444 && planes.coded == self.size,
            "planes of a {}x{} picture in {:?} were handed to a VP9 stream of a {w}x{h} one at 4:4:4",
            planes.coded.0,
            planes.coded.1,
            planes.format
        );
        anyhow::ensure!(quantizer <= 63, "{quantizer} is no VP9 quantizer");
        // The stream's first frame is a keyframe whatever is asked, and a
        // keyframe predicts from nothing, so nothing of it is a copy.
        let whole = keyframe || self.pts == 0 || planes.refine;
        if !whole && !self.look(planes, quantizer) {
            return Ok(false);
        }
        self.quantize(quantizer)?;
        let rows = self.coded.len() / self.cols;
        let stride = planes.stride;
        let [y, u, v] = <[&mut [u8]; 3]>::try_from(planes.split_mut())
            .map_err(|_| anyhow::anyhow!("planes at 4:4:4 that are not three"))?;
        anyhow::ensure!(
            stride >= w
                && [&*y, &*u, &*v]
                    .iter()
                    .all(|plane| plane.len() >= (h - 1) * stride + w),
            "planes {stride} apart do not hold a {w}x{h} picture"
        );
        // SAFETY: the map is a flag for each of the picture's blocks, read
        // within the call; no map at all has every block looked at. The
        // picture's three planes are the planes', each holding `h` rows
        // `stride` apart of `w` samples, which is all libvpx reads of them:
        // it is handed the image within the call and keeps nothing of it.
        // The packet it returns is its own until its next call, read within
        // the size it says.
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
            // An image of the format and the size over the stream's planes,
            // where they lie: written out as `vpx_img_wrap` would, which
            // takes one buffer and works the chroma planes out as offsets
            // into it, past the end of a luma plane allocated apart.
            let mut picture: v::vpx_image_t = std::mem::zeroed();
            picture.fmt = v::vpx_img_fmt::VPX_IMG_FMT_I444;
            picture.bit_depth = 8;
            (picture.w, picture.h) = (w as c_uint, h as c_uint);
            (picture.d_w, picture.d_h) = (w as c_uint, h as c_uint);
            (picture.x_chroma_shift, picture.y_chroma_shift) = (0, 0);
            picture.bps = 24;
            for (n, plane) in [y, u, v].into_iter().enumerate() {
                picture.planes[n] = plane.as_mut_ptr();
                picture.stride[n] = stride as c_int;
            }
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
                *coded = quantizer;
            }
        }
        Ok(true)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A stream takes its own picture at 4:4:4 and no other, and a frame
    /// with nothing changed and nothing coarser than it asks is none; one
    /// asked finer, or to refine, is one.
    #[test]
    fn a_stream_codes_what_is_worth_a_look_of_its_own_picture() {
        let mut stream = Stream::open((33, 17), 1).unwrap();
        let mut out = Vec::new();
        for wrong in [
            Planes::new(Format::Nv12, 33, 17),
            Planes::new(Format::I444, 34, 17),
        ] {
            let mut wrong = wrong;
            assert!(stream.frame(&mut wrong, false, 20, &mut out).is_err());
        }
        let mut planes = stream.planes(33, 17);
        assert!(stream.frame(&mut planes, false, 64, &mut out).is_err());
        assert!(stream.frame(&mut planes, false, 40, &mut out).unwrap());
        assert_eq!(out[0] >> 3, 0b10100, "a frame of profile 1");
        planes.coded_frame();
        out.clear();
        assert!(!stream.frame(&mut planes, false, 40, &mut out).unwrap());
        assert!(out.is_empty());
        assert!(stream.frame(&mut planes, false, 20, &mut out).unwrap());
        planes.coded_frame();
        assert!(!stream.frame(&mut planes, false, 20, &mut out).unwrap());
        planes.refine = true;
        assert!(stream.frame(&mut planes, false, 20, &mut out).unwrap());
        planes.coded_frame();
        planes.touch((32, 16), (33, 17));
        assert!(stream.frame(&mut planes, false, 20, &mut out).unwrap());
        assert!(Stream::open((0, 10), 1).is_err());
    }
}
