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
//! **The bytes.** A rectangle's rows are packed one at a time, plane by
//! plane: its luma rows and then, at 4:2:0, its chroma rows, half as many,
//! or, at 4:4:4, its U rows and then its V rows, as many. A row that is the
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
//! **The chroma at 4:4:4** is twice luma's samples, each plane packed apart
//! and otherwise. A sample is less the row above it smoothed,
//! `avg(avg(above_left, above_right), above)`, where `avg` rounds up: a
//! played picture's chroma is a smooth surface that rounding dithers
//! between two values, and the smoothed row rounded up sits on the upper,
//! leaving differences of 0 and -1. A row's ends take the sample above for
//! the neighbour they lack, one sample wide is less the one above alone,
//! and a rectangle's first row is predicted by its left, as luma's is.
//! Each block's header is then a whole byte rather than half of one, the
//! row's headers still all ahead of its blocks, one a block in order, and
//! then the blocks: its width in the high four bits, and in the low four a
//! bit for each of its eights, set where that eight is written a bit
//! narrower than the block, so that one wide difference no longer widens
//! the other 24; an eight the row does not reach has its bit clear. The
//! reader adds each difference to what the row above says, nothing waiting
//! on the sample to its left. Measured as luma's was
//! (`docs/video-performance.md`, *Lossless packing for a 4:4:4 agent
//! link*): a quarter of the DrivingPOV sample's chroma bytes at 1920×1080,
//! and of the ways measured the quickest, packed, sent and read, on 17 of
//! the 18 videos at 940 Mbit/s.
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
use crate::h264::{Format, Planes};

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
/// widths or its blocks' bytes, whichever are more, and every group at
/// eight bits.
fn most(width: usize) -> usize {
    1 + blocks(width) + groups(width) * GROUP
}

/// How a plane's rows are predicted and their blocks said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Predictor {
    /// From the samples to the left, above and above-left, the left one
    /// `step` back, and a block's width four bits: luma's, and 4:2:0
    /// chroma's, whose samples are U and V by turns.
    Gradient(usize),
    /// From the row above smoothed, and a block's width and its narrower
    /// eights a byte: a 4:4:4 chroma plane's.
    Smoothed,
}

/// How each plane of a picture in `format` is packed, in
/// [`Planes::split`]'s order.
fn predictors(format: Format) -> &'static [Predictor] {
    match format {
        Format::Nv12 => &[Predictor::Gradient(1), Predictor::Gradient(2)],
        Format::I444 => &[
            Predictor::Gradient(1),
            Predictor::Smoothed,
            Predictor::Smoothed,
        ],
    }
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

/// The mean of two samples, rounded up: `pavgb`'s.
#[inline(always)]
fn avg(a: u8, b: u8) -> u8 {
    ((u16::from(a) + u16::from(b) + 1) >> 1) as u8
}

/// What the row above says of a sample: the sample above and the mean of
/// its two neighbours, meaned, each mean rounded up; the sample above twice
/// over, as `(left + 2 above + right + 3) >> 2` all but always is.
#[inline(always)]
fn smoothed(left: u8, above: u8, right: u8) -> u8 {
    avg(avg(left, right), above)
}

/// A 4:4:4 chroma row's differences into as much of `out`: from the row
/// `up` smoothed, a row's ends taking the sample above for the neighbour
/// they lack; or for a rectangle's first row, which has none, from the
/// sample to the left, its first sample as it is.
#[inline(always)]
fn smooth_differences(row: &[u8], up: Option<&[u8]>, out: &mut [u8]) {
    let Some(up) = up else {
        differences(row, None, 1, out);
        return;
    };
    let width = row.len();
    if width == 1 {
        out[0] = row[0].wrapping_sub(up[0]);
        return;
    }
    out[0] = row[0].wrapping_sub(smoothed(up[0], up[0], up[1]));
    for ((((d, &x), &left), &right), &above) in out[1..width - 1]
        .iter_mut()
        .zip(&row[1..width - 1])
        .zip(&up[..width - 2])
        .zip(&up[2..])
        .zip(&up[1..width - 1])
    {
        *d = x.wrapping_sub(smoothed(left, above, right));
    }
    out[width - 1] =
        row[width - 1].wrapping_sub(smoothed(up[width - 2], up[width - 1], up[width - 1]));
}

/// A 4:4:4 chroma row's samples back from its differences, where they lie:
/// each added to what the row above says of it, none waiting on the sample
/// to its left; or a first row's running sum.
#[inline(always)]
fn smooth_samples(row: &mut [u8], up: Option<&[u8]>) {
    let Some(up) = up else {
        sums::<1>(row);
        return;
    };
    let width = row.len();
    if width == 1 {
        row[0] = row[0].wrapping_add(up[0]);
        return;
    }
    row[0] = row[0].wrapping_add(smoothed(up[0], up[0], up[1]));
    for (((d, &left), &right), &above) in row[1..width - 1]
        .iter_mut()
        .zip(&up[..width - 2])
        .zip(&up[2..])
        .zip(&up[1..width - 1])
    {
        *d = d.wrapping_add(smoothed(left, above, right));
    }
    row[width - 1] =
        row[width - 1].wrapping_add(smoothed(up[width - 2], up[width - 1], up[width - 1]));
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

/// The bits at and above the `n`th of every byte, for `n` up to seven.
const HIGH: [u64; 8] = {
    let mut high = [0; 8];
    let mut n = 0;
    while n < 8 {
        high[n] = ((0xFFu64 << n) & 0xFF) * 0x0101_0101_0101_0101;
        n += 1;
    }
    high
};

/// Which of a block's four eights of folded differences fit in a bit fewer
/// than the block's `bits`, which are some: a bit each, the first eight's
/// the lowest.
#[inline(always)]
fn narrower(folded: &[u8; BLOCK], bits: u32) -> u32 {
    let high = HIGH[(bits - 1) as usize];
    let mut flags = 0;
    for (n, group) in folded.as_chunks::<GROUP>().0.iter().enumerate() {
        flags |= u32::from(u64::from_le_bytes(*group) & high == 0) << n;
    }
    flags
}

/// A block's byte: its width in the high four bits and, in the low four, a
/// bit for each eight written a bit narrower; none past the row's `eights`.
#[inline(always)]
fn narrow_block(block: &[u8; BLOCK], folded: &mut [u8; BLOCK], eights: usize) -> (u32, u32) {
    let bits = fold(block, folded);
    let flags = if bits == 0 {
        0
    } else {
        narrower(folded, bits) & ((1 << eights) - 1)
    };
    (bits, flags)
}

/// A 4:4:4 chroma row's differences, whole blocks of them and zero past the
/// row's `groups`, packed: a byte a block into `header` and its eights into
/// `out`, which has room for eight bytes a group. How many bytes the eights
/// took.
#[inline(always)]
fn pack_narrow(differences: &[u8], groups: usize, header: &mut [u8], out: &mut [u8]) -> usize {
    let blocks = differences.as_chunks::<BLOCK>().0;
    let whole = groups / (BLOCK / GROUP);
    let mut at = 0;
    let mut folded = [0u8; BLOCK];
    for (block, head) in blocks[..whole].iter().zip(&mut *header) {
        let (bits, flags) = narrow_block(block, &mut folded, BLOCK / GROUP);
        *head = (bits << 4 | flags) as u8;
        if bits == 0 {
            continue;
        }
        for (n, group) in folded.as_chunks::<GROUP>().0.iter().enumerate() {
            at = write(group, bits - (flags >> n & 1), out, at);
        }
    }
    if let Some(block) = blocks.get(whole) {
        let eights = groups % (BLOCK / GROUP);
        let (bits, flags) = narrow_block(block, &mut folded, eights);
        header[whole] = (bits << 4 | flags) as u8;
        if bits > 0 {
            for (n, group) in folded.as_chunks::<GROUP>().0[..eights].iter().enumerate() {
                at = write(group, bits - (flags >> n & 1), out, at);
            }
        }
    }
    at
}

/// How many bytes the eights of a 4:4:4 chroma row of `groups` groups are,
/// by its blocks' bytes: an error for a width past eight bits, an eight
/// narrower than none, or one past the row.
fn packed_narrow(header: &[u8], groups: usize) -> anyhow::Result<usize> {
    let short = groups % (BLOCK / GROUP);
    let mut bytes = 0;
    let mut bad = false;
    for (n, &head) in header.iter().enumerate() {
        let (bits, flags) = (u32::from(head >> 4), u32::from(head & 15));
        // Every eight of a whole block, or as many as the row reaches into.
        let eights = if n + 1 == header.len() && short > 0 {
            short
        } else {
            BLOCK / GROUP
        };
        if bits > 8 || (bits == 0 && flags != 0) || flags >> eights != 0 {
            bad = true;
            continue;
        }
        bytes += bits as usize * eights - flags.count_ones() as usize;
    }
    anyhow::ensure!(!bad, "a packed row's blocks say widths none has");
    Ok(bytes)
}

/// A 4:4:4 chroma row's differences from its blocks' bytes, which
/// [`packed_narrow`] took, and its eights at the start of `from`, which has
/// a word to read past them: into whole blocks of `differences`, the row's
/// `groups` and no more, what is past them in a short last block left as
/// it was.
#[inline(always)]
fn unpack_narrow(header: &[u8], from: &[u8], groups: usize, differences: &mut [u8]) {
    let (whole, last) = differences
        .as_chunks_mut::<BLOCK>()
        .0
        .split_at_mut(groups / (BLOCK / GROUP));
    let mut at = 0;
    for (block, &head) in whole.iter_mut().zip(header) {
        let (bits, flags) = (u32::from(head >> 4), u32::from(head & 15));
        if bits == 0 {
            block.fill(0);
            continue;
        }
        for (n, group) in block.as_chunks_mut::<GROUP>().0.iter_mut().enumerate() {
            at = read(group, bits - (flags >> n & 1), from, at);
        }
    }
    if let Some(block) = last.first_mut() {
        let head = header[whole.len()];
        let (bits, flags) = (u32::from(head >> 4), u32::from(head & 15));
        let short = groups % (BLOCK / GROUP);
        if bits == 0 {
            block[..short * GROUP].fill(0);
            return;
        }
        for (n, group) in block.as_chunks_mut::<GROUP>().0[..short]
            .iter_mut()
            .enumerate()
        {
            at = read(group, bits - (flags >> n & 1), from, at);
        }
    }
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

/// The rows `rows` of `plane`, `width` samples of each from `x`, packed by
/// `predictor` into `out`, which has room for the most they pack to: how
/// many bytes they took. `scratch` is a row's blocks, zero past its `width`.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn pack_rows_in(
    plane: &[u8],
    stride: usize,
    x: usize,
    width: usize,
    rows: Range<usize>,
    predictor: Predictor,
    scratch: &mut [u8],
    out: &mut [u8],
) -> usize {
    let groups = groups(width);
    let head = match predictor {
        Predictor::Gradient(_) => widths(width),
        Predictor::Smoothed => blocks(width),
    };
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
        let (header, blocks) = out[at + 1..][..head + groups * GROUP].split_at_mut(head);
        at += 1 + head;
        at += match predictor {
            Predictor::Gradient(step) => {
                header.fill(0);
                differences(samples, up, step, scratch);
                pack(scratch, groups, header, blocks)
            }
            Predictor::Smoothed => {
                smooth_differences(samples, up, scratch);
                pack_narrow(scratch, groups, header, blocks)
            }
        };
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
    predictor: Predictor,
    scratch: &mut [u8],
    out: &mut [u8],
) -> usize {
    pack_rows_in(plane, stride, x, width, rows, predictor, scratch, out)
}

/// A row unpacked by `predictor` into `row`, where it lies in its plane
/// below `up`, from its `header`, its widths or its blocks' bytes, and its
/// blocks at the start of `from`: straight into it where it is whole
/// blocks of the gradient's, and by way of `scratch`, its blocks,
/// otherwise.
#[inline(always)]
fn unpack_row_in(
    header: &[u8],
    from: &[u8],
    scratch: &mut [u8],
    row: &mut [u8],
    up: Option<&[u8]>,
    predictor: Predictor,
) {
    let width = row.len();
    match predictor {
        Predictor::Gradient(step) => {
            if width.is_multiple_of(BLOCK) {
                unpack(header, from, row);
            } else {
                unpack_short(header, from, groups(width), scratch);
                row.copy_from_slice(&scratch[..width]);
            }
            samples(row, up, step);
        }
        Predictor::Smoothed => {
            if width.is_multiple_of(BLOCK) {
                unpack_narrow(header, from, groups(width), row);
            } else {
                unpack_narrow(header, from, groups(width), scratch);
                row.copy_from_slice(&scratch[..width]);
            }
            smooth_samples(row, up);
        }
    }
}

/// [`unpack_row_in`] for a processor with AVX2 and BMI2.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,bmi2")]
fn unpack_row_wide(
    header: &[u8],
    from: &[u8],
    scratch: &mut [u8],
    row: &mut [u8],
    up: Option<&[u8]>,
    predictor: Predictor,
) {
    unpack_row_in(header, from, scratch, row, up, predictor);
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
    /// luma rows and then its chroma rows, each plane's: where they are in
    /// [`Self::bytes`].
    pub fn rows(&mut self, span: &Span, planes: &Planes) -> Range<usize> {
        let start = self.len;
        let stride = planes.stride;
        self.scratch.clear();
        self.scratch.resize(blocks(span.w) * BLOCK, 0);
        for ((plane, rows), &predictor) in planes
            .split()
            .into_iter()
            .zip(span.plane_rows(planes.format))
            .zip(predictors(planes.format))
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
                        predictor,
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
                predictor,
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
        let (stride, format) = (planes.stride, planes.format);
        let (count, width, groups) = (blocks(span.w), span.w, groups(span.w));
        self.scratch.resize(count * BLOCK, 0);
        // A word past the most a row's blocks are, for the last half's read.
        self.blocks.resize(count * BLOCK + 8, 0);
        #[cfg(target_arch = "x86_64")]
        let wide = wide();
        let mut read = 0;
        for ((plane, rows), &predictor) in planes
            .split_mut()
            .into_iter()
            .zip(span.plane_rows(format))
            .zip(predictors(format))
        {
            self.widths.resize(
                match predictor {
                    Predictor::Gradient(_) => widths(width),
                    Predictor::Smoothed => count,
                },
                0,
            );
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
                let bytes = match predictor {
                    Predictor::Gradient(_) => packed(&self.widths, groups)?,
                    Predictor::Smoothed => packed_narrow(&self.widths, groups)?,
                };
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
                            predictor,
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
                    predictor,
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

    /// The rectangle that is the whole of `planes`' coded picture.
    fn whole(planes: &Planes) -> Span {
        Span {
            x: 0,
            y: 0,
            w: planes.coded.0,
            h: planes.coded.1,
        }
    }

    /// Every plane's rows of `planes` set by `fill`, from a sample's column
    /// and row and the plane's count of rows.
    fn fill(planes: &mut Planes, mut fill: impl FnMut(usize, usize, usize) -> u8) {
        let (stride, w) = (planes.stride, planes.coded.0);
        let rows = whole(planes).plane_rows(planes.format);
        for (plane, rows) in planes.split_mut().into_iter().zip(rows) {
            let count = rows.len();
            for row in rows {
                for (x, sample) in plane[row * stride..][..w].iter_mut().enumerate() {
                    *sample = fill(x, row, count);
                }
            }
        }
    }

    /// A picture with something of everything a screen shows: flat, a ramp,
    /// a ramp with noise on it, and noise, a quarter of each plane's rows
    /// each.
    fn picture(format: Format, width: u16, height: u16, seed: u32) -> Planes {
        let mut planes = Planes::new(format, width, height);
        let mut next = noise(seed);
        fill(&mut planes, |x, row, rows| match row * 4 / rows.max(1) {
            0 => 37,
            1 => (x + row) as u8,
            2 => ((x / 3 + row) as u8).wrapping_add((next() % 5) as u8),
            _ => next() as u8,
        });
        planes
    }

    /// The pictures the tests are run on: at 4:2:0 of even sides and odd, as
    /// wide as their planes' stride and not, and two samples a side; and at
    /// 4:4:4 the same and one a side.
    fn pictures() -> Vec<(Format, u16, u16)> {
        let sizes = [(149, 89), (128, 70), (16, 2), (2, 2), (1920, 64), (333, 35)];
        let mut all: Vec<_> = sizes.iter().map(|&(w, h)| (Format::Nv12, w, h)).collect();
        all.extend(sizes.iter().map(|&(w, h)| (Format::I444, w, h)));
        all.push((Format::I444, 1, 1));
        all
    }

    /// The rectangles a picture is tried on: the whole of it, its last
    /// macroblock column and row, which an odd picture leaves short, a
    /// rectangle inside, and its smallest; at 4:4:4 a rectangle of odd
    /// numbers too.
    fn spans(format: Format, (w, h): (usize, usize)) -> Vec<Span> {
        let least = match format {
            Format::Nv12 => 2,
            Format::I444 => 1,
        };
        let mut spans = vec![
            Span { x: 0, y: 0, w, h },
            Span {
                x: 0,
                y: 0,
                w: least,
                h: least,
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
            if format == Format::I444 {
                spans.push(Span {
                    x: 3,
                    y: 5,
                    w: 41,
                    h: 33,
                });
            }
        }
        spans
    }

    /// A reader of packed rows written from the format's words alone, a bit
    /// at a time, which shares nothing with the coder: the independent
    /// decoder the packer is held to.
    fn read_naively(span: &Span, bytes: &[u8], planes: &mut Planes) -> usize {
        let (stride, format) = (planes.stride, planes.format);
        let mut at = 0;
        // Each plane's step to the left, and whether its rows are predicted
        // from the row above smoothed, each block a byte of its own.
        let kinds: &[(usize, bool)] = match format {
            Format::Nv12 => &[(1, false), (2, false)],
            Format::I444 => &[(1, false), (1, true), (1, true)],
        };
        for ((plane, rows), &(step, smooth)) in planes
            .split_mut()
            .into_iter()
            .zip(span.plane_rows(format))
            .zip(kinds)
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
                // A block's width and which of its eights are a bit
                // narrower: four bits a block, or a byte.
                let header = &bytes[at..at + if smooth { count } else { count.div_ceil(2) }];
                at += header.len();
                let mut differences = Vec::new();
                for block in 0..count {
                    let (bits, narrow) = if smooth {
                        (usize::from(header[block] >> 4), header[block] & 15)
                    } else {
                        let pair = header[block / 2];
                        (
                            usize::from(if block % 2 == 0 { pair >> 4 } else { pair & 15 }),
                            0,
                        )
                    };
                    // Four numbers of eight differences, or as many as the
                    // row reaches into where the block is its last.
                    let numbers = (span.w - block * 32).min(32).div_ceil(8);
                    for n in 0..numbers {
                        let bits = bits - usize::from(narrow >> n & 1);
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
                let sample = |plane: &[u8], row: usize, i: usize| {
                    i32::from(plane[row * stride + span.x + i])
                };
                for i in 0..span.w {
                    let first = row == rows.start;
                    let predicted = if smooth && !first {
                        // The mean, rounded up, of the sample above and of
                        // its neighbours' mean, rounded up, a row's ends
                        // taking the sample above for the one they lack.
                        let above = sample(plane, row - 1, i);
                        let left = if i > 0 {
                            sample(plane, row - 1, i - 1)
                        } else {
                            above
                        };
                        let right = if i + 1 < span.w {
                            sample(plane, row - 1, i + 1)
                        } else {
                            above
                        };
                        ((left + right + 1) / 2 + above + 1) / 2
                    } else {
                        let left = if i >= step {
                            sample(plane, row, i - step)
                        } else {
                            0
                        };
                        let above = if first { 0 } else { sample(plane, row - 1, i) };
                        let corner = if first || i < step {
                            0
                        } else {
                            sample(plane, row - 1, i - step)
                        };
                        left + above - corner
                    };
                    plane[row * stride + span.x + i] =
                        (differences[i] + predicted).rem_euclid(256) as u8;
                }
            }
        }
        at
    }

    /// The rows of `span` as they lie in `planes`.
    fn rows_of(span: &Span, planes: &Planes) -> Vec<u8> {
        let mut rows = Vec::new();
        for (plane, range) in planes
            .split()
            .into_iter()
            .zip(span.plane_rows(planes.format))
        {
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
        let mut planes = Planes::new(Format::Nv12, 16, 4);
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

    /// The same at 4:4:4, where each chroma plane is predicted from the row
    /// above smoothed and a block is a byte: a flat luma, its first sample
    /// at eight bits and the rows after it the row above; a U plane whose
    /// first row is dithered between 133 and 134, by its left at eight bits
    /// and its second eight at seven; below it the dither turned about,
    /// which the row above smoothed says is 134 throughout, so a bit a
    /// sample, but for its last, 135, which is one more, so that its first
    /// eight is written a bit narrower than its block; and a row of 134
    /// under it, all but its last as predicted, its first eight no bits. A
    /// grey V plane is its first sample and a row above twice.
    #[test]
    fn a_rectangle_at_444_packs_to_these_bytes() {
        let mut planes = Planes::new(Format::I444, 16, 3);
        let stride = planes.stride;
        for row in 0..3 {
            planes.y[row * stride..][..16].fill(100);
        }
        {
            let mut split = planes.split_mut();
            let u = &mut split[1];
            for x in 0..16 {
                u[x] = if x % 2 == 0 { 133 } else { 134 };
                u[stride + x] = if x % 2 == 0 { 134 } else { 133 };
            }
            u[stride + 15] = 135;
            u[2 * stride..][..16].fill(134);
        }
        let span = Span {
            x: 0,
            y: 0,
            w: 16,
            h: 3,
        };
        let mut packed = Packed::default();
        let mut expected = vec![0, 0x80, 200];
        expected.extend_from_slice(&[0; 15]);
        expected.extend_from_slice(&[1, 1]);
        expected.extend_from_slice(&[0, 0x82, 0xF5, 2, 1, 2, 1, 2, 1, 2]);
        expected.extend_from_slice(&[0x01, 0x41, 0x40, 0x10, 0x10, 0x04, 0x04]);
        expected.extend_from_slice(&[0, 0x21, 0xAA, 0x44, 0x84]);
        expected.extend_from_slice(&[0, 0x11, 0x80]);
        expected.extend_from_slice(&[0, 0x82, 0xFF]);
        expected.extend_from_slice(&[0; 14]);
        expected.extend_from_slice(&[1, 1]);
        assert_eq!(packed.rows(&span, &planes), 0..expected.len());
        assert_eq!(packed.bytes(), expected);
        let mut back = Planes::new(Format::I444, 16, 3);
        let mut from = packed.bytes();
        Unpacker::default()
            .read_rows(&span, &mut from, &mut back)
            .unwrap();
        assert_eq!(rows_of(&span, &back), rows_of(&span, &planes));
    }

    /// What is packed comes back sample for sample, by the agent's reader
    /// and by one written from the format's words alone, for every picture
    /// and rectangle of [`pictures`] and [`spans`]; and a rectangle packed
    /// after another starts where that one ended. So do rows copied as they
    /// are, a byte and the samples each.
    #[test]
    fn what_is_packed_comes_back() {
        for ((format, width, height), copying) in pictures()
            .into_iter()
            .flat_map(|picture| [(picture, false), (picture, true)])
        {
            let seed = u32::from(width) * 31 + u32::from(height);
            let planes = picture(format, width, height, seed);
            let mut packed = if copying {
                Packed::copying()
            } else {
                Packed::default()
            };
            let mut unpacker = Unpacker::default();
            for span in spans(format, planes.coded) {
                let before = packed.bytes().len();
                let range = packed.rows(&span, &planes);
                assert_eq!(range.start, before);
                assert_eq!(range.end, packed.bytes().len());
                let bytes = &packed.bytes()[range];
                if copying {
                    let rows: usize = span.plane_rows(format).iter().map(Range::len).sum();
                    assert_eq!(bytes.len(), rows * (1 + span.w));
                    assert!(bytes.iter().step_by(1 + span.w).all(|&b| b == COPIED));
                }
                for naive in [false, true] {
                    // Over a picture that is another everywhere.
                    let mut back = picture(format, width, height, 99);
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
                        "{format:?} {width}x{height}, {span:?}, copying {copying}, naive {naive}: another picture came back"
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
        for format in [Format::Nv12, Format::I444] {
            for (width, height) in [(149, 89), (128, 70)] {
                let mut planes = picture(format, width, height, 5);
                let (stride, (w, h)) = (planes.stride, planes.coded);
                let rows = whole(&planes).plane_rows(format);
                for (plane, rows) in planes.split_mut().into_iter().zip(rows) {
                    plane[..4 * stride].fill(0);
                    for row in (4..rows.end).filter(|row| row % 4 != 0) {
                        plane.copy_within((row - 1) * stride..(row - 1) * stride + w, row * stride);
                    }
                }
                let mut all = spans(format, (w, h));
                // Its first luma row is the picture's row 17 again, and its
                // first chroma row the picture's row 8 at 4:2:0 and 17 at
                // 4:4:4.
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
                    let groups = groups(span.w);
                    let mut at = 0;
                    for ((plane, rows), &predictor) in planes
                        .split()
                        .into_iter()
                        .zip(span.plane_rows(format))
                        .zip(predictors(format))
                    {
                        for row in rows.clone() {
                            let samples = |row: usize| &plane[row * stride + span.x..][..span.w];
                            let again = row > rows.start && samples(row) == samples(row - 1);
                            assert_eq!(
                                bytes[at],
                                u8::from(again),
                                "{format:?} {width}x{height}, {span:?}, row {row}"
                            );
                            at += 1;
                            if again {
                                continue;
                            }
                            at += match predictor {
                                Predictor::Gradient(_) => {
                                    let head = widths(span.w);
                                    head + super::packed(&bytes[at..at + head], groups).unwrap()
                                }
                                Predictor::Smoothed => {
                                    let head = blocks(span.w);
                                    head + packed_narrow(&bytes[at..at + head], groups).unwrap()
                                }
                            };
                        }
                    }
                    assert_eq!(at, bytes.len());
                    for naive in [false, true] {
                        let mut back = picture(format, width, height, 99);
                        if naive {
                            read_naively(&span, bytes, &mut back);
                        } else {
                            let mut from = bytes;
                            unpacker.read_rows(&span, &mut from, &mut back).unwrap();
                            assert!(from.is_empty());
                        }
                        assert!(
                            rows_of(&span, &back) == rows_of(&span, &planes),
                            "{format:?} {width}x{height}, {span:?}, naive {naive}: another picture came back"
                        );
                    }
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
        let packs = |fill_with: &dyn Fn(usize, usize) -> u8| {
            let mut planes = Planes::new(Format::Nv12, width as u16, height as u16);
            fill(&mut planes, |x, row, _| fill_with(x, row));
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
    /// nothing is read past a row's own bytes. At 4:4:4 a chroma block's
    /// byte is refused where it says a width past eight, an eight narrower
    /// than a block of none, or one past the row.
    #[test]
    fn bytes_that_are_no_packed_row_are_refused() {
        let span = Span {
            x: 0,
            y: 0,
            w: 80,
            h: 2,
        };
        let planes = picture(Format::Nv12, 80, 2, 3);
        let mut packed = Packed::default();
        let range = packed.rows(&span, &planes);
        let good = packed.bytes()[range].to_vec();
        let read = |bytes: &[u8]| {
            let mut from = bytes;
            Unpacker::default().read_rows(&span, &mut from, &mut Planes::new(Format::Nv12, 80, 2))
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

        // A U row of 80 at 4:4:4, all 40: three blocks, the last of them two
        // eights, the first its first sample at seven bits and its other
        // three eights at none.
        let mut planes = Planes::new(Format::I444, 80, 1);
        planes.split_mut()[1][..80].fill(40);
        let span = Span {
            x: 0,
            y: 0,
            w: 80,
            h: 1,
        };
        let mut packed = Packed::default();
        let range = packed.rows(&span, &planes);
        let good = packed.bytes()[range].to_vec();
        // Past the luma row, its first byte, its widths and its blocks, and
        // the U row's first byte: its three blocks' bytes.
        let at = 1 + widths(80) + super::packed(&good[1..1 + widths(80)], groups(80)).unwrap() + 1;
        assert_eq!(good[at..at + 3], [0x7E, 0x00, 0x00]);
        let read = |bytes: &[u8]| {
            let mut from = bytes;
            Unpacker::default().read_rows(&span, &mut from, &mut Planes::new(Format::I444, 80, 1))
        };
        assert_eq!(read(&good).unwrap(), good.len());
        for (block, head) in [(0, 0x90), (1, 0x01), (2, 0x04), (2, 0x14)] {
            let mut bad = good.clone();
            bad[at + block] = head;
            let why = format!("{:#}", read(&bad).unwrap_err());
            assert!(why.contains("widths none has"), "{head:#x}: {why}");
        }
    }

    /// The copy for AVX2 and BMI2 packs to the baseline's bytes and unpacks
    /// them to its samples, by each predictor.
    #[cfg(target_arch = "x86_64")]
    #[test]
    fn the_wide_copy_codes_the_same() {
        if !wide() {
            eprintln!("no AVX2 and BMI2 here: the copy is not run");
            return;
        }
        for (format, width, height) in pictures() {
            let planes = picture(format, width, height, 11);
            let stride = planes.stride;
            for span in spans(format, planes.coded) {
                for ((plane, rows), &predictor) in planes
                    .split()
                    .into_iter()
                    .zip(span.plane_rows(format))
                    .zip(predictors(format))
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
                        predictor,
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
                            predictor,
                            &mut scratch,
                            &mut wide,
                        )
                    };
                    assert_eq!(took, took_wide);
                    assert!(
                        narrow[..took] == wide[..took],
                        "{format:?} {width}x{height}, {span:?}"
                    );
                    // A row of it back, each way: the first, past its
                    // first byte.
                    assert_eq!(narrow[0], PACKED);
                    let head = match predictor {
                        Predictor::Gradient(_) => widths(span.w),
                        Predictor::Smoothed => blocks(span.w),
                    };
                    let header = &narrow[1..1 + head];
                    let mut from = narrow[1 + head..].to_vec();
                    from.resize(scratch.len() + 8, 0);
                    let (mut a, mut b) = (vec![0; span.w], vec![0; span.w]);
                    unpack_row_in(header, &from, &mut scratch, &mut a, None, predictor);
                    // SAFETY: the processor has AVX2 and BMI2.
                    unsafe {
                        unpack_row_wide(header, &from, &mut scratch, &mut b, None, predictor)
                    };
                    assert!(a == b && a == plane[rows.start * stride + span.x..][..span.w]);
                }
            }
        }
    }
}
