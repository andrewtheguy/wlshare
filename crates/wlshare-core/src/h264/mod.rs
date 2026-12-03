//! H.264 encoders: a machine's hardware encoder through VA-API, and libx264
//! on its processor ([`x264`]). For the wlshare daemon on that machine, and,
//! experimentally, for a daemon on another that delegates its encoding to
//! an agent there (`wlshare-enc-agent`).
//!
//! **The hardware encoder** ([`vaapi`]) is the GPU's through libva itself,
//! its bindings written out by hand (`libva`) and the stream's headers this
//! module's own (`syntax`): every frame at the quantizer it is handed, one
//! frame in and one out. It takes a picture as [`Planes`], NV12, and is one
//! [`Backend`] of the daemon's streams, libx264 being the other.
//!
//! **The agent** ([`crate::agent`]) is for a daemon that delegates its
//! encoding to another machine: one with a GPU it lacks, or processors to
//! spare. The daemon's end is a [`Backend`] too: it sends the agent what
//! changed of the picture and is sent the access unit back, over TCP behind
//! a pre-shared key. The agent's end keeps a copy of the picture and, over
//! it, the encoder the daemon would have had, or, in memory the two share,
//! reads the picture where the daemon wrote it.

#[cfg(target_os = "linux")]
mod libva;
#[cfg(target_os = "linux")]
mod syntax;
#[cfg(target_os = "linux")]
pub mod vaapi;
#[cfg(target_os = "macos")]
pub mod videotoolbox;
pub mod x264;

/// The frame rate a stream's level is figured at: twice wlshare's default
/// `max_fps`, so a daemon set up to 60 still keeps to the level it names.
pub const FPS: u32 = 60;

/// How many threads libx264 gets: the machine less two cores, at most
/// `MAX_ENCODER_THREADS`. An encode is a burst of milliseconds a frame that
/// the person at the other end is waiting on, and the encoder splits it
/// across its threads as slices; the two cores kept back are, on the
/// daemon's machine, for the compositor and the session, which are what
/// make the next frame, and on an encoding agent's for what else it runs.
pub fn encoder_threads() -> usize {
    std::thread::available_parallelism()
        .map_or(1, |n| n.get().saturating_sub(2))
        .clamp(1, MAX_ENCODER_THREADS)
}

/// The most threads libx264 takes, whatever the machine: about one a
/// megapixel, eight for 4K's 8.3, the largest desktop this is tuned for.
const MAX_ENCODER_THREADS: usize = 8;

/// What an encoder does with a picture: code it, at `quantizer`, its codec's
/// own, as a keyframe (H.264's IDR) where `keyframe` says so, and append the
/// access unit to `out`. Whether it made a frame. The planes are the ones it made ([`Self::planes`]), its to read
/// and not to change, but for two things, after a frame that failed, which
/// is a stream's last: an encoder whose frame failed with their buffers
/// still in the kernel's hands (the agent's stream, sending zero-copy)
/// keeps those buffers and leaves the planes copies of them, sample for
/// sample; and one whose planes are memory the agent reads (its stream in
/// shared memory) leaves them planes of the daemon's own, black, since the
/// agent may read that memory still and a stream that failed codes nothing
/// more.
pub trait Backend: Send {
    /// The planes a `width`×`height` picture is read into for this encoder,
    /// made once, before its first frame: the daemon's own
    /// ([`Planes::new`]), NV12 unless the encoder codes 4:4:4 and says so;
    /// or, where the encoder reads its pictures from memory it shares with
    /// the daemon, planes over that memory, so that the desktop is
    /// converted straight to where it is read.
    fn planes(&mut self, width: u16, height: u16) -> Planes {
        Planes::new(Format::Nv12, width, height)
    }

    fn frame(
        &mut self,
        planes: &mut Planes,
        keyframe: bool,
        quantizer: u8,
        out: &mut Vec<u8>,
    ) -> anyhow::Result<bool>;
}

/// How a picture's chroma is sampled and laid out: what its codec takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// 4:2:0, for H.264: a chroma plane of U and V by turns, half the
    /// picture's width in pairs and half its height, the picture coded at
    /// even sides.
    Nv12,
    /// 4:4:4, for HEVC at 4:4:4: a U plane and a V plane each the
    /// picture's size, the picture coded at its own.
    I444,
}

/// A stream's picture as its encoder takes it ([`Format`]), BT.601 at studio
/// swing, and what is known of where it changed.
pub struct Planes {
    pub format: Format,
    /// The size coded: the picture's own at 4:4:4, rounded up to even sides
    /// at 4:2:0.
    pub coded: (usize, usize),
    /// Of every plane: a multiple of 64, which leaves an odd picture's coded
    /// one its extra column at 4:2:0.
    pub stride: usize,
    /// The coded picture's rows, and at 4:2:0 one to spare, so the bottom
    /// row pair's planes are a whole stride past its left edge.
    pub y: Plane,
    /// At 4:2:0 the one chroma plane, with a row to spare as luma's; at
    /// 4:4:4 the U plane and then the V plane, each the coded picture's rows.
    pub uv: Plane,
    /// How many macroblocks the coded picture is across.
    pub across: usize,
    /// For each macroblock of the coded picture, row by row, how many frames
    /// have been coded since its samples were last written: none for one
    /// that changed since the last frame. Any other is in the planes sample
    /// for sample as that frame had it, which an encoder told so need not
    /// find out, and an agent need not be sent.
    pub still: Vec<u8>,
    /// The next frame is to look at every macroblock again, however long it
    /// has stood.
    pub refine: bool,
}

impl Planes {
    /// The size a `width`×`height` picture is coded at in `format`: what an
    /// encoder is opened over, which can be before the planes are made room
    /// for.
    pub fn coded_size(format: Format, width: u16, height: u16) -> (usize, usize) {
        let (w, h) = (usize::from(width), usize::from(height));
        match format {
            Format::Nv12 => (w.next_multiple_of(2), h.next_multiple_of(2)),
            Format::I444 => (w, h),
        }
    }

    /// How a `width`×`height` picture's planes are laid out in `format`: the
    /// stride, and the bytes of the luma plane and of the chroma, both
    /// planes of it at 4:4:4.
    pub fn layout(format: Format, width: u16, height: u16) -> (usize, usize, usize) {
        let (w, h) = (usize::from(width), usize::from(height));
        let stride = w.next_multiple_of(64);
        match format {
            Format::Nv12 => (
                stride,
                stride * (h.next_multiple_of(2) + 1),
                stride * (h.div_ceil(2) + 1),
            ),
            Format::I444 => (stride, stride * h, 2 * stride * h),
        }
    }

    /// Planes for a `width`×`height` picture in `format`, black, every
    /// macroblock new.
    pub fn new(format: Format, width: u16, height: u16) -> Self {
        let (_, y, uv) = Self::layout(format, width, height);
        Self::over(
            format,
            width,
            height,
            vec![16; y].into(),
            vec![128; uv].into(),
        )
    }

    /// Planes for a `width`×`height` picture in `format` over samples that
    /// are already somewhere, [`Self::layout`]'s bytes of each, every
    /// macroblock new.
    pub fn over(format: Format, width: u16, height: u16, y: Plane, uv: Plane) -> Self {
        let (stride, y_bytes, uv_bytes) = Self::layout(format, width, height);
        assert!(
            y.len() == y_bytes && uv.len() == uv_bytes,
            "planes of {} and {} bytes for a {width}x{height} picture, which has {y_bytes} and {uv_bytes}",
            y.len(),
            uv.len()
        );
        let coded = Self::coded_size(format, width, height);
        let across = coded.0.div_ceil(16);
        Self {
            format,
            coded,
            stride,
            y,
            uv,
            across,
            still: vec![0; across * coded.1.div_ceil(16)],
            refine: false,
        }
    }

    /// Planes as black as [`Self::new`]'s, of the daemon's own, in place of
    /// these, which are left to whoever else holds their samples.
    pub fn black(&self) -> (Plane, Plane) {
        let (width, height) = (self.coded.0 as u16, self.coded.1 as u16);
        let (_, y, uv) = Self::layout(self.format, width, height);
        (vec![16; y].into(), vec![128; uv].into())
    }

    /// Each plane's samples, luma first: at 4:2:0 luma and the chroma plane
    /// of U and V by turns, at 4:4:4 luma, U and V. Every one is
    /// [`Self::stride`] a row.
    pub fn split(&self) -> Vec<&[u8]> {
        match self.format {
            Format::Nv12 => vec![&self.y, &self.uv],
            Format::I444 => {
                let (u, v) = self.uv.split_at(self.uv.len() / 2);
                vec![&self.y, u, v]
            }
        }
    }

    /// [`Self::split`], to be written.
    pub fn split_mut(&mut self) -> Vec<&mut [u8]> {
        match self.format {
            Format::Nv12 => vec![&mut self.y, &mut self.uv],
            Format::I444 => {
                let half = self.uv.len() / 2;
                let (u, v) = self.uv.split_at_mut(half);
                vec![&mut self.y, u, v]
            }
        }
    }

    /// A frame was made of the planes: one more has coded every macroblock
    /// as it stands, and a refinement asked for is done.
    pub fn coded_frame(&mut self) {
        for frames in &mut self.still {
            *frames = frames.saturating_add(1);
        }
        self.refine = false;
    }

    /// The samples from `(left, top)` to short of `(right, bottom)` of the
    /// coded picture were written: their macroblocks have changed.
    pub fn touch(&mut self, (left, top): (usize, usize), (right, bottom): (usize, usize)) {
        for row in top / 16..=(bottom - 1) / 16 {
            self.still[row * self.across + left / 16..=row * self.across + (right - 1) / 16]
                .fill(0);
        }
    }
}

/// A plane's samples: its own, or where they lie in memory another machine
/// writes them into, a picture of the encoding agent's shared memory
/// ([`crate::agent::shared`]), which the agent's encoder reads from there.
pub struct Plane(Samples);

enum Samples {
    Own(Vec<u8>),
    Shared(crate::agent::shared::View),
}

impl Plane {
    /// The samples' buffer, where they are the plane's own: none where they
    /// lie in shared memory, which the daemon writes and never reads.
    pub fn into_vec(self) -> Option<Vec<u8>> {
        match self.0 {
            Samples::Own(samples) => Some(samples),
            Samples::Shared(_) => None,
        }
    }
}

impl From<Vec<u8>> for Plane {
    fn from(samples: Vec<u8>) -> Self {
        Self(Samples::Own(samples))
    }
}

impl From<crate::agent::shared::View> for Plane {
    fn from(view: crate::agent::shared::View) -> Self {
        Self(Samples::Shared(view))
    }
}

impl std::ops::Deref for Plane {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match &self.0 {
            Samples::Own(samples) => samples,
            Samples::Shared(view) => view,
        }
    }
}

impl std::ops::DerefMut for Plane {
    fn deref_mut(&mut self) -> &mut [u8] {
        match &mut self.0 {
            Samples::Own(samples) => samples,
            Samples::Shared(view) => view,
        }
    }
}

/// A copy is a plane's own, whatever the samples it was made from.
impl Clone for Plane {
    fn clone(&self) -> Self {
        self.to_vec().into()
    }
}

impl PartialEq for Plane {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl std::fmt::Debug for Plane {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let whose = match self.0 {
            Samples::Own(_) => "own",
            Samples::Shared(_) => "shared",
        };
        write!(f, "Plane({} bytes, {whose})", self.len())
    }
}

impl<'a> IntoIterator for &'a Plane {
    type Item = &'a u8;
    type IntoIter = std::slice::Iter<'a, u8>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a> IntoIterator for &'a mut Plane {
    type Item = &'a mut u8;
    type IntoIter = std::slice::IterMut<'a, u8>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

/// The most bytes an access unit of a `width`×`height` picture in `format`
/// is taken to be: the size of the buffer the hardware codes a frame into
/// ([`vaapi::Stream`]), and so the most a daemon takes of one from an agent.
/// Raw 4:2:0 is 384 bytes a macroblock and raw 4:4:4 768; the rest is
/// headroom for the headers and a coarse estimate.
pub fn most_coded(format: Format, (width, height): (usize, usize)) -> usize {
    let block = match format {
        Format::Nv12 => 400,
        Format::I444 => 800,
    };
    width.div_ceil(16) * height.div_ceil(16) * block + 64 * 1024
}

/// The NAL unit types of an Annex B access unit, in order.
pub fn nal_types(unit: &[u8]) -> Vec<u8> {
    let mut types = Vec::new();
    let mut at = 0;
    while at + 3 <= unit.len() {
        if unit[at] == 0 && unit[at + 1] == 0 && unit[at + 2] == 1 {
            if let Some(&header) = unit.get(at + 3) {
                types.push(header & 0x1f);
            }
            at += 3;
        } else {
            at += 1;
        }
    }
    types
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nal_types_are_read_off_annex_b_start_codes() {
        assert_eq!(
            nal_types(&[
                0, 0, 0, 1, 0x67, 0xAA, 0, 0, 1, 0x68, 0, 0, 0, 1, 0x65, 0x88
            ]),
            [7, 8, 5]
        );
        assert!(nal_types(&[1, 2, 3]).is_empty());
    }
}
