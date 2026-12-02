//! The pictures of a daemon and its agent in memory both map, where the
//! agent is on the host of the daemon's virtual machine, or in a container
//! beside it: the agent reads a picture from where the daemon wrote it, and
//! the link carries the rest ([`crate::agent::link`]). Experimental.
//!
//! **The memory** is a file at each end, the same pages: in the guest, the
//! BAR of QEMU's `ivshmem-plain` device as sysfs gives it to map
//! (`/sys/bus/pci/devices/<address>/resource2_wc`, write-combined, since the
//! daemon only writes it), and on the host, or in a container it is bound
//! into, the file the device is backed by. Each end is told its file, and
//! maps all of it ([`Region`]); two ends that map different memory are told
//! so as the stream opens, by a mark the daemon writes and the agent looks
//! for.
//!
//! **A picture a stream**, whole, laid out as [`Planes`] lays its planes
//! out, luma then chroma, at a page of the region the agent gives the stream
//! as it opens it ([`Places`]). The picture stays there from frame to
//! frame: the stream's planes at each end are views of it, so the daemon
//! converts what changed of the desktop straight into it and sends the
//! frame's header and its rectangles, what did not change being still there
//! from the frames before; and the agent's encoder uploads it from where it
//! lies. Neither end copies any of it. A stream's first frame is the whole
//! picture, so a place is written whole before its stream first reads it,
//! and what an earlier stream left there is never read.
//!
//! **Whose a picture is, and when.** The link is request and reply, so the
//! picture is the daemon's to write between an access unit back and the
//! next frame's header, when the agent is done with it; a store fence after
//! the writes puts them ahead of the header that names them, which a
//! write-combined mapping would otherwise leave in its buffers. A frame that
//! fails, by its time or by its connection, leaves the agent perhaps still
//! uploading it, and the daemon, having reset the connection, is told no
//! more on it: so a failed stream's planes at the daemon are its own again,
//! none of the region, and the agent gives a place to no other stream until
//! the one that had it is done, its thread having ended. The other way
//! round, the daemon converts into a stream's planes until a frame finds
//! its connection gone, and the agent may have let the place go before
//! then, its stream's thread ended or the agent restarted: so each end
//! keeps its own account of the places it holds, in its own memory and not
//! the region's, and a stream is placed where neither holds one, the daemon
//! naming its own as it asks ([`Region::held`]). An agent that restarts
//! holds none, its streams having ended with it, and a daemon that restarts
//! none either. A place the agent holds and the daemon no longer names is
//! a stream ending, its connection closed and its thread not yet done, as
//! the daemon's old stream is when it opens a resized one: a stream that
//! would fit without such places waits a moment for them ([`Places::take`]).
//! A stream the region has no room for, while the places are held, is
//! refused.
//!
//! **The file's permissions are its access control.** Whoever can open the
//! file in the agent's machine, or the device's resource in the guest, reads
//! the desktop's pictures and can write into them; the key holds the socket
//! alone.

use std::ops::Range;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use anyhow::Context as _;

use crate::agent::link::MARK;
use crate::h264::{Format, Planes};

/// Where every picture starts in the region: a page.
pub const ALIGN: usize = 4096;

/// A file both ends map, all of it.
pub struct Region {
    map: memmap2::MmapRaw,
    /// The daemon's: the bytes its streams' pictures hold, in no order.
    held: Mutex<Vec<Range<usize>>>,
    /// The daemon's: held while a stream is asked for and placed.
    opening: Mutex<()>,
}

impl Region {
    /// The memory at `path`, mapped to be read and written.
    pub fn open(path: &Path) -> anyhow::Result<Arc<Self>> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .with_context(|| format!("opening {}", path.display()))?;
        let length = file
            .metadata()
            .with_context(|| format!("reading the size of {}", path.display()))?
            .len();
        anyhow::ensure!(
            length > 0,
            "{} is empty: it is no memory to share",
            path.display()
        );
        let length = usize::try_from(length)
            .with_context(|| format!("{} is past what can be mapped", path.display()))?;
        let map = memmap2::MmapOptions::new()
            .len(length)
            .map_raw(&file)
            .with_context(|| format!("mapping {}", path.display()))?;
        Ok(Arc::new(Self {
            map,
            held: Mutex::default(),
            opening: Mutex::default(),
        }))
    }

    /// The daemon's places in the region: every picture one of its streams
    /// may still write into, a failed stream's included until it is
    /// dropped, for the agent to place no other stream over. Taken under
    /// [`Self::opening`], so that no stream is placed between this and its
    /// own picture's being counted.
    pub fn held(&self) -> Vec<Range<u64>> {
        self.held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|range| range.start as u64..range.end as u64)
            .collect()
    }

    /// Held by the daemon from naming its places ([`Self::held`]) to the new
    /// stream's picture's being one of them ([`Picture::new`]): one stream
    /// placed at a time, so that each is placed knowing every other's.
    pub fn opening(&self) -> MutexGuard<'_, ()> {
        self.opening.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How many bytes the region is.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// How large the region is, for a message: in MiB where it is whole
    /// MiB, as a device's memory is, else in KiB or bytes, so that a file
    /// short of a MiB is not said to be none.
    pub fn size(&self) -> String {
        size(self.len())
    }

    /// Whether the region has no bytes, which an opened one always has.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The region's bytes from `at`, which is inside it.
    fn at(&self, at: usize) -> *mut u8 {
        assert!(
            at < self.len(),
            "{at} is past the region's {} bytes",
            self.len()
        );
        // SAFETY: inside the mapping, just held to it.
        unsafe { self.map.as_mut_ptr().add(at) }
    }
}

/// `bytes` for a message: whole MiB, else whole KiB, else bytes.
fn size(bytes: usize) -> String {
    if bytes >= 1 << 20 && bytes.is_multiple_of(1 << 20) {
        format!("{} MiB", bytes >> 20)
    } else if bytes >= 1 << 10 && bytes.is_multiple_of(1 << 10) {
        format!("{} KiB", bytes >> 10)
    } else {
        format!("{bytes} bytes")
    }
}

/// The bytes a `width`×`height` picture in `format` takes of the region,
/// its planes and what is left of the last page.
pub fn picture_bytes(format: Format, (width, height): (usize, usize)) -> usize {
    let (_, y, uv) = Planes::layout(format, width as u16, height as u16);
    (y + uv).next_multiple_of(ALIGN)
}

/// Put every write before this one ahead of what is sent after it, a
/// write-combined mapping's included: on x86-64 `SFENCE`, which drains its
/// buffers; on AArch64 `DSB ST`, Linux's `wmb()`, since the mapping is
/// non-cacheable memory, which the `DMB ISH` of an atomic fence orders only
/// within the inner shareable domain; elsewhere an atomic fence.
fn fence() {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: SFENCE is in the baseline of x86-64, and only orders stores.
    #[allow(unused_unsafe)]
    unsafe {
        std::arch::x86_64::_mm_sfence();
    }
    #[cfg(target_arch = "aarch64")]
    // SAFETY: DSB is in the baseline of AArch64, and only waits for stores.
    unsafe {
        std::arch::asm!("dsb st", options(nostack, preserves_flags));
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    std::sync::atomic::fence(std::sync::atomic::Ordering::SeqCst);
}

/// A picture of the daemon's, counted among its places ([`Region::held`])
/// for as long as its stream or its planes are.
struct Hold {
    region: Arc<Region>,
    range: Range<usize>,
}

impl Drop for Hold {
    fn drop(&mut self) {
        self.region
            .held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|range| *range != self.range);
    }
}

/// The daemon's picture of a stream: where the agent placed it in the
/// region, which the daemon writes and never reads.
pub struct Picture {
    region: Arc<Region>,
    hold: Arc<Hold>,
    /// Its planes have been made, which they are once.
    given: bool,
    at: usize,
    /// Where the chroma starts, after the luma.
    uv: usize,
    format: Format,
    size: (usize, usize),
}

impl Picture {
    /// The picture of a `width`×`height` stream in `format` at `at` in
    /// `region`, where the agent said it is: an error for a place that is
    /// not one.
    pub fn new(
        region: Arc<Region>,
        at: u64,
        format: Format,
        (width, height): (usize, usize),
    ) -> anyhow::Result<Self> {
        let bytes = picture_bytes(format, (width, height));
        let at = usize::try_from(at).ok().filter(|at| {
            at.is_multiple_of(ALIGN) && at.checked_add(bytes).is_some_and(|end| end <= region.len())
        });
        let at = at.with_context(|| {
            format!(
                "it placed a {width}x{height} picture where none fits in the {} bytes of shared memory",
                region.len()
            )
        })?;
        let range = at..at + bytes;
        {
            let mut held = region.held.lock().unwrap_or_else(PoisonError::into_inner);
            anyhow::ensure!(
                !held
                    .iter()
                    .any(|other| other.start < range.end && range.start < other.end),
                "it placed a picture over another of this daemon's streams' in shared memory"
            );
            held.push(range.clone());
        }
        let hold = Arc::new(Hold {
            region: region.clone(),
            range,
        });
        let (_, y, _) = Planes::layout(format, width as u16, height as u16);
        Ok(Self {
            region,
            hold,
            given: false,
            at,
            uv: at + y,
            format,
            size: (width, height),
        })
    }

    /// Write `mark` where the picture starts, for the agent to look for
    /// there, and fence it: before the planes are made, which are then the
    /// one way to those bytes.
    pub fn mark(&mut self, mark: &[u8; MARK]) -> anyhow::Result<()> {
        anyhow::ensure!(
            !self.given,
            "the picture's planes were made before its mark was written"
        );
        // SAFETY: the picture is inside the region, and longer than a mark;
        // no view of it is made yet.
        unsafe { std::ptr::copy_nonoverlapping(mark.as_ptr(), self.region.at(self.at), MARK) };
        fence();
        Ok(())
    }

    /// The stream's planes, over the picture where it lies, black as
    /// [`Planes::new`]'s are: the daemon converts the desktop into them and
    /// reads none of them, the mapping being write-combined. Made once, the
    /// one way the daemon has to the picture's samples; none after.
    pub fn planes(&mut self) -> Option<Planes> {
        if std::mem::replace(&mut self.given, true) {
            return None;
        }
        let (width, height) = (self.size.0 as u16, self.size.1 as u16);
        let (_, y, uv) = Planes::layout(self.format, width, height);
        let view = |at, bytes| View {
            region: self.region.clone(),
            _held: self.hold.clone(),
            at,
            bytes,
        };
        let mut planes = Planes::over(
            self.format,
            width,
            height,
            view(self.at, y).into(),
            view(self.uv, uv).into(),
        );
        planes.y.fill(16);
        planes.uv.fill(128);
        Some(planes)
    }

    /// Whether `planes` are this picture's, as [`Self::planes`] made them.
    pub fn holds(&self, planes: &Planes) -> bool {
        planes.y.as_ptr() == self.region.at(self.at).cast_const()
            && planes.uv.as_ptr() == self.region.at(self.uv).cast_const()
    }

    /// The planes were written: put what was written ahead of the frame's
    /// header, which names it, a write-combined mapping's buffers included.
    pub fn written(&self) {
        fence();
    }
}

/// The agent's places in its region, each a stream's picture: which are
/// held, and by whom is their [`Place`]'s to say.
pub struct Places {
    region: Arc<Region>,
    /// The bytes of the region held, in no order.
    held: Mutex<Vec<Range<usize>>>,
    /// Told whenever a place is let go.
    released: Condvar,
}

/// Where `bytes` fit first in a region of `len` bytes clear of `taken`.
fn first_fit(bytes: usize, mut taken: Vec<Range<usize>>, len: usize) -> Option<usize> {
    taken.sort_by_key(|range| range.start);
    let mut at: usize = 0;
    for range in &taken {
        if range.start >= at.saturating_add(bytes) {
            break;
        }
        at = at.max(range.end);
    }
    (at.saturating_add(bytes) <= len).then_some(at)
}

impl Places {
    /// Every place in `region` free.
    pub fn new(region: Arc<Region>) -> Arc<Self> {
        Arc::new(Self {
            region,
            held: Mutex::default(),
            released: Condvar::new(),
        })
    }

    /// The region the places are in.
    pub fn region(&self) -> &Region {
        &self.region
    }

    /// The places the agent's streams hold in the region, in no order.
    pub fn held(&self) -> Vec<Range<u64>> {
        self.held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|range| range.start as u64..range.end as u64)
            .collect()
    }

    /// A place for a `width`×`height` picture in `format`, the first free one that fits
    /// clear of the places the daemon says it holds (`theirs`) and the
    /// agent's own; none while the region has no room for one. Where it
    /// would fit clear of the daemon's alone, the agent's others being
    /// streams the daemon has let go and that are ending, it waits for them
    /// up to `within`.
    pub fn take(
        self: &Arc<Self>,
        format: Format,
        size: (usize, usize),
        theirs: &[Range<u64>],
        within: Duration,
    ) -> Option<Place> {
        let bytes = picture_bytes(format, size);
        let theirs: Vec<Range<usize>> = theirs
            .iter()
            .map(|range| {
                let clamp = |at: u64| usize::try_from(at).unwrap_or(usize::MAX);
                clamp(range.start)..clamp(range.end)
            })
            .collect();
        let len = self.region.len();
        let until = Instant::now() + within;
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let at = loop {
            let taken = theirs.iter().chain(held.iter()).cloned().collect();
            if let Some(at) = first_fit(bytes, taken, len) {
                break at;
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() || first_fit(bytes, theirs.clone(), len).is_none() {
                return None;
            }
            held = self
                .released
                .wait_timeout(held, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        };
        held.push(at..at + bytes);
        Some(Place {
            places: self.clone(),
            range: at..at + bytes,
            format,
            size,
        })
    }
}

/// A place held by a stream, free again once dropped, which its planes'
/// views are the last of.
pub struct Place {
    places: Arc<Places>,
    range: Range<usize>,
    format: Format,
    size: (usize, usize),
}

impl Drop for Place {
    fn drop(&mut self) {
        self.places
            .held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|range| *range != self.range);
        self.places.released.notify_all();
    }
}

impl Place {
    /// Where the place starts in the region.
    pub fn at(&self) -> u64 {
        self.range.start as u64
    }

    /// Whether the place starts with `mark`, as the daemon wrote it there.
    pub fn holds(&self, mark: &[u8; MARK]) -> bool {
        let mut there = [0; MARK];
        // SAFETY: the place is inside the region and longer than a mark.
        unsafe {
            std::ptr::copy_nonoverlapping(
                self.places.region.at(self.range.start),
                there.as_mut_ptr(),
                MARK,
            );
        }
        there == *mark
    }

    /// The stream's planes, over its picture where it lies: the place is
    /// held for as long as they are.
    pub fn planes(self) -> Planes {
        let (width, height) = (self.size.0 as u16, self.size.1 as u16);
        let format = self.format;
        let (_, y, uv) = Planes::layout(format, width, height);
        let start = self.range.start;
        let region = self.places.region.clone();
        let place = Arc::new(self);
        let view = |at, bytes| View {
            region: region.clone(),
            _held: place.clone(),
            at,
            bytes,
        };
        Planes::over(
            format,
            width,
            height,
            view(start, y).into(),
            view(start + y, uv).into(),
        )
    }
}

/// A plane of a stream's picture, where it lies in the region: the
/// daemon's or the agent's, each holding its place.
pub struct View {
    region: Arc<Region>,
    /// The place, held for as long as its planes are: the agent's
    /// [`Place`], or the daemon's count of its own.
    _held: Arc<dyn Send + Sync>,
    at: usize,
    bytes: usize,
}

impl std::ops::Deref for View {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        // SAFETY: inside the picture, which is inside the region. The daemon
        // writes these bytes only while the agent is not reading them, the
        // link being request and reply, and never again after a failed
        // frame, which leaves them to the agent.
        unsafe { std::slice::from_raw_parts(self.region.at(self.at), self.bytes) }
    }
}

impl std::ops::DerefMut for View {
    fn deref_mut(&mut self) -> &mut [u8] {
        // SAFETY: as for reading them, and the view is the one way its end
        // has to its plane.
        unsafe { std::slice::from_raw_parts_mut(self.region.at(self.at), self.bytes) }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A file of `bytes` for a test, removed once the test is done with it.
    pub(crate) struct Scratch(pub std::path::PathBuf);

    impl Scratch {
        pub(crate) fn new(name: &str, bytes: u64) -> Self {
            let path = std::env::temp_dir().join(format!(
                "wlshare-shared-{name}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            std::fs::File::create(&path)
                .unwrap()
                .set_len(bytes)
                .unwrap();
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    /// A place the agent holds and the daemon does not name is waited for,
    /// as a stream's ending is, and is taken once let go; one the daemon
    /// names is not, and the region with it full is no room at once.
    #[test]
    fn an_ending_streams_place_is_waited_for() {
        let bytes = picture_bytes(Format::Nv12, (64, 64));
        let file = Scratch::new("ending", bytes as u64);
        let places = Places::new(Region::open(&file.0).unwrap());
        let ending = places
            .take(Format::Nv12, (64, 64), &[], Duration::ZERO)
            .unwrap();
        let whole = 0..bytes as u64;
        let named = std::slice::from_ref(&whole);
        let began = Instant::now();
        assert!(
            places
                .take(Format::Nv12, (64, 64), named, Duration::from_secs(5))
                .is_none()
        );
        assert!(
            began.elapsed() < Duration::from_secs(1),
            "a held place was waited for"
        );
        let letting_go = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            drop(ending);
        });
        let place = places
            .take(Format::Nv12, (64, 64), &[], Duration::from_secs(5))
            .unwrap();
        assert_eq!(place.at(), 0);
        letting_go.join().unwrap();
    }

    /// A region's size is said in the largest unit it is whole in, never
    /// as none.
    #[test]
    fn a_size_is_said_in_whole_units() {
        assert_eq!(size(64 << 20), "64 MiB");
        assert_eq!(size(48 << 10), "48 KiB");
        assert_eq!(size((1 << 20) + (4 << 10)), "1028 KiB");
        assert_eq!(size(1000), "1000 bytes");
    }

    /// Places are given first fit, a page apart, none to two streams at
    /// once, and every one again once its stream lets it go.
    #[test]
    fn a_place_is_one_streams_at_a_time() {
        let bytes = picture_bytes(Format::Nv12, (1920, 1080));
        assert_eq!(bytes % ALIGN, 0);
        let file = Scratch::new("places", (bytes * 3) as u64);
        let places = Places::new(Region::open(&file.0).unwrap());
        let first = places
            .take(Format::Nv12, (1920, 1080), &[], Duration::ZERO)
            .unwrap();
        let second = places
            .take(Format::Nv12, (1920, 1080), &[], Duration::ZERO)
            .unwrap();
        let third = places
            .take(Format::Nv12, (1920, 1080), &[], Duration::ZERO)
            .unwrap();
        assert_eq!(
            [first.at(), second.at(), third.at()],
            [0, bytes as u64, 2 * bytes as u64]
        );
        assert!(
            places
                .take(Format::Nv12, (64, 64), &[], Duration::ZERO)
                .is_none(),
            "the region is full"
        );
        drop(second);
        // A small one where the middle one was, and no large one beside it.
        let small = places
            .take(Format::Nv12, (64, 64), &[], Duration::ZERO)
            .unwrap();
        assert_eq!(small.at(), bytes as u64);
        assert!(
            places
                .take(Format::Nv12, (1920, 1080), &[], Duration::ZERO)
                .is_none()
        );
        // Held for as long as its planes are.
        let planes = third.planes();
        assert!(
            places
                .take(Format::Nv12, (1920, 1080), &[], Duration::ZERO)
                .is_none()
        );
        drop(planes);
        assert!(
            places
                .take(Format::Nv12, (1920, 1080), &[], Duration::ZERO)
                .is_some()
        );
        assert!(
            places
                .take(Format::Nv12, (3840, 2160), &[], Duration::ZERO)
                .is_none(),
            "past the region"
        );
        drop(first);
    }

    /// The daemon's planes and the agent's are the one picture: black as
    /// the daemon's are made, over the mark the agent found, and every
    /// sample the daemon writes the agent's to read, none of it outside the
    /// picture; and only the agent's planes hold its place. At 4:2:0 and at
    /// 4:4:4, whose picture is of odd sides and three planes.
    #[test]
    fn the_daemons_planes_are_the_agents() {
        the_daemons_planes_are_the_agents_at(Format::Nv12, (150, 90));
        the_daemons_planes_are_the_agents_at(Format::I444, (151, 91));
    }

    fn the_daemons_planes_are_the_agents_at(format: Format, size: (usize, usize)) {
        let file = Scratch::new("pictures", (picture_bytes(format, size) * 2) as u64);
        let (daemon, agent) = (
            Region::open(&file.0).unwrap(),
            Places::new(Region::open(&file.0).unwrap()),
        );
        let first = agent.take(format, size, &[], Duration::ZERO).unwrap();
        let place = agent.take(format, size, &[], Duration::ZERO).unwrap();
        let mut picture = Picture::new(daemon, place.at(), format, size).unwrap();
        let mark = [0xC3; MARK];
        assert!(!place.holds(&mark));
        picture.mark(&mark).unwrap();
        assert!(place.holds(&mark));

        let mut written = picture.planes().unwrap();
        assert!(picture.planes().is_none(), "the planes are made once");
        assert!(
            picture.mark(&mark).is_err(),
            "no mark over the planes once made"
        );
        assert!(
            !place.holds(&mark),
            "the planes are not black over the mark"
        );
        assert!(picture.holds(&written));
        assert!(!picture.holds(&Planes::new(format, size.0 as u16, size.1 as u16)));
        let seen = place.planes();
        let black = Planes::new(format, size.0 as u16, size.1 as u16);
        assert!(seen.y == black.y && seen.uv == black.uv);
        for (at, sample) in written.y.iter_mut().chain(&mut written.uv).enumerate() {
            *sample = (at % 253) as u8;
        }
        picture.written();
        assert!(seen.y == written.y && seen.uv == written.uv);
        let before = first.planes();
        assert!(
            before.y.iter().chain(&before.uv).all(|sample| *sample == 0),
            "written past the picture"
        );
        drop(seen);
        assert!(
            agent.take(format, size, &[], Duration::ZERO).is_some(),
            "the daemon's planes hold the place"
        );
        drop(written);
    }

    /// The agent places a stream clear of the places the daemon says it
    /// holds; the daemon counts a picture of its own for as long as its
    /// stream or its planes are, and takes none over another of its own.
    #[test]
    fn neither_ends_places_are_given_again() {
        let size = (64, 64);
        let bytes = picture_bytes(Format::Nv12, size);
        let file = Scratch::new("theirs", (bytes * 3) as u64);
        let (daemon, agent) = (
            Region::open(&file.0).unwrap(),
            Places::new(Region::open(&file.0).unwrap()),
        );
        let theirs = [0..bytes as u64, 2 * bytes as u64..3 * bytes as u64];
        let place = agent
            .take(Format::Nv12, size, &theirs, Duration::ZERO)
            .unwrap();
        assert_eq!(place.at(), bytes as u64);
        assert!(
            agent
                .take(Format::Nv12, size, &theirs[..1], Duration::ZERO)
                .is_some_and(|other| other.at() == 2 * bytes as u64)
        );
        assert!(
            agent
                .take(Format::Nv12, size, &theirs, Duration::ZERO)
                .is_none()
        );
        // Past the region, or bigger than it: clear of it all the same.
        let everything = 0..u64::MAX;
        assert!(
            agent
                .take(Format::Nv12, size, &[everything], Duration::ZERO)
                .is_none()
        );

        assert!(daemon.held().is_empty());
        let first = 0..bytes as u64;
        let mut picture = Picture::new(daemon.clone(), 0, Format::Nv12, size).unwrap();
        assert_eq!(daemon.held(), std::slice::from_ref(&first));
        let why = Picture::new(daemon.clone(), 0, Format::Nv12, size)
            .err()
            .unwrap()
            .to_string();
        assert!(why.contains("another"), "{why}");
        let planes = picture.planes().unwrap();
        drop(picture);
        assert_eq!(daemon.held(), [first], "the planes hold it");
        drop(planes);
        assert!(daemon.held().is_empty());
        assert!(Picture::new(daemon, 0, Format::Nv12, size).is_ok());
    }

    /// The daemon takes no place the agent could not have given: one off a
    /// page, or past the region's end.
    #[test]
    fn a_place_past_the_region_is_refused() {
        let size = (64, 64);
        let file = Scratch::new(
            "refused",
            (picture_bytes(Format::Nv12, size) + ALIGN) as u64,
        );
        let region = Region::open(&file.0).unwrap();
        assert!(Picture::new(region.clone(), 0, Format::Nv12, size).is_ok());
        assert!(Picture::new(region.clone(), ALIGN as u64, Format::Nv12, size).is_ok());
        assert!(Picture::new(region.clone(), 2 * ALIGN as u64, Format::Nv12, size).is_err());
        assert!(Picture::new(region.clone(), 8, Format::Nv12, size).is_err());
        assert!(Picture::new(region, u64::MAX, Format::Nv12, size).is_err());
        let empty = Scratch::new("empty", 0);
        let why = Region::open(&empty.0).err().unwrap().to_string();
        assert!(why.contains("empty"), "{why}");
    }
}
