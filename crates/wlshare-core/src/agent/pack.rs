//! A picture's rows packed for the link, wherever they cross the connection
//! and are not in memory the two ends share: what a frame sends of its
//! picture in half of the bytes where it is the video measured at
//! 1920×1080 and under two fifths at 3840×2160, and a tenth to three
//! tenths where it is a desktop's, sample for sample as it was, for one to
//! two milliseconds of the daemon's processor a 1920×1080 picture, by the
//! processor, and a little more of the agent's. Measured in
//! `docs/video-performance.md`,
//! *The encoding agent's link*. What it comes to is the picture's, by how
//! far its samples are from what their neighbours predict, the differences
//! below: no bits where a block's are all zero, no more than 2 of a
//! sample's 8 where they are from -2 to 1, no more than 4 where they are
//! from -8 to 7, and all 8 where one is 64 or more or under -64, as noise
//! over the whole range has. A rectangle's first sample has nothing to
//! predict it and is its own difference, folded as any other, so a flat
//! one still has a block at up to 8 bits in each plane. A row at 8 bits is
//! more than it was, by its first byte, by its widths, half a byte a block
//! rounded up to a whole byte, and by what fills its last eight out: 2%
//! more where the row is 1920 or 3840 samples wide, 4% where it is 48, 8%
//! where it is 130, 13% where it is 16, and 10 bytes where it is 2.
//!
//! It is for a link the bytes are short on, a LAN: the video measured,
//! filling a 1920×1080 screen, is 750 Mbit/s as it is and about 360 packed,
//! and one whose samples are far from their prediction is as it was. On by
//! default; where the link carries the samples sooner than they pack, as a
//! virtual machine's bridge to its host does, the daemon is set to copy
//! every row as it is ([`Packed::copying`]), the same format: a byte and
//! the samples. Where the two share memory ([`crate::agent::shared`]),
//! nothing is packed or sent.
//!
//! **Why this and not a compressor.** LZ4 and zstd find what repeats, which
//! is most of a desktop and little of a video: a video's samples do not
//! repeat, they are near their neighbours, and LZ4 leaves three quarters
//! of them for six times the processor this takes. So each sample is
//! predicted from its neighbours and the difference is what is sent, small
//! numbers where the picture is smooth and none where it is flat. Coding
//! those a symbol at a time costs seven times the processor of writing
//! each block of them at the one width its largest needs, more than LZ4
//! over the samples as they are, and leaves a fifth fewer bytes for it,
//! by Huffman's codes or by zstd's. A desktop a match finder packs
//! closer than this does, to a twentieth where this leaves a tenth, which
//! matters less: a desktop's frames are the small ones, and one coder is
//! what both ends have.
//!
//! **The bytes.** A rectangle's rows are packed one at a time, its luma
//! rows and then its chroma rows, half as many. A row that is the
//! one above it, sample for sample, is one byte, 1, and nothing after: a
//! page's margins, a window's flat ground and the lines between a
//! terminal's, which neither end then takes a difference of. A rectangle's
//! first row is never that. A row copied is a byte of 2 and its samples as
//! they are, which is every row where the daemon is set to copy and none
//! where it packs. Any other row is a byte of 0 and then is:
//!
//! - **Predicted.** Each sample less the one to its left, and, below the
//!   rectangle's first row, less the one above and plus the one above-left:
//!   `x - left - above + above_left`, in 8 bits, wrapping. The sample to the
//!   left is one back in a luma row and two back in a chroma row, whose
//!   samples are U and V by turns. A row's first sample, or first two of
//!   chroma, has nothing to its left and is less the one above alone, or as
//!   it is in the first row. Nothing outside the rectangle is looked at.
//! - **Folded.** A difference `d`, taken as signed, to `(d << 1) ^ (d >> 7)`:
//!   0, -1, 1, -2, … to 0, 1, 2, 3, …, so that a small difference either way
//!   is a small number.
//! - **Cut into blocks** of [`BLOCK`] differences, the last filled out with
//!   zeros, each block written at as many bits a difference as its largest
//!   has, 0 to 8: in four eights, each eight's differences one after
//!   another from the lowest bit of a little-endian number of that many
//!   bytes. So a block is four times its width in bytes, and none where it
//!   is flat. A row's last block is as many eights as the row reaches
//!   into, one to four, the last of them filled out with zeros.
//!
//! and crosses as the widths of its blocks, four bits each, a block's in
//! the high half of a byte and the next's in the low, a last half unused
//! being zero; then the blocks. Nothing says how long a row is: its widths
//! do, and the rectangle's own.
//!
//! **Why 32 at a width.** A block's width is its largest difference's, so
//! a larger block writes more of its differences wider than they need and
//! has fewer widths to work out and to read. At 16 a video that fills the
//! screen was 4–8% fewer bytes and half as much again of the two ends'
//! processor; a sample predicted from the one above alone, which the
//! reader undoes in one addition, was a sixth less processor again than
//! this and 10–34% more bytes, by the picture
//! (`docs/video-performance.md`).
//!
//! **The same source twice.** On x86-64 the coder is compiled a second time
//! for AVX2 and BMI2 and chosen where the processor has them, the same
//! source, which a test holds to the baseline's bytes; nothing in it is
//! written for one processor, and BMI2's own bit packing (`pext`), which
//! some processors that have it take hundreds of cycles over, is not used.

use std::io::Read;
use std::ops::Range;

use anyhow::Context as _;

use crate::agent::link::Span;
use crate::h264::Planes;

/// How many differences are written at one width.
pub const BLOCK: usize = 32;

/// How many of a block's differences are one number.
const GROUP: usize = 8;

/// A row's first byte where its widths and blocks follow.
const PACKED: u8 = 0;

/// A row's only byte where it is the row above again.
const AGAIN: u8 = 1;

/// A row's first byte where its samples follow as they are.
const COPIED: u8 = 2;

/// How many blocks a row of `width` samples is.
fn blocks(width: usize) -> usize {
    width.div_ceil(BLOCK)
}

/// How many bytes the widths of a row of `width` samples are.
fn widths(width: usize) -> usize {
    blocks(width).div_ceil(2)
}

/// How many groups a row of `width` samples is: its last block is as many
/// as the row reaches into, and every block before it [`BLOCK`]'s four.
fn groups(width: usize) -> usize {
    width.div_ceil(GROUP)
}

/// The most bytes a row of `width` samples packs to: its first byte, its
/// widths, and every group at eight bits.
fn most(width: usize) -> usize {
    1 + widths(width) + groups(width) * GROUP
}

/// A row's differences from what its neighbours predict, into as much of
/// `out`: `up` is the row above, none for a rectangle's first, and `step`
/// how far back a sample's left neighbour is.
#[inline(always)]
fn differences(row: &[u8], up: Option<&[u8]>, step: usize, out: &mut [u8]) {
    let width = row.len();
    let out = &mut out[..width];
    let Some(up) = up else {
        out[..step].copy_from_slice(&row[..step]);
        for ((d, &x), &left) in out[step..]
            .iter_mut()
            .zip(&row[step..])
            .zip(&row[..width - step])
        {
            *d = x.wrapping_sub(left);
        }
        return;
    };
    for ((d, &x), &above) in out[..step].iter_mut().zip(&row[..step]).zip(&up[..step]) {
        *d = x.wrapping_sub(above);
    }
    for ((((d, &x), &left), &above), &corner) in out[step..]
        .iter_mut()
        .zip(&row[step..])
        .zip(&row[..width - step])
        .zip(&up[step..])
        .zip(&up[..width - step])
    {
        *d = x
            .wrapping_sub(left)
            .wrapping_sub(above)
            .wrapping_add(corner);
    }
}

/// A row's samples back from its differences, where they lie.
#[inline(always)]
fn samples(row: &mut [u8], up: Option<&[u8]>, step: usize) {
    let width = row.len();
    if let Some(up) = up {
        for (d, &above) in row[..step].iter_mut().zip(&up[..step]) {
            *d = d.wrapping_add(above);
        }
        for ((d, &above), &corner) in row[step..]
            .iter_mut()
            .zip(&up[step..])
            .zip(&up[..width - step])
        {
            *d = d.wrapping_add(above).wrapping_sub(corner);
        }
    }
    // What is left is each sample less the one to its left: a running sum
    // along each of the row's `step` strands.
    if step == 1 {
        sums::<1>(row);
    } else {
        sums::<2>(row);
    }
}

/// `row[i] += row[i - S]`, along the row: a block at a time, each sample
/// added to the one `S` before it, then two, then four, then eight times
/// `S` before, which is every one before it in the block, in as many steps
/// as that takes and none of them waiting on the sample before; and what
/// the blocks before came to added to all of it.
#[inline(always)]
fn sums<const S: usize>(row: &mut [u8]) {
    let mut before = [0u8; S];
    let (blocks, rest) = row.as_chunks_mut::<BLOCK>();
    for block in blocks {
        let mut sums = *block;
        let mut back = S;
        while back < BLOCK {
            let mut moved = [0u8; BLOCK];
            moved[back..].copy_from_slice(&sums[..BLOCK - back]);
            for (sum, moved) in sums.iter_mut().zip(moved) {
                *sum = sum.wrapping_add(moved);
            }
            back *= 2;
        }
        for (n, (sample, sum)) in block.iter_mut().zip(sums).enumerate() {
            *sample = sum.wrapping_add(before[n % S]);
        }
        for (before, sum) in before.iter_mut().zip(&sums[BLOCK - S..]) {
            *before = before.wrapping_add(*sum);
        }
    }
    for strand in rest.as_chunks_mut::<S>().0 {
        for (sample, before) in strand.iter_mut().zip(&mut before) {
            *before = before.wrapping_add(*sample);
            *sample = *before;
        }
    }
}

/// Eight numbers of `bits` bits, a byte each in `x`, as one number of eight
/// times as many bits: pairs of bytes, then of those, then of those.
#[inline(always)]
fn squeeze(x: u64, bits: u32) -> u64 {
    const BYTES: u64 = 0x00FF_00FF_00FF_00FF;
    const PAIRS: u64 = 0x0000_FFFF_0000_FFFF;
    let x = (x & BYTES) | ((x >> 8) & BYTES) << bits;
    let x = (x & PAIRS) | ((x >> 16) & PAIRS) << (2 * bits);
    (x & 0xFFFF_FFFF) | (x >> 32) << (4 * bits)
}

/// [`squeeze`] undone: whatever lies above the number in `x` is not looked
/// at.
#[inline(always)]
fn spread(x: u64, bits: u32) -> u64 {
    let [half, pairs, bytes] = MASKS[bits as usize];
    let x = (x & half) | ((x >> (4 * bits)) & half) << 32;
    let x = (x & pairs) | ((x >> (2 * bits)) & pairs) << 16;
    (x & bytes) | ((x >> bits) & bytes) << 8
}

/// What [`spread`] keeps of each half, pair and byte at each width.
const MASKS: [[u64; 3]; 9] = {
    let mut masks = [[0; 3]; 9];
    let mut bits = 0;
    while bits < 9 {
        masks[bits] = [
            (1u64 << (4 * bits)) - 1,
            ((1u64 << (2 * bits)) - 1) * 0x0000_0001_0000_0001,
            ((1u64 << bits) - 1) * 0x0001_0001_0001_0001,
        ];
        bits += 1;
    }
    masks
};

/// Eight folded differences, a byte each in `x`, unfolded: each byte
/// `(f >> 1) ^ -(f & 1)`, all eight in the one word, where they are and
/// not a byte at a time.
#[inline(always)]
fn unfold(x: u64) -> u64 {
    const ONES: u64 = 0x0101_0101_0101_0101;
    ((x >> 1) & (ONES * 0x7F)) ^ ((x & ONES) * 0xFF)
}

/// A block's differences folded into `folded`: how many bits its largest
/// has.
#[inline(always)]
fn fold(block: &[u8; BLOCK], folded: &mut [u8; BLOCK]) -> u32 {
    let mut any = 0;
    for (f, &d) in folded.iter_mut().zip(block) {
        *f = (d << 1) ^ ((d as i8) >> 7) as u8;
        any |= *f;
    }
    8 - any.leading_zeros()
}

/// Eight folded differences written at `bits` each, at `at` in `out`: a
/// whole word written and `bits` bytes of it kept, the next eight's
/// overwriting the rest, an eight being never more bytes than its
/// differences. Where the next begin.
#[inline(always)]
fn write(group: &[u8; GROUP], bits: u32, out: &mut [u8], at: usize) -> usize {
    let word = squeeze(u64::from_le_bytes(*group), bits);
    out[at..at + 8].copy_from_slice(&word.to_le_bytes());
    at + bits as usize
}

/// A row's differences, whole blocks of them and zero past the row's
/// `groups`, packed: its `widths`, zeroed before, and its blocks into `out`,
/// which has room for eight bytes a group. How many bytes the blocks took.
/// The blocks of four eights are one loop and the row's last, where it is
/// fewer, another, so that the first is as many steps every time.
#[inline(always)]
fn pack(differences: &[u8], groups: usize, widths: &mut [u8], out: &mut [u8]) -> usize {
    let blocks = differences.as_chunks::<BLOCK>().0;
    let whole = groups / (BLOCK / GROUP);
    let mut at = 0;
    let mut folded = [0u8; BLOCK];
    for (n, block) in blocks[..whole].iter().enumerate() {
        let bits = fold(block, &mut folded);
        widths[n / 2] |= (bits as u8) << (4 * (1 - n % 2));
        if bits == 0 {
            continue;
        }
        for group in folded.as_chunks::<GROUP>().0 {
            at = write(group, bits, out, at);
        }
    }
    if let Some(block) = blocks.get(whole) {
        let bits = fold(block, &mut folded);
        widths[whole / 2] |= (bits as u8) << (4 * (1 - whole % 2));
        for group in &folded.as_chunks::<GROUP>().0[..groups % (BLOCK / GROUP)] {
            at = write(group, bits, out, at);
        }
    }
    at
}

/// How many bytes the blocks of a row of `groups` groups are, by its
/// `widths`: an error for a width past eight bits, or a last half that is
/// not zero.
fn packed(widths: &[u8], groups: usize) -> anyhow::Result<usize> {
    let blocks = groups.div_ceil(BLOCK / GROUP);
    let mut bytes = 0;
    let mut most = 0;
    for &pair in widths {
        let (first, second) = (pair >> 4, pair & 15);
        most |= u8::from(first > 8) | u8::from(second > 8);
        bytes += usize::from(first) + usize::from(second);
    }
    let odd = blocks % 2 == 1;
    let last = widths.last().copied().unwrap_or(0);
    anyhow::ensure!(
        most == 0 && !(odd && last & 15 != 0),
        "a packed row's widths are none a block has"
    );
    // Every block four groups at its width, but the last, which is as many
    // as the row reaches into.
    let last = usize::from(if odd { last >> 4 } else { last & 15 });
    Ok(bytes * (BLOCK / GROUP) - last * (blocks * (BLOCK / GROUP) - groups))
}

/// Eight differences from where they were written at `bits` each, at `at`
/// in `from`, which has a word to read there. Where the next begin.
#[inline(always)]
fn read(group: &mut [u8; GROUP], bits: u32, from: &[u8], at: usize) -> usize {
    let word = u64::from_le_bytes(from[at..at + 8].try_into().expect("eight bytes"));
    *group = unfold(spread(word, bits)).to_le_bytes();
    at + bits as usize
}

/// A block's width, the `n`th of `widths`.
#[inline(always)]
fn width(widths: &[u8], n: usize) -> u32 {
    u32::from(widths[n / 2] >> (4 * (1 - n % 2)) & 15)
}

/// A row's differences from its `widths`, which [`packed`] took, and its
/// blocks at the start of `from`, which has a word to read past them, where
/// the row is whole blocks: every block four eights.
#[inline(always)]
fn unpack(widths: &[u8], from: &[u8], differences: &mut [u8]) {
    let mut at = 0;
    for (n, block) in differences
        .as_chunks_mut::<BLOCK>()
        .0
        .iter_mut()
        .enumerate()
    {
        let bits = width(widths, n);
        if bits == 0 {
            block.fill(0);
            continue;
        }
        for group in block.as_chunks_mut::<GROUP>().0 {
            at = read(group, bits, from, at);
        }
    }
}

/// [`unpack`] where the row's last block is short: into whole blocks of
/// `differences`, the row's `groups` and no more, what is past them in the
/// last block left as it was.
#[inline(always)]
fn unpack_short(widths: &[u8], from: &[u8], groups: usize, differences: &mut [u8]) {
    let (whole, last) = differences
        .as_chunks_mut::<BLOCK>()
        .0
        .split_at_mut(groups / (BLOCK / GROUP));
    let mut at = 0;
    for (n, block) in whole.iter_mut().enumerate() {
        let bits = width(widths, n);
        if bits == 0 {
            block.fill(0);
            continue;
        }
        for group in block.as_chunks_mut::<GROUP>().0 {
            at = read(group, bits, from, at);
        }
    }
    if let Some(block) = last.first_mut() {
        let bits = width(widths, whole.len());
        let short = groups % (BLOCK / GROUP);
        if bits == 0 {
            block[..short * GROUP].fill(0);
            return;
        }
        for group in &mut block.as_chunks_mut::<GROUP>().0[..short] {
            at = read(group, bits, from, at);
        }
    }
}

/// The rows `rows` of `plane`, `width` samples of each from `x`, packed into
/// `out`, which has room for the most they pack to: how many bytes they
/// took. `scratch` is a row's blocks, zero past its `width`.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn pack_rows_in(
    plane: &[u8],
    stride: usize,
    x: usize,
    width: usize,
    rows: Range<usize>,
    step: usize,
    scratch: &mut [u8],
    out: &mut [u8],
) -> usize {
    let (widths, groups) = (widths(width), groups(width));
    let mut at = 0;
    for row in rows.clone() {
        let samples = &plane[row * stride + x..][..width];
        let up = (row > rows.start).then(|| &plane[(row - 1) * stride + x..][..width]);
        // A row that is the one above is that byte, its differences
        // neither taken nor looked through.
        if up == Some(samples) {
            out[at] = AGAIN;
            at += 1;
            continue;
        }
        out[at] = PACKED;
        let (row_widths, blocks) = out[at + 1..][..widths + groups * GROUP].split_at_mut(widths);
        row_widths.fill(0);
        differences(samples, up, step, scratch);
        at += 1 + widths + pack(scratch, groups, row_widths, blocks);
    }
    at
}

/// [`pack_rows_in`] for a processor with AVX2 and BMI2.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,bmi2")]
#[allow(clippy::too_many_arguments)]
fn pack_rows_wide(
    plane: &[u8],
    stride: usize,
    x: usize,
    width: usize,
    rows: Range<usize>,
    step: usize,
    scratch: &mut [u8],
    out: &mut [u8],
) -> usize {
    pack_rows_in(plane, stride, x, width, rows, step, scratch, out)
}

/// A row unpacked into `row`, where it lies in its plane below `up`:
/// straight into it where it is whole blocks, and by way of `scratch`, its
/// blocks, where its last is short.
#[inline(always)]
fn unpack_row_in(
    widths: &[u8],
    from: &[u8],
    scratch: &mut [u8],
    row: &mut [u8],
    up: Option<&[u8]>,
    step: usize,
) {
    if row.len().is_multiple_of(BLOCK) {
        unpack(widths, from, row);
    } else {
        unpack_short(widths, from, groups(row.len()), scratch);
        row.copy_from_slice(&scratch[..row.len()]);
    }
    samples(row, up, step);
}

/// [`unpack_row_in`] for a processor with AVX2 and BMI2.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,bmi2")]
fn unpack_row_wide(
    widths: &[u8],
    from: &[u8],
    scratch: &mut [u8],
    row: &mut [u8],
    up: Option<&[u8]>,
    step: usize,
) {
    unpack_row_in(widths, from, scratch, row, up, step);
}

/// Whether the processor has what the second copy is compiled for.
#[cfg(target_arch = "x86_64")]
fn wide() -> bool {
    std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("bmi2")
}

/// A frame's rectangles, packed: the daemon's buffer of them, kept from
/// frame to frame.
#[derive(Default)]
pub struct Packed {
    /// Room for the most a frame has packed to, the frame's bytes the first
    /// `len` of it.
    bytes: Vec<u8>,
    len: usize,
    /// A row's differences, in whole blocks.
    scratch: Vec<u8>,
    /// Whether every row is copied as it is, none packed.
    copies: bool,
}

impl Packed {
    /// A buffer whose rows are all copied as they are, a byte before each:
    /// for a link that carries the samples sooner than they pack.
    pub fn copying() -> Self {
        Self {
            copies: true,
            ..Self::default()
        }
    }

    /// Nothing packed: the next frame's rectangles from the start.
    pub fn clear(&mut self) {
        self.len = 0;
    }

    /// `span`'s rows of `planes` packed after what is packed already, its
    /// luma rows and then its chroma rows: where they are in
    /// [`Self::bytes`].
    pub fn rows(&mut self, span: &Span, planes: &Planes) -> Range<usize> {
        let start = self.len;
        let stride = planes.stride;
        self.scratch.clear();
        self.scratch.resize(blocks(span.w) * BLOCK, 0);
        for ((plane, rows), step) in [&planes.y, &planes.uv]
            .into_iter()
            .zip(span.plane_rows())
            .zip([1, 2])
        {
            let room = self.len + rows.len() * most(span.w);
            if self.bytes.len() < room {
                self.bytes.resize(room, 0);
            }
            let out = &mut self.bytes[self.len..room];
            if self.copies {
                let mut at = 0;
                for row in rows {
                    out[at] = COPIED;
                    out[at + 1..][..span.w]
                        .copy_from_slice(&plane[row * stride + span.x..][..span.w]);
                    at += 1 + span.w;
                }
                self.len += at;
                continue;
            }
            #[cfg(target_arch = "x86_64")]
            if wide() {
                // SAFETY: the processor has AVX2 and BMI2.
                self.len += unsafe {
                    pack_rows_wide(
                        plane,
                        stride,
                        span.x,
                        span.w,
                        rows,
                        step,
                        &mut self.scratch,
                        out,
                    )
                };
                continue;
            }
            self.len += pack_rows_in(
                plane,
                stride,
                span.x,
                span.w,
                rows,
                step,
                &mut self.scratch,
                out,
            );
        }
        start..self.len
    }

    /// What is packed.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }

    /// The buffer itself, for whoever has to keep it past the frame, and an
    /// empty one left in its place.
    pub fn take(&mut self) -> Vec<u8> {
        self.len = 0;
        std::mem::take(&mut self.bytes)
    }
}

/// What the agent reads packed rows through: a row's widths, its blocks and
/// its differences, kept from row to row.
#[derive(Default)]
pub struct Unpacker {
    widths: Vec<u8>,
    blocks: Vec<u8>,
    scratch: Vec<u8>,
}

impl Unpacker {
    /// Read `span`'s packed rows into where they lie in `planes`, whose
    /// picture the rectangle was held to ([`Span::read`]): how many bytes
    /// they were. An error for bytes that are no packed row, which leaves
    /// the rectangle part written.
    pub fn read_rows(
        &mut self,
        span: &Span,
        from: &mut impl Read,
        planes: &mut Planes,
    ) -> anyhow::Result<usize> {
        let stride = planes.stride;
        let (count, width, groups) = (blocks(span.w), span.w, groups(span.w));
        self.widths.resize(widths(width), 0);
        self.scratch.resize(count * BLOCK, 0);
        // A word past the most a row's blocks are, for the last half's read.
        self.blocks.resize(count * BLOCK + 8, 0);
        #[cfg(target_arch = "x86_64")]
        let wide = wide();
        let mut read = 0;
        for ((plane, rows), step) in [&mut planes.y, &mut planes.uv]
            .into_iter()
            .zip(span.plane_rows())
            .zip([1, 2])
        {
            for row in rows.clone() {
                let mut first = [0];
                from.read_exact(&mut first)
                    .context("reading a packed row's first byte")?;
                read += 1;
                let (above, at) = plane.split_at_mut(row * stride);
                let up = (row > rows.start).then(|| &above[(row - 1) * stride + span.x..][..width]);
                let into = &mut at[span.x..span.x + width];
                match (first[0], up) {
                    (PACKED, _) => {}
                    (COPIED, _) => {
                        from.read_exact(into).context("reading a copied row")?;
                        read += width;
                        continue;
                    }
                    (AGAIN, Some(up)) => {
                        into.copy_from_slice(up);
                        continue;
                    }
                    (AGAIN, None) => anyhow::bail!(
                        "a rectangle's first packed row says it is the row above, and it has none"
                    ),
                    (other, _) => {
                        anyhow::bail!("a packed row begins with {other}, which no row does")
                    }
                }
                from.read_exact(&mut self.widths)
                    .context("reading a packed row's widths")?;
                let bytes = packed(&self.widths, groups)?;
                from.read_exact(&mut self.blocks[..bytes])
                    .context("reading a packed row")?;
                read += self.widths.len() + bytes;
                #[cfg(target_arch = "x86_64")]
                if wide {
                    // SAFETY: the processor has AVX2 and BMI2.
                    unsafe {
                        unpack_row_wide(
                            &self.widths,
                            &self.blocks,
                            &mut self.scratch,
                            into,
                            up,
                            step,
                        );
                    }
                    continue;
                }
                unpack_row_in(
                    &self.widths,
                    &self.blocks,
                    &mut self.scratch,
                    into,
                    up,
                    step,
                );
            }
        }
        Ok(read)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numbers that look random and are the same every run.
    fn noise(seed: u32) -> impl FnMut() -> u32 {
        let mut state = seed | 1;
        move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        }
    }

    /// A picture with something of everything a screen shows: flat, a ramp,
    /// a ramp with noise on it, and noise, a quarter of its rows each.
    fn picture(width: u16, height: u16, seed: u32) -> Planes {
        let mut planes = Planes::new(width, height);
        let (stride, (w, h)) = (planes.stride, planes.coded);
        let mut next = noise(seed);
        for (plane, rows) in [(&mut planes.y, h), (&mut planes.uv, h / 2)] {
            for row in 0..rows {
                for (x, sample) in plane[row * stride..][..w].iter_mut().enumerate() {
                    *sample = match row * 4 / rows.max(1) {
                        0 => 37,
                        1 => (x + row) as u8,
                        2 => ((x / 3 + row) as u8).wrapping_add((next() % 5) as u8),
                        _ => next() as u8,
                    };
                }
            }
        }
        planes
    }

    /// The rectangles a picture is tried on: the whole of it, its last
    /// macroblock column and row, which an odd picture leaves short, a
    /// rectangle inside, and its smallest.
    fn spans((w, h): (usize, usize)) -> Vec<Span> {
        let mut spans = vec![
            Span { x: 0, y: 0, w, h },
            Span {
                x: 0,
                y: 0,
                w: 2,
                h: 2,
            },
        ];
        let (left, top) = ((w - 1) / 16 * 16, (h - 1) / 16 * 16);
        spans.push(Span {
            x: left,
            y: 0,
            w: w - left,
            h,
        });
        spans.push(Span {
            x: 0,
            y: top,
            w,
            h: h - top,
        });
        if w > 48 && h > 40 {
            spans.push(Span {
                x: 16,
                y: 16,
                w: 30,
                h: 22,
            });
        }
        spans
    }

    /// A reader of packed rows written from the format's words alone, a bit
    /// at a time, which shares nothing with the coder: the independent
    /// decoder the packer is held to.
    fn read_naively(span: &Span, bytes: &[u8], planes: &mut Planes) -> usize {
        let stride = planes.stride;
        let mut at = 0;
        for ((plane, rows), step) in [&mut planes.y, &mut planes.uv]
            .into_iter()
            .zip(span.plane_rows())
            .zip([1, 2])
        {
            for row in rows.clone() {
                let first = bytes[at];
                at += 1;
                if first == 1 {
                    assert!(row > rows.start, "the row above a rectangle's first");
                    for i in 0..span.w {
                        plane[row * stride + span.x + i] = plane[(row - 1) * stride + span.x + i];
                    }
                    continue;
                }
                if first == 2 {
                    plane[row * stride + span.x..][..span.w]
                        .copy_from_slice(&bytes[at..at + span.w]);
                    at += span.w;
                    continue;
                }
                assert_eq!(first, 0);
                let count = span.w.div_ceil(32);
                let widths = &bytes[at..at + count.div_ceil(2)];
                at += widths.len();
                let mut differences = Vec::new();
                for block in 0..count {
                    let pair = widths[block / 2];
                    let bits = usize::from(if block % 2 == 0 { pair >> 4 } else { pair & 15 });
                    // Four numbers of eight differences, or as many as the
                    // row reaches into where the block is its last.
                    let numbers = (span.w - block * 32).min(32).div_ceil(8);
                    for _number in 0..numbers {
                        let number = &bytes[at..at + bits];
                        at += bits;
                        for k in 0..8 {
                            let mut folded = 0i32;
                            for bit in 0..bits {
                                let from = k * bits + bit;
                                folded |= i32::from(number[from / 8] >> (from % 8) & 1) << bit;
                            }
                            differences.push(if folded % 2 == 0 {
                                folded / 2
                            } else {
                                -(folded + 1) / 2
                            });
                        }
                    }
                }
                for i in 0..span.w {
                    let sample = |row: usize, i: usize| i32::from(plane[row * stride + span.x + i]);
                    let first = row == rows.start;
                    let left = if i >= step { sample(row, i - step) } else { 0 };
                    let above = if first { 0 } else { sample(row - 1, i) };
                    let corner = if first || i < step {
                        0
                    } else {
                        sample(row - 1, i - step)
                    };
                    plane[row * stride + span.x + i] =
                        (differences[i] + left + above - corner).rem_euclid(256) as u8;
                }
            }
        }
        at
    }

    /// The rows of `span` as they lie in `planes`.
    fn rows_of(span: &Span, planes: &Planes) -> Vec<u8> {
        let mut rows = Vec::new();
        for (plane, range) in [&planes.y, &planes.uv].into_iter().zip(span.plane_rows()) {
            for row in range {
                rows.extend_from_slice(&plane[row * planes.stride + span.x..][..span.w]);
            }
        }
        rows
    }

    /// The format, byte for byte, on a rectangle small enough to work out by
    /// hand: a flat luma row, which is its first sample at eight bits; a
    /// ramp below it, a difference of one a sample, two bits each; the ramp
    /// again, which is one byte; and a grey chroma row, its first U and V
    /// at eight bits and nothing after. Each is 16 samples of a block's 32,
    /// so two numbers of its four.
    #[test]
    fn a_rectangle_packs_to_these_bytes() {
        let mut planes = Planes::new(16, 4);
        let stride = planes.stride;
        planes.y[..16].fill(100);
        for row in 1..3 {
            for (x, sample) in planes.y[row * stride..][..16].iter_mut().enumerate() {
                *sample = 100 + x as u8;
            }
        }
        planes.uv[..16].fill(128);
        let span = Span {
            x: 0,
            y: 0,
            w: 16,
            h: 3,
        };
        let mut packed = Packed::default();
        assert_eq!(packed.rows(&span, &planes), 0..43);
        let mut expected = vec![0, 0x80, 200];
        expected.extend_from_slice(&[0; 15]);
        expected.extend_from_slice(&[0, 0x20, 0xA8, 0xAA, 0xAA, 0xAA]);
        expected.extend_from_slice(&[1]);
        expected.extend_from_slice(&[0, 0x80, 255, 255]);
        expected.extend_from_slice(&[0; 14]);
        assert_eq!(packed.bytes(), expected);
    }

    /// What is packed comes back sample for sample, by the agent's reader
    /// and by one written from the format's words alone, for pictures of
    /// even and odd sides, as wide as their planes' stride and not, and
    /// rectangles that are the whole of one, its short last column and row,
    /// and two samples a side; and a rectangle packed after another starts
    /// where that one ended. So do rows copied as they are, a byte and the
    /// samples each.
    #[test]
    fn what_is_packed_comes_back() {
        for ((width, height), copying) in
            [(149, 89), (128, 70), (16, 2), (2, 2), (1920, 64), (333, 35)]
                .into_iter()
                .flat_map(|size| [(size, false), (size, true)])
        {
            let planes = picture(width, height, u32::from(width) * 31 + u32::from(height));
            let mut packed = if copying {
                Packed::copying()
            } else {
                Packed::default()
            };
            let mut unpacker = Unpacker::default();
            for span in spans(planes.coded) {
                let before = packed.bytes().len();
                let range = packed.rows(&span, &planes);
                assert_eq!(range.start, before);
                assert_eq!(range.end, packed.bytes().len());
                let bytes = &packed.bytes()[range];
                if copying {
                    let rows: usize = span.plane_rows().iter().map(Range::len).sum();
                    assert_eq!(bytes.len(), rows * (1 + span.w));
                    assert!(bytes.iter().step_by(1 + span.w).all(|&b| b == COPIED));
                }
                for naive in [false, true] {
                    // Over a picture that is another everywhere.
                    let mut back = picture(width, height, 99);
                    let read = if naive {
                        read_naively(&span, bytes, &mut back)
                    } else {
                        let mut from = bytes;
                        let read = unpacker.read_rows(&span, &mut from, &mut back).unwrap();
                        assert!(from.is_empty());
                        read
                    };
                    assert_eq!(read, bytes.len());
                    assert!(
                        rows_of(&span, &back) == rows_of(&span, &planes),
                        "{width}x{height}, {span:?}, copying {copying}, naive {naive}: another picture came back"
                    );
                }
            }
        }
    }

    /// A row that is the one above it packs to one byte and comes back as
    /// that row, whatever the row is: flat, a ramp or noise, in rows of four
    /// alike, under four of black. A rectangle's first row is packed as any
    /// first row, though the picture's row above it, outside the rectangle,
    /// is the same.
    #[test]
    fn a_row_that_is_the_one_above_is_one_byte() {
        for (width, height) in [(149, 89), (128, 70)] {
            let mut planes = picture(width, height, 5);
            let (stride, (w, h)) = (planes.stride, planes.coded);
            for (plane, rows) in [(&mut planes.y, h), (&mut planes.uv, h / 2)] {
                plane[..4 * stride].fill(0);
                for row in (4..rows).filter(|row| row % 4 != 0) {
                    plane.copy_within((row - 1) * stride..(row - 1) * stride + w, row * stride);
                }
            }
            let mut all = spans((w, h));
            // Its first luma row is the picture's row 17 again, and its
            // first chroma row the picture's row 8.
            all.push(Span {
                x: 16,
                y: 18,
                w: 30,
                h: 20,
            });
            let mut packed = Packed::default();
            let mut unpacker = Unpacker::default();
            for span in all {
                let range = packed.rows(&span, &planes);
                let bytes = &packed.bytes()[range];
                let (widths, groups) = (widths(span.w), groups(span.w));
                let mut at = 0;
                for (plane, rows) in [&planes.y, &planes.uv].into_iter().zip(span.plane_rows()) {
                    for row in rows.clone() {
                        let samples = |row: usize| &plane[row * stride + span.x..][..span.w];
                        let again = row > rows.start && samples(row) == samples(row - 1);
                        assert_eq!(
                            bytes[at],
                            u8::from(again),
                            "{width}x{height}, {span:?}, row {row}"
                        );
                        at += 1;
                        if !again {
                            at += widths + super::packed(&bytes[at..at + widths], groups).unwrap();
                        }
                    }
                }
                assert_eq!(at, bytes.len());
                for naive in [false, true] {
                    let mut back = picture(width, height, 99);
                    if naive {
                        read_naively(&span, bytes, &mut back);
                    } else {
                        let mut from = bytes;
                        unpacker.read_rows(&span, &mut from, &mut back).unwrap();
                        assert!(from.is_empty());
                    }
                    assert!(
                        rows_of(&span, &back) == rows_of(&span, &planes),
                        "{width}x{height}, {span:?}, naive {naive}: another picture came back"
                    );
                }
            }
        }
    }

    /// A flat picture is a byte a row and the first row of each plane, its
    /// widths and its first block, a ramp under a quarter of its samples,
    /// and noise no more than its samples and a byte and its widths a row.
    #[test]
    fn a_picture_packs_to_what_its_samples_need() {
        let (width, height) = (256usize, 64usize);
        let span = Span {
            x: 0,
            y: 0,
            w: width,
            h: height,
        };
        let raw = width * height * 3 / 2;
        let packs = |fill: &dyn Fn(usize, usize) -> u8| {
            let mut planes = Planes::new(width as u16, height as u16);
            let stride = planes.stride;
            for (plane, rows) in [(&mut planes.y, height), (&mut planes.uv, height / 2)] {
                for row in 0..rows {
                    for (x, sample) in plane[row * stride..][..width].iter_mut().enumerate() {
                        *sample = fill(x, row);
                    }
                }
            }
            Packed::default().rows(&span, &planes).len()
        };
        let rows = height * 3 / 2;
        // Its first sample, or first two, in the first row's first block,
        // behind that row's widths; every row after is the one above.
        assert_eq!(packs(&|_, _| 77), rows + 2 * (4 + 32));
        assert!(packs(&|x, y| (x + 2 * y) as u8) < raw / 4);
        let mut next = noise(7);
        let noisy = std::cell::RefCell::new(&mut next);
        assert!(packs(&|_, _| (noisy.borrow_mut())() as u8) <= raw + rows * 5);
    }

    /// A first byte no row has is refused, and so is a first row that says
    /// it is the row above, widths no block has, and a row cut short;
    /// nothing is read past a row's own bytes.
    #[test]
    fn bytes_that_are_no_packed_row_are_refused() {
        let span = Span {
            x: 0,
            y: 0,
            w: 80,
            h: 2,
        };
        let planes = picture(80, 2, 3);
        let mut packed = Packed::default();
        let range = packed.rows(&span, &planes);
        let good = packed.bytes()[range].to_vec();
        let read = |bytes: &[u8]| {
            let mut from = bytes;
            Unpacker::default().read_rows(&span, &mut from, &mut Planes::new(80, 2))
        };
        assert_eq!(read(&good).unwrap(), good.len());
        for (first, said) in [(3, "which no row does"), (1, "it has none")] {
            let mut bad = good.clone();
            bad[0] = first;
            let why = format!("{:#}", read(&bad).unwrap_err());
            assert!(why.contains(said), "{why}");
        }
        // Three blocks a row: after its first byte, two bytes of widths,
        // the last half unused.
        for (at, with) in [(1, 0x90), (1, 0x09), (2, 0xF0), (2, 0x01)] {
            let mut bad = good.clone();
            bad[at] = bad[at] & !(0xF << (4 * u8::from(with > 0xF))) | with;
            let why = format!("{:#}", read(&bad).unwrap_err());
            assert!(why.contains("widths"), "{why}");
        }
        assert!(read(&good[..good.len() - 1]).is_err());
        assert!(read(&[]).is_err());
    }

    /// The copy for AVX2 and BMI2 packs to the baseline's bytes and unpacks
    /// them to its samples.
    #[cfg(target_arch = "x86_64")]
    #[test]
    fn the_wide_copy_codes_the_same() {
        if !wide() {
            eprintln!("no AVX2 and BMI2 here: the copy is not run");
            return;
        }
        for (width, height) in [(149, 89), (128, 70), (2, 2), (1920, 64)] {
            let planes = picture(width, height, 11);
            let stride = planes.stride;
            for span in spans(planes.coded) {
                for ((plane, rows), step) in [&planes.y, &planes.uv]
                    .into_iter()
                    .zip(span.plane_rows())
                    .zip([1, 2])
                {
                    let mut scratch = vec![0; blocks(span.w) * BLOCK];
                    let room = rows.len() * most(span.w);
                    let (mut narrow, mut wide) = (vec![0; room], vec![0; room]);
                    let took = pack_rows_in(
                        plane,
                        stride,
                        span.x,
                        span.w,
                        rows.clone(),
                        step,
                        &mut scratch,
                        &mut narrow,
                    );
                    // SAFETY: the processor has AVX2 and BMI2.
                    let took_wide = unsafe {
                        pack_rows_wide(
                            plane,
                            stride,
                            span.x,
                            span.w,
                            rows.clone(),
                            step,
                            &mut scratch,
                            &mut wide,
                        )
                    };
                    assert_eq!(took, took_wide);
                    assert!(narrow[..took] == wide[..took], "{width}x{height}, {span:?}");
                    // A row of it back, each way: the first, past its
                    // first byte.
                    assert_eq!(narrow[0], PACKED);
                    let widths = &narrow[1..1 + widths(span.w)];
                    let mut from = narrow[1 + widths.len()..].to_vec();
                    from.resize(scratch.len() + 8, 0);
                    let (mut a, mut b) = (vec![0; span.w], vec![0; span.w]);
                    unpack_row_in(widths, &from, &mut scratch, &mut a, None, step);
                    // SAFETY: the processor has AVX2 and BMI2.
                    unsafe { unpack_row_wide(widths, &from, &mut scratch, &mut b, None, step) };
                    assert!(a == b && a == plane[rows.start * stride + span.x..][..span.w]);
                }
            }
        }
    }
}
