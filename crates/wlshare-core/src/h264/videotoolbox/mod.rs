//! A Mac's hardware H.264 encoder through VideoToolbox: the encoding agent's
//! on macOS, for a daemon that prefers the hardware, as VA-API's is on
//! Linux. The daemon itself never runs here.
//!
//! **Every frame at the quantizer it is handed.** VideoToolbox's rate
//! control is turned off for a session by a base quantizer on every frame
//! (`kVTEncodeFrameOptionKey_BaseFrameQP`), which is the
//! frame's: the macroblocks' may still be moved about it inside the frame,
//! which VideoToolbox does not let be turned off. An encoder that does not
//! say it takes one (`SupportsBaseFrameQP`) is no encoder for wlshare's
//! dial, and [`find`] passes it over, every stream then libx264's.
//!
//! **One frame in and one out.** The session is opened in low-latency mode
//! (`EnableLowLatencyRateControl`), the one mode whose encoder takes a base
//! quantizer: no frame reordered or looked ahead of, every frame after the
//! first IDR a P frame until another is asked for. Each frame is waited for
//! before [`Backend::frame`] returns.
//!
//! **The stream as the others are.** High profile and CABAC, as VA-API's
//! (the hardware's processor is not the host's, so nothing is given up for
//! it), its picture NV12 at studio swing and its colour said as BT.601's,
//! as libx264's and VA-API's are; an IDR led by its sequence and picture
//! parameter sets, in Annex B, where VideoToolbox gives length-prefixed NAL
//! units and keeps the parameter sets beside them. Nothing of
//! [`Planes::still`] is used: VideoToolbox takes no word on which
//! macroblocks stood still, and finds them itself.
//!
//! Each frame's picture is copied into a buffer of the session's own pool,
//! which the hardware reads from: the planes' rows are wlshare's stride,
//! not the buffer's.

mod sys;

use std::ffi::c_void;
use std::ptr;
use std::sync::{Arc, Mutex, PoisonError};

use log::info;

use super::{Backend, FPS, Format, Planes};
use sys::*;

/// The hardware encoder, as [`find`] found it working: what its streams are
/// opened on.
#[derive(Clone, Debug)]
pub struct Hardware(());

/// VideoToolbox's hardware H.264 encoder, where it takes a quantizer on
/// every frame ([`moves_its_quantizer`]), or `None`, why logged. Tried a
/// few times, since the agent looks only as it starts, and a frame dropped
/// once is not to leave every stream libx264's until it is restarted.
pub fn find() -> Option<Hardware> {
    let hardware = Hardware(());
    let mut why = None;
    for _ in 0..FIND_TRIES {
        match moves_its_quantizer(&hardware) {
            Ok(()) => {
                info!("hardware H.264: VideoToolbox");
                return Some(hardware);
            }
            Err(e) => why = Some(e),
        }
    }
    info!(
        "no hardware H.264 encoder: VideoToolbox opens none that takes a quantizer on every frame: {:#}",
        why.expect("tried")
    );
    None
}

/// How many times [`find`] tries the encoder before taking it for none.
const FIND_TRIES: usize = 3;

/// Whether `hardware` codes a stream whose quantizer moves frame by frame,
/// by what its frames weigh: three frames of noise on a small picture, an
/// IDR and two P frames, the first of those at a fine quantizer and the
/// second at a coarse one, which is to be under half the first's bytes. As
/// VA-API's encoder is tried ([`super::x264`]'s needs no trying).
pub fn moves_its_quantizer(hardware: &Hardware) -> anyhow::Result<()> {
    const SIDE: u16 = 96;
    let mut stream = Stream::open(hardware, (SIDE.into(), SIDE.into()))?;
    let mut planes = Planes::new(Format::Nv12, SIDE, SIDE);
    let mut state = 0x9E37_79B9u32;
    let mut sizes = Vec::new();
    for (n, (qp, nal)) in [(28, 5), (16, 1), (40, 1)].into_iter().enumerate() {
        // New noise each frame, so no frame is free.
        for sample in planes.y.iter_mut().chain(&mut planes.uv) {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            *sample = state as u8;
        }
        let mut unit = Vec::new();
        anyhow::ensure!(
            stream.frame(&mut planes, false, qp, &mut unit)?,
            "the encoder made no frame {n}"
        );
        anyhow::ensure!(
            super::nal_types(&unit).contains(&nal),
            "frame {n} is not the kind asked"
        );
        sizes.push(unit.len());
    }
    anyhow::ensure!(
        sizes[2] * 2 < sizes[1],
        "a P frame at QP 40 weighs {} bytes and one at QP 16 {}: the quantizer does not move",
        sizes[2],
        sizes[1]
    );
    Ok(())
}

/// Whether this machine is said to have an encoder that works, by
/// `WLSHARE_REQUIRE_VIDEOTOOLBOX` set in the environment. The tests of the
/// hardware pass with a word on a Mac [`find`] finds no encoder on, as a
/// virtual machine's may be; with it set they fail there, saying why, so
/// that on a Mac with an encoder one that stopped working is not passed over
/// as one never there.
pub fn required() -> bool {
    std::env::var_os("WLSHARE_REQUIRE_VIDEOTOOLBOX").is_some_and(|set| !set.is_empty())
}

/// A CoreFoundation object this holds a reference to, released with it.
struct Owned(CFTypeRef);

impl Owned {
    /// An object a `Create` function returned, which is none where it
    /// returned null.
    fn new(object: CFTypeRef, what: &str) -> anyhow::Result<Self> {
        anyhow::ensure!(!object.is_null(), "CoreFoundation made no {what}");
        Ok(Self(object))
    }

    fn number(value: i32) -> anyhow::Result<Self> {
        // SAFETY: an `i32` read as the `SInt32` it is said to be.
        Self::new(
            unsafe {
                CFNumberCreate(
                    kCFAllocatorDefault,
                    kCFNumberSInt32Type,
                    (&raw const value).cast(),
                )
            },
            "number",
        )
    }

    fn dictionary() -> anyhow::Result<Self> {
        // SAFETY: a mutable dictionary that retains its keys and values as
        // CoreFoundation's types.
        Self::new(
            unsafe {
                CFDictionaryCreateMutable(
                    kCFAllocatorDefault,
                    0,
                    &raw const kCFTypeDictionaryKeyCallBacks,
                    &raw const kCFTypeDictionaryValueCallBacks,
                )
            },
            "dictionary",
        )
    }

    /// `value` set at `key` in this, a mutable dictionary, which retains
    /// both.
    fn set(&self, key: CFStringRef, value: CFTypeRef) {
        // SAFETY: this is a mutable dictionary ([`Self::dictionary`]), and
        // the key and value are CoreFoundation objects.
        unsafe { CFDictionarySetValue(self.0.cast_mut(), key, value) }
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the one reference this holds, released once.
        unsafe { CFRelease(self.0) }
    }
}

/// A status of VideoToolbox's or CoreVideo's, as an error where it is one.
fn ok(status: i32, what: &str) -> anyhow::Result<()> {
    anyhow::ensure!(status == noErr, "VideoToolbox: {what} ({status})");
    Ok(())
}

/// How many times a frame is coded before it fails, where VideoToolbox
/// makes none of it, or a P frame of one that is to be an IDR.
const TRIES: usize = 3;

/// What the session's output callback was handed for the frame waited on.
#[derive(Default)]
struct Slot {
    /// The access unit, in Annex B.
    unit: Vec<u8>,
    /// Whether a frame was made.
    made: bool,
    /// Why the frame failed, where it did.
    failed: Option<String>,
}

/// One VideoToolbox hardware session over a stream's coded picture.
pub struct Stream {
    session: VTCompressionSessionRef,
    /// Where the session's buffers come from, the session's own.
    pool: CVPixelBufferPoolRef,
    size: (usize, usize),
    pts: i64,
    /// The next frame is an IDR whatever it is asked as, until one is made:
    /// a frame failed, so the client's decoder may hold a picture the
    /// encoder's references are not; or an IDR asked for was not made.
    idr_owed: bool,
    /// What the output callback writes into, through a pointer of the
    /// `Arc`'s, which this keeps alive until the session is invalidated.
    slot: Arc<Mutex<Slot>>,
}

// SAFETY: the session is this value's alone, used from one thread at a time,
// the stream's; its callback writes only into the slot, behind its mutex.
unsafe impl Send for Stream {}

impl Stream {
    /// A hardware session over a `width`×`height` picture, both even, on the
    /// encoder [`find`] found.
    pub fn open(_: &Hardware, (width, height): (usize, usize)) -> anyhow::Result<Self> {
        anyhow::ensure!(
            width > 0 && height > 0 && width % 2 == 0 && height % 2 == 0,
            "VideoToolbox codes no {width}x{height} picture at 4:2:0"
        );
        let (w, h) = (i32::try_from(width)?, i32::try_from(height)?);
        let slot = Arc::new(Mutex::new(Slot::default()));
        // SAFETY: every object handed VideoToolbox is a CoreFoundation one
        // of the kind its key says, held for the calls; the session it makes
        // is checked and owned by the value returned, and calls `output` with
        // the slot, which that value owns too and frees after it.
        unsafe {
            let specification = Owned::dictionary()?;
            specification.set(
                kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder,
                kCFBooleanTrue,
            );
            specification.set(
                kVTVideoEncoderSpecification_EnableLowLatencyRateControl,
                kCFBooleanTrue,
            );
            let source = Owned::dictionary()?;
            let format = Owned::number(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange as i32)?;
            let (width_number, height_number) = (Owned::number(w)?, Owned::number(h)?);
            let surface = Owned::dictionary()?;
            source.set(kCVPixelBufferPixelFormatTypeKey, format.0);
            source.set(kCVPixelBufferWidthKey, width_number.0);
            source.set(kCVPixelBufferHeightKey, height_number.0);
            source.set(kCVPixelBufferIOSurfacePropertiesKey, surface.0);
            let mut session = ptr::null_mut();
            ok(
                VTCompressionSessionCreate(
                    kCFAllocatorDefault,
                    w,
                    h,
                    kCMVideoCodecType_H264,
                    specification.0,
                    source.0,
                    kCFAllocatorDefault,
                    Some(output),
                    Arc::as_ptr(&slot).cast_mut().cast(),
                    &mut session,
                ),
                "opening a hardware H.264 session",
            )?;
            anyhow::ensure!(!session.is_null(), "VideoToolbox opened no session");
            // Owned from here, so that a property refused closes it.
            let mut stream = Self {
                session,
                pool: ptr::null_mut(),
                size: (width, height),
                pts: 0,
                idr_owed: false,
                slot,
            };
            stream.set(
                kVTCompressionPropertyKey_RealTime,
                kCFBooleanTrue,
                "real time",
            )?;
            stream.set(
                kVTCompressionPropertyKey_AllowFrameReordering,
                kCFBooleanFalse,
                "no frame reordered",
            )?;
            stream.set(
                kVTCompressionPropertyKey_ProfileLevel,
                kVTProfileLevel_H264_High_AutoLevel,
                "High profile",
            )?;
            stream.set(
                kVTCompressionPropertyKey_H264EntropyMode,
                kVTH264EntropyMode_CABAC,
                "CABAC",
            )?;
            let fps = Owned::number(FPS as i32)?;
            stream.set(
                kVTCompressionPropertyKey_ExpectedFrameRate,
                fps.0,
                "the frame rate",
            )?;
            for (key, value, what) in colour() {
                stream.set(key, value, what)?;
            }
            let mut supports: CFTypeRef = ptr::null();
            let asked = VTSessionCopyProperty(
                stream.session,
                kVTCompressionPropertyKey_SupportsBaseFrameQP,
                kCFAllocatorDefault,
                (&raw mut supports).cast(),
            );
            let supports = (asked == noErr && !supports.is_null())
                .then(|| Owned(supports))
                .is_some_and(|supports| CFBooleanGetValue(supports.0) != 0);
            anyhow::ensure!(
                supports,
                "the encoder takes no quantizer on every frame (SupportsBaseFrameQP: {asked})"
            );
            ok(
                VTCompressionSessionPrepareToEncodeFrames(stream.session),
                "preparing the session",
            )?;
            stream.pool = VTCompressionSessionGetPixelBufferPool(stream.session);
            anyhow::ensure!(
                !stream.pool.is_null(),
                "VideoToolbox gave the session no buffers"
            );
            // A session opens at sizes its encoder refuses on the first frame
            // (past 4096x2160 on an M2 Max), so one frame is coded now and
            // thrown away, the size refused here rather than mid-session; the
            // first frame asked for is an IDR all the same. A frame not made
            // proves nothing: it is coded again, a few times, and then the
            // size is refused as one that fails.
            let blank = Planes::new(Format::Nv12, u16::try_from(width)?, u16::try_from(height)?);
            let refused = |why: String| {
                anyhow::anyhow!(
                    "VideoToolbox's hardware encoder codes no {width}x{height} picture: {why}"
                )
            };
            let mut made = false;
            for _ in 0..TRIES {
                made = stream
                    .code(&blank, true, 26, &mut Vec::new())
                    .map_err(|e| refused(format!("{e:#}")))?;
                if made {
                    break;
                }
            }
            if !made {
                return Err(refused(format!(
                    "it made no frame of it {TRIES} times running"
                )));
            }
            stream.idr_owed = true;
            Ok(stream)
        }
    }

    /// One of the session's properties set.
    fn set(&mut self, key: CFStringRef, value: CFTypeRef, what: &str) -> anyhow::Result<()> {
        // SAFETY: a property of the session's, the value of the kind its key
        // says.
        ok(
            unsafe { VTSessionSetProperty(self.session, key, value) },
            &format!("setting {what}"),
        )
    }

    /// The frame, coded into `out` where one is made, which is left as it
    /// was where the frame fails.
    fn code(
        &mut self,
        planes: &Planes,
        keyframe: bool,
        qp: u8,
        out: &mut Vec<u8>,
    ) -> anyhow::Result<bool> {
        let (width, height) = self.size;
        anyhow::ensure!(
            planes.format == Format::Nv12 && planes.coded == self.size,
            "a {:?} {}x{} picture for an encoder of NV12 at {width}x{height}",
            planes.format,
            planes.coded.0,
            planes.coded.1
        );
        let stride = planes.stride;
        // Where the last row of each plane ends, which is to be inside it.
        let reach = |rows: usize, plane: usize| {
            stride
                .checked_mul(rows - 1)
                .and_then(|at| at.checked_add(width))
                .is_some_and(|end| stride >= width && end <= plane)
        };
        anyhow::ensure!(
            reach(height, planes.y.len()) && reach(height / 2, planes.uv.len()),
            "planes of {} and {} bytes at a stride of {stride} do not hold a {width}x{height} picture",
            planes.y.len(),
            planes.uv.len()
        );
        // SAFETY: the buffer is the session pool's, locked while its planes
        // are written and within the rows and widths it says it has; the
        // frame's options are CoreFoundation objects of the kinds their keys
        // say; the slot is read and written under its mutex.
        unsafe {
            let mut buffer = ptr::null_mut();
            ok(
                CVPixelBufferPoolCreatePixelBuffer(kCFAllocatorDefault, self.pool, &mut buffer),
                "taking a buffer from the session's pool",
            )?;
            let buffer = Owned::new(buffer.cast_const(), "buffer")?;
            let pixels = buffer.0.cast_mut();
            ok(
                CVPixelBufferLockBaseAddress(pixels, 0),
                "locking a buffer to write it",
            )?;
            for (plane, (samples, rows)) in [(&planes.y, height), (&planes.uv, height / 2)]
                .into_iter()
                .enumerate()
            {
                let base = CVPixelBufferGetBaseAddressOfPlane(pixels, plane).cast::<u8>();
                let pitch = CVPixelBufferGetBytesPerRowOfPlane(pixels, plane);
                if base.is_null()
                    || pitch < width
                    || CVPixelBufferGetHeightOfPlane(pixels, plane) < rows
                {
                    CVPixelBufferUnlockBaseAddress(pixels, 0);
                    anyhow::bail!("the session's buffer has no room for the picture");
                }
                for row in 0..rows {
                    ptr::copy_nonoverlapping(
                        samples.as_ptr().add(row * stride),
                        base.add(row * pitch),
                        width,
                    );
                }
            }
            CVPixelBufferUnlockBaseAddress(pixels, 0);
            // The buffer's colour, the session's, so that nothing is
            // converted on the way in.
            for (key, (_, value, _)) in [
                kCVImageBufferColorPrimariesKey,
                kCVImageBufferTransferFunctionKey,
                kCVImageBufferYCbCrMatrixKey,
            ]
            .into_iter()
            .zip(colour())
            {
                CVBufferSetAttachment(pixels, key, value, kCVAttachmentMode_ShouldPropagate);
            }

            let options = Owned::dictionary()?;
            let quantizer = Owned::number(qp.into())?;
            options.set(kVTEncodeFrameOptionKey_BaseFrameQP, quantizer.0);
            options.set(
                kVTEncodeFrameOptionKey_ForceKeyFrame,
                if keyframe {
                    kCFBooleanTrue
                } else {
                    kCFBooleanFalse
                },
            );
            *self.slot.lock().unwrap_or_else(PoisonError::into_inner) = Slot::default();
            let at = |value| CMTime {
                value,
                timescale: FPS as i32,
                flags: kCMTimeFlags_Valid,
                epoch: 0,
            };
            let mut flags = 0;
            ok(
                VTCompressionSessionEncodeFrame(
                    self.session,
                    pixels,
                    at(self.pts),
                    at(1),
                    options.0,
                    ptr::null_mut(),
                    &mut flags,
                ),
                "coding a frame",
            )?;
            self.pts += 1;
            // Every frame handed it, out: an invalid time is all of them.
            let all = CMTime {
                value: 0,
                timescale: 0,
                flags: 0,
                epoch: 0,
            };
            ok(
                VTCompressionSessionCompleteFrames(self.session, all),
                "waiting for the frame",
            )?;
            let slot =
                std::mem::take(&mut *self.slot.lock().unwrap_or_else(PoisonError::into_inner));
            if let Some(why) = slot.failed {
                anyhow::bail!("VideoToolbox: {why}");
            }
            if !slot.made {
                return Ok(false);
            }
            out.extend_from_slice(&slot.unit);
            Ok(true)
        }
    }
}

/// The session's colour, BT.601's at studio swing, as libx264 and VA-API
/// say theirs: a key, its value, and what it is for an error.
fn colour() -> [(CFStringRef, CFTypeRef, &'static str); 3] {
    // SAFETY: the SDK's constants, read.
    unsafe {
        [
            (
                kVTCompressionPropertyKey_ColorPrimaries,
                kCVImageBufferColorPrimaries_SMPTE_C,
                "the colour primaries",
            ),
            (
                kVTCompressionPropertyKey_TransferFunction,
                kCVImageBufferTransferFunction_ITU_R_709_2,
                "the transfer function",
            ),
            (
                kVTCompressionPropertyKey_YCbCrMatrix,
                kCVImageBufferYCbCrMatrix_ITU_R_601_4,
                "the matrix",
            ),
        ]
    }
}

impl Backend for Stream {
    fn frame(
        &mut self,
        planes: &mut Planes,
        keyframe: bool,
        qp: u8,
        out: &mut Vec<u8>,
    ) -> anyhow::Result<bool> {
        // An IDR owed is owed until one is made, whether it was asked for
        // this frame or not: a frame failed or not made leaves it owed, and
        // so does a P frame made where VideoToolbox declined to force one,
        // which is not sent, the client not to be handed a frame it may have
        // no reference for. A frame not made, or a declined IDR, is coded
        // again at once, a few times, and then fails: the daemon sends no
        // frame again until the desktop changes, so a frame not made would
        // leave a still one showing what it was before, where a failure is
        // said.
        let mut idr_owed = self.idr_owed;
        let made = retried(&mut idr_owed, keyframe, out, |keyframe, out| {
            self.code(planes, keyframe, qp, out)
        });
        self.idr_owed = idr_owed;
        made
    }
}

/// A frame coded by `code` into `out` ([`Backend::frame`]), an IDR where
/// `keyframe` or `idr_owed` says, coded again where none is made or an IDR
/// is not, [`TRIES`] times at most. `idr_owed` is left owed where the frame
/// fails, and cleared where an IDR is made.
fn retried(
    idr_owed: &mut bool,
    keyframe: bool,
    out: &mut Vec<u8>,
    mut code: impl FnMut(bool, &mut Vec<u8>) -> anyhow::Result<bool>,
) -> anyhow::Result<bool> {
    let keyframe = keyframe || *idr_owed;
    let start = out.len();
    for _ in 0..TRIES {
        match code(keyframe, out) {
            Err(e) => {
                *idr_owed = true;
                return Err(e);
            }
            Ok(true) if !keyframe => return Ok(true),
            Ok(true) if super::nal_types(&out[start..]).contains(&5) => {
                *idr_owed = false;
                return Ok(true);
            }
            Ok(_) => out.truncate(start),
        }
    }
    *idr_owed = true;
    anyhow::bail!(
        "VideoToolbox made no {} {TRIES} times running",
        if keyframe { "IDR" } else { "frame" }
    )
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: the session is this value's, made and not yet released;
        // once invalidated it calls back no more, so the slot is freed after
        // it.
        unsafe {
            VTCompressionSessionInvalidate(self.session);
            CFRelease(self.session.cast_const());
        }
    }
}

/// The session's output callback: the frame, or why there is none, into the
/// slot `refcon` is.
unsafe extern "C" fn output(
    refcon: *mut c_void,
    _frame: *mut c_void,
    status: OSStatus,
    flags: VTEncodeInfoFlags,
    sample: CMSampleBufferRef,
) {
    // SAFETY: the refcon is the stream's slot, which outlives its session.
    let slot = unsafe { &*refcon.cast_const().cast::<Mutex<Slot>>() };
    let mut slot = slot.lock().unwrap_or_else(PoisonError::into_inner);
    if status != noErr {
        slot.failed = Some(format!("the encoder failed a frame ({status})"));
        return;
    }
    if flags & kVTEncodeInfo_FrameDropped != 0 || sample.is_null() {
        return;
    }
    let mut unit = Vec::new();
    // SAFETY: a sample buffer VideoToolbox handed this callback, read for
    // its length.
    match unsafe { annex_b(sample, &mut unit) } {
        Ok(()) => {
            slot.unit = unit;
            slot.made = true;
        }
        Err(why) => slot.failed = Some(why),
    }
}

/// The access unit in `sample`, in Annex B, appended to `out`: its NAL
/// units each after a start code in place of its length, an IDR's led by
/// the parameter sets VideoToolbox keeps in the format description.
///
/// # Safety
///
/// `sample` is a sample buffer of H.264 VideoToolbox made.
unsafe fn annex_b(sample: CMSampleBufferRef, out: &mut Vec<u8>) -> Result<(), String> {
    const START: [u8; 4] = [0, 0, 0, 1];
    // SAFETY: the buffer's own description, attachments and data, read
    // within the lengths they say.
    unsafe {
        let attachments = CMSampleBufferGetSampleAttachmentsArray(sample, 0);
        let keyframe = attachments.is_null() || CFArrayGetCount(attachments) == 0 || {
            let first = CFArrayGetValueAtIndex(attachments, 0);
            let not_sync = CFDictionaryGetValue(first, kCMSampleAttachmentKey_NotSync);
            not_sync.is_null() || CFBooleanGetValue(not_sync) == 0
        };
        let description = CMSampleBufferGetFormatDescription(sample);
        if description.is_null() {
            return Err("a frame with no format description".into());
        }
        let (mut count, mut length_size) = (0, 0);
        let read = CMVideoFormatDescriptionGetH264ParameterSetAtIndex(
            description,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            &mut count,
            &mut length_size,
        );
        if read != noErr || !(1..=4).contains(&length_size) {
            return Err(format!(
                "a frame whose parameter sets cannot be read ({read}, lengths of {length_size} bytes)"
            ));
        }
        if keyframe {
            for index in 0..count {
                let (mut set, mut size) = (ptr::null(), 0);
                let read = CMVideoFormatDescriptionGetH264ParameterSetAtIndex(
                    description,
                    index,
                    &mut set,
                    &mut size,
                    ptr::null_mut(),
                    ptr::null_mut(),
                );
                if read != noErr || set.is_null() {
                    return Err(format!("parameter set {index} cannot be read ({read})"));
                }
                out.extend_from_slice(&START);
                out.extend_from_slice(std::slice::from_raw_parts(set, size));
            }
        }
        let data = CMSampleBufferGetDataBuffer(sample);
        if data.is_null() {
            return Err("a frame with no data".into());
        }
        let mut units = vec![0; CMBlockBufferGetDataLength(data)];
        let read = CMBlockBufferCopyDataBytes(data, 0, units.len(), units.as_mut_ptr().cast());
        if read != noErr {
            return Err(format!("the frame's data cannot be read ({read})"));
        }
        let length_size = length_size as usize;
        let mut at = 0;
        while at < units.len() {
            let Some(head) = units.get(at..at + length_size) else {
                return Err("a NAL unit's length cut short".into());
            };
            let length = head.iter().fold(0usize, |n, &b| n << 8 | usize::from(b));
            at += length_size;
            let Some(unit) = units.get(at..at + length) else {
                return Err(format!("a NAL unit of {length} bytes past the frame's end"));
            };
            out.extend_from_slice(&START);
            out.extend_from_slice(unit);
            at += length;
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::process::Command;

    /// The frames [`retried`] codes by a coder that makes, call by call,
    /// what `made` says (nothing, or a NAL unit of the type), with
    /// `idr_owed` as it starts: the keyframe asked of each call, and what
    /// each frame came to.
    fn retried_by(
        idr_owed: &mut bool,
        frames: &[bool],
        made: &[Option<u8>],
    ) -> (Vec<bool>, Vec<Result<bool, String>>) {
        let (mut asked, mut results, mut calls) = (Vec::new(), Vec::new(), made.iter());
        for &keyframe in frames {
            let mut out = Vec::new();
            let result = retried(idr_owed, keyframe, &mut out, |keyframe, out| {
                asked.push(keyframe);
                Ok(match calls.next().expect("a call past the script") {
                    None => false,
                    Some(nal) => {
                        out.extend_from_slice(&[0, 0, 0, 1, *nal, 0x80]);
                        true
                    }
                })
            });
            results.push(result.map_err(|e| format!("{e:#}")));
        }
        (asked, results)
    }

    /// A P frame made on its retry owes no IDR: the next frame is a P frame.
    #[test]
    fn a_p_frame_made_on_its_retry_leaves_no_idr_owed() {
        let mut idr_owed = false;
        let (asked, results) =
            retried_by(&mut idr_owed, &[false, false], &[None, Some(1), Some(1)]);
        assert_eq!(asked, [false, false, false]);
        assert_eq!(results, [Ok(true), Ok(true)]);
        assert!(!idr_owed);
    }

    /// A frame made nothing of [`TRIES`] times fails, and owes an IDR,
    /// which a P frame made in its place does not pay and the next retry
    /// does.
    #[test]
    fn a_frame_never_made_fails_and_owes_an_idr_until_one_is_made() {
        let mut idr_owed = false;
        let mut made = vec![None; TRIES];
        made.extend([Some(1), Some(5), Some(1)]);
        let (asked, results) = retried_by(&mut idr_owed, &[false, false, false], &made);
        assert!(asked[..TRIES].iter().all(|&k| !k));
        assert_eq!(asked[TRIES..], [true, true, false]);
        assert_eq!(
            results[0],
            Err(format!("VideoToolbox made no frame {TRIES} times running"))
        );
        assert_eq!(results[1..], [Ok(true), Ok(true)]);
        assert!(!idr_owed);
    }

    /// The encoder these tests run on: `None`, with a word, on a Mac with
    /// none that works, which `unexercised` says the cost of; and a failure
    /// there instead where the machine is said to have one ([`required`]),
    /// with why.
    fn encoder(unexercised: &str) -> Option<Hardware> {
        let hardware = Hardware(());
        match moves_its_quantizer(&hardware) {
            Ok(()) => Some(hardware),
            Err(why) => {
                assert!(
                    !required(),
                    "WLSHARE_REQUIRE_VIDEOTOOLBOX is set, and no VideoToolbox H.264 encoder works on this Mac: {why:#}"
                );
                eprintln!("no VideoToolbox H.264 encoder on this Mac ({why:#}); {unexercised}");
                None
            }
        }
    }

    /// `ffmpeg` run as `command` says, its output; `None` where there is no
    /// `ffmpeg` on the path, and a failure where it cannot be run for
    /// another reason.
    fn ffmpeg(command: &mut Command) -> Option<std::process::Output> {
        match command.output() {
            Ok(output) => Some(output),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => panic!("running ffmpeg: {e}"),
        }
    }

    /// The picture of frame `t`: a ramp across luma that moves right each
    /// frame, and smooth colour differences, which a coarse quantizer keeps
    /// well.
    pub(crate) fn draw(planes: &mut Planes, t: usize) {
        let (w, h) = planes.coded;
        let stride = planes.stride;
        for y in 0..h {
            for x in 0..w {
                planes.y[y * stride + x] = (16 + (x + 4 * t) * 219 / (w + 64)) as u8;
            }
        }
        for y in 0..h / 2 {
            for x in 0..w / 2 {
                planes.uv[y * stride + 2 * x] = (96 + y * 64 / (h / 2)) as u8;
                planes.uv[y * stride + 2 * x + 1] = (100 + (x + t) * 50 / (w / 2 + 16)) as u8;
            }
        }
    }

    /// Peak signal to noise, in decibels, of `got` against `want`.
    pub(crate) fn psnr(want: &[u8], got: &[u8]) -> f64 {
        let error: f64 = want
            .iter()
            .zip(got)
            .map(|(&a, &b)| (f64::from(a) - f64::from(b)).powi(2))
            .sum::<f64>()
            / want.len() as f64;
        if error == 0.0 {
            f64::INFINITY
        } else {
            10.0 * (255.0f64.powi(2) / error).log10()
        }
    }

    /// A picture's coded samples as a decoder writes NV12: luma's rows, then
    /// the chroma plane's, each the picture's width.
    pub(crate) fn picture(planes: &Planes) -> Vec<u8> {
        let (w, h) = planes.coded;
        let mut picture = Vec::new();
        for y in 0..h {
            picture.extend_from_slice(&planes.y[y * planes.stride..][..w]);
        }
        for y in 0..h / 2 {
            picture.extend_from_slice(&planes.uv[y * planes.stride..][..w]);
        }
        picture
    }

    /// An Annex B stream read back by libavcodec's software decoder,
    /// through the `ffmpeg` on the path, into NV12 frames end to end,
    /// written through `file`; `None` where there is no `ffmpeg`.
    pub(crate) fn decode(file: &Scratch, stream: &[u8]) -> Option<Vec<u8>> {
        std::fs::write(&file.0, stream).unwrap();
        let decoded = ffmpeg(
            Command::new("ffmpeg")
                .args(["-v", "error", "-f", "h264", "-i"])
                .arg(&file.0)
                .args(["-f", "rawvideo", "-pix_fmt", "nv12", "pipe:1"]),
        )?;
        assert!(
            decoded.status.success(),
            "{}",
            String::from_utf8_lossy(&decoded.stderr)
        );
        Some(decoded.stdout)
    }

    /// Frames decoded ([`decode`]) are `pictures`, one for one, each plane
    /// over `floor` decibels.
    pub(crate) fn held_to(decoded: &[u8], pictures: &[Vec<u8>], floor: f64) {
        let frame = pictures[0].len();
        assert_eq!(decoded.len(), frame * pictures.len(), "frames decoded");
        let luma = frame * 2 / 3;
        for (t, (got, want)) in decoded.chunks(frame).zip(pictures).enumerate() {
            let (y, uv) = (
                psnr(&want[..luma], &got[..luma]),
                psnr(&want[luma..], &got[luma..]),
            );
            assert!(
                y > floor && uv > floor,
                "frame {t}: {y:.1} dB luma, {uv:.1} dB chroma"
            );
        }
    }

    /// A file of its own for each test, removed with it.
    pub(crate) struct Scratch(std::path::PathBuf);

    impl Scratch {
        pub(crate) fn new(name: &str) -> Self {
            Self(std::env::temp_dir().join(format!(
                "wlshare-videotoolbox-{}-{name}.h264",
                std::process::id()
            )))
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    /// A stream read back by libavcodec's software decoder, through the
    /// `ffmpeg` on the path, is the pictures it was handed, frame for frame,
    /// an IDR where one was asked and nowhere else; and ffprobe reads its
    /// headers as High profile, BT.601 at studio swing, nothing reordered.
    /// Passes with a word where this Mac has no encoder, or no `ffmpeg`.
    #[test]
    fn a_stream_decodes_to_the_pictures_it_was_handed() {
        let Some(hardware) = encoder("its stream is not decoded") else {
            return;
        };
        let (w, h) = (322u16, 182u16);
        let mut stream = Stream::open(&hardware, (w.into(), h.into())).unwrap();
        let mut planes = Planes::new(Format::Nv12, w, h);
        let (mut stream_bytes, mut pictures) = (Vec::new(), Vec::new());
        const FRAMES: usize = 12;
        for t in 0..FRAMES {
            draw(&mut planes, t);
            let keyframe = t == 7;
            let mut unit = Vec::new();
            assert!(stream.frame(&mut planes, keyframe, 20, &mut unit).unwrap());
            let types = crate::h264::nal_types(&unit);
            assert_eq!(
                types.contains(&5),
                t == 0 || keyframe,
                "frame {t}: {types:?}"
            );
            assert_eq!(
                types.contains(&7) && types.contains(&8),
                t == 0 || keyframe,
                "frame {t}: {types:?}"
            );
            stream_bytes.extend_from_slice(&unit);
            pictures.push(picture(&planes));
        }
        let file = Scratch::new("decoded");
        let Some(decoded) = decode(&file, &stream_bytes) else {
            eprintln!("no ffmpeg on the path; the stream is not decoded");
            return;
        };
        held_to(&decoded, &pictures, 38.0);

        let probed = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-f",
                "h264",
                "-show_entries",
                "stream=profile,color_range,color_space,color_primaries,color_transfer,has_b_frames",
                "-of",
                "default=nw=1",
            ])
            .arg(&file.0)
            .output()
            .expect("ffprobe beside ffmpeg");
        let said = String::from_utf8_lossy(&probed.stdout);
        for line in [
            "color_range=tv",
            "color_space=smpte170m",
            "color_primaries=smpte170m",
            "color_transfer=bt709",
            "has_b_frames=0",
        ] {
            assert!(said.lines().any(|l| l == line), "{line}, in:\n{said}");
        }
        assert!(
            said.lines()
                .any(|l| l.starts_with("profile=") && l.contains("High")),
            "High profile, in:\n{said}"
        );
    }

    /// Every slice of every frame is at the quantizer the frame was handed,
    /// as ffmpeg's `trace_headers` reads the picture parameter set's initial
    /// quantizer and each slice's difference from it. Passes with a word
    /// where this Mac has no encoder, or no `ffmpeg`.
    #[test]
    fn every_slice_is_at_the_quantizer_handed() {
        let Some(hardware) = encoder("its quantizers are not read back") else {
            return;
        };
        let (w, h) = (640u16, 360u16);
        let mut stream = Stream::open(&hardware, (w.into(), h.into())).unwrap();
        let mut planes = Planes::new(Format::Nv12, w, h);
        let quantizers = [18u8, 35, 26, 40, 12, 51, 22];
        let mut bytes = Vec::new();
        for (t, &qp) in quantizers.iter().enumerate() {
            draw(&mut planes, t);
            assert!(stream.frame(&mut planes, t == 4, qp, &mut bytes).unwrap());
        }
        let file = Scratch::new("quantizers");
        std::fs::write(&file.0, &bytes).unwrap();
        let Some(run) = ffmpeg(
            Command::new("ffmpeg")
                .args(["-hide_banner", "-loglevel", "trace", "-f", "h264", "-i"])
                .arg(&file.0)
                .args(["-c", "copy", "-bsf:v", "trace_headers", "-f", "null", "-"]),
        ) else {
            eprintln!("no ffmpeg on the path; the quantizers are not read back");
            return;
        };
        let trace = String::from_utf8_lossy(&run.stderr);
        assert!(run.status.success(), "ffmpeg failed:\n{trace}");
        // Each slice's quantizer in turn, from the picture parameter set
        // traced last before it, and the frame it is of, counted by the
        // slices that start at the first macroblock.
        let (mut init, mut frame, mut seen) = (None, None::<usize>, Vec::new());
        for line in trace.lines().filter(|l| l.starts_with("[trace_headers")) {
            let value = || -> i64 { line.rsplit('=').next().unwrap().trim().parse().unwrap() };
            // `[trace_headers @ 0x…] <bit> <field> <bits> = <value>`.
            let field = line.split_whitespace().nth(4).unwrap_or_default();
            match field {
                "pic_init_qp_minus26" => init = Some(26 + value()),
                "first_mb_in_slice" if value() == 0 => {
                    frame = Some(frame.map_or(0, |n| n + 1));
                }
                "slice_qp_delta" => {
                    let n = frame.expect("a slice before its first");
                    seen.push((n, init.expect("a slice before its parameters") + value()));
                }
                _ => {}
            }
        }
        assert!(!seen.is_empty(), "no slices in ffmpeg's trace:\n{trace}");
        let frames: std::collections::BTreeSet<_> = seen.iter().map(|&(n, _)| n).collect();
        assert_eq!(frames.len(), quantizers.len(), "{seen:?}");
        for (n, qp) in seen {
            assert_eq!(qp, i64::from(quantizers[n]), "frame {n}'s slices: {trace}");
        }
    }

    /// Planes that are not the stream's picture, or do not hold the rows
    /// they say, fail the frame with nothing coded or kept; and the frame
    /// after a failed one is an IDR whatever it is asked as. Passes with a
    /// word where this Mac has no encoder.
    #[test]
    fn planes_of_another_picture_fail_the_frame_and_the_next_is_an_idr() {
        let Some(hardware) = encoder("its stream is not exercised") else {
            return;
        };
        assert!(Stream::open(&hardware, (96, 0)).is_err());
        assert!(Stream::open(&hardware, (95, 64)).is_err());
        let mut stream = Stream::open(&hardware, (96, 64)).unwrap();
        let mut planes = Planes::new(Format::Nv12, 96, 64);
        let mut frame = |planes: &mut Planes, keyframe| {
            let mut unit = vec![0xAA];
            let made = stream.frame(planes, keyframe, 28, &mut unit);
            if made.is_err() {
                assert_eq!(unit, [0xAA], "nothing of a failed frame is kept");
            }
            made.map(|made| {
                assert!(made, "a frame of the stream's picture is made");
                crate::h264::nal_types(&unit).contains(&5)
            })
        };
        assert!(
            frame(&mut planes, false).unwrap(),
            "the first frame is an IDR"
        );
        assert!(
            !frame(&mut planes, false).unwrap(),
            "and the next a P frame"
        );

        let mut narrow = Planes::new(Format::Nv12, 96, 64);
        narrow.stride = 32;
        let mut short = Planes::new(Format::Nv12, 96, 64);
        short.uv = short.uv[..short.stride * 8].to_vec().into();
        // Rows so far apart that where the last is wraps round.
        let mut apart = Planes::new(Format::Nv12, 96, 64);
        apart.stride = usize::MAX / 31 + 2;
        for (mut wrong, keyframe) in [
            (Planes::new(Format::Nv12, 64, 64), true),
            (Planes::new(Format::Nv12, 96, 128), false),
            (Planes::new(Format::I444, 96, 64), false),
            (narrow, false),
            (short, false),
            (apart, false),
        ] {
            assert!(frame(&mut wrong, keyframe).is_err());
            assert!(
                frame(&mut planes, false).unwrap(),
                "the frame after a failed one is an IDR"
            );
            assert!(
                !frame(&mut planes, false).unwrap(),
                "and the next a P frame"
            );
        }
        // An IDR asked for after a failed frame is the one owed, and the
        // frame after it a P frame.
        assert!(frame(&mut Planes::new(Format::Nv12, 64, 64), false).is_err());
        assert!(frame(&mut planes, true).unwrap(), "the IDR asked for");
        assert!(
            !frame(&mut planes, false).unwrap(),
            "and nothing owed after it"
        );
    }

    /// Several streams at once, each a thread's, as an agent's are for the
    /// daemon it codes for: every frame of every one is made, an IDR first
    /// and P frames after it. Passes with a word where this Mac has no
    /// encoder.
    #[test]
    fn streams_are_each_a_threads() {
        let Some(hardware) = encoder("its streams are not run together") else {
            return;
        };
        let threads: Vec<_> = (0..3u16)
            .map(|n| {
                let hardware = hardware.clone();
                std::thread::spawn(move || {
                    let (w, h) = (96 + 32 * n, 64 + 16 * n);
                    let mut stream = Stream::open(&hardware, (w.into(), h.into())).unwrap();
                    let mut planes = Planes::new(Format::Nv12, w, h);
                    for t in 0..20 {
                        draw(&mut planes, t);
                        let mut unit = Vec::new();
                        assert!(stream.frame(&mut planes, false, 28, &mut unit).unwrap());
                        assert_eq!(
                            crate::h264::nal_types(&unit).contains(&5),
                            t == 0,
                            "stream {n}, frame {t}"
                        );
                    }
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
    }
}
