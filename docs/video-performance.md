# The video's encoder: libx264 through its own API

Measured on 2026-10-29, when the video stream's quantizer came to walk frame
by frame ([The video encoding](architecture.md#the-video-encoding)) and
libx264 came to be reached through its own API rather than libavcodec's
wrapper, which fixes the quantizer when it opens. The question was what the
switch costs the processor, at the same quantizer; the hardware's encoder is
the GPU's, and its cost to the processor is the conversion and the copy onto
its surface, which did not change. Its preset and motion search came later
([The preset and the search](#the-preset-and-the-search)). Since 2026-11-12
it is set for the processor's time ahead of the bytes
([The processor ahead of the bytes](#the-processor-ahead-of-the-bytes)),
and the processor times measured before that day, libx264's on more than
one thread, read low ([The clock](#the-clock)). What the hardware's encoder
sends beside it is [The hardware beside libx264](#the-hardware-beside-libx264),
and what the encoding agent's link costs is
[The encoding agent's link](#the-encoding-agents-link). HEVC at 4:4:4
from libx265 was measured against the progressive tiles and not taken
([HEVC at 4:4:4 in software](#hevc-at-444-in-software)), and VP9 at 4:4:4
from libvpx against them too, its settings and its walk, and not taken
beside the three planes below
([VP9 at 4:4:4 in software](#vp9-at-444-in-software)). What H.264 at
4:4:4 in three planes costs and sends, by libx264 and by the hardware, is
[H.264 at 4:4:4 in three planes](#h264-at-444-in-three-planes), and
libx264's beside the progressive tiles over whole sessions is
[Beside the progressive tiles, whole sessions](#beside-the-progressive-tiles-whole-sessions). What hardware
encoders of HEVC at 4:4:4 code, a Mac's and NVIDIA's, and whether each
machine decodes the other's, is
[HEVC at 4:4:4 in hardware](#hevc-at-444-in-hardware), and whether a
Mac's codes the one shape hevc-wasm decodes in the page is
[HEVC at 4:4:4 in hevc-wasm's shape](#hevc-at-444-in-hevc-wasms-shape).

The video, the window, the walk and the mixed of every section here are of
the clip the samples had until 2026-12-01, explosions on black and about 60% black
itself, the artifacts' `frame-captures/explosions/` and
`frame-samples/explosions/`: its figures stay as what they were measured
on. They were captured again that day from a street driven down in
daylight, with nothing black in it, and the one table measured on those so
far is the packing's, in
[The encoding agent's link](#the-encoding-agents-link).

**How.** lab1 (8 vCPUs of an AMD EPYC Rome, 4 cores with 2 threads each,
16 GB), idle and alone, swap off, libx264 by `--libx264`, so the encoder had
6 threads. Each sample is 120 frames of `frame-samples` (the 2026-10-29
recut): browser, drag, terminal and video at 1920x1080, 2880x1800@2 and
3840x2160@2. Each run alternated the two builds on every sample, twice:
`motion-bench` for the CPU time a frame of `WLSV`, held at wlshare's dial
(90, QP 18), and of the tiles picture, held; and `walk-sim` at 1000 Mbit/s,
where the walk stays at the ceiling, for the wall time of each encode. The
builds are 0.0.107 (`9125621`), libavcodec's wrapper at a constant QP 18;
`a6ac7e1`, x264's API under CRF with every picture's QP forced; and the same
with a constant quantizer whose I/P and P/B ratios are 512, so that its
bounds take any forced quantizer, which was not kept. The figures are each
build's mean over the two rounds; 0.0.107's moved by up to 15% between the
two runs, so a build is compared with the 0.0.107 of its own run alone. The
runs, their logs and the script are in the artifacts'
`bench/x264-api-20261029/`.

**What it showed.** At the same quantizer, the same quality — the page's
mean squared error over the run within a tenth, the terminal's the most
off, 0.42 to 0.50 at 2880x1800, its first picture at QP 18 where 0.0.107's
constant quantizer coded an I picture three finer — and on every sample but
browser and drag about the same bytes. CRF took 4–23% more of
the processor a frame than 0.0.107, its wall time within a millisecond
either way, and coded a dragged window in a fifth of the bytes and the
browser in 8% fewer: it has x264 make the half-size picture its rate is
estimated on and search it for motion, which seeds the full search, and
`ultrafast`'s own search does not follow a window dragged far in a frame.
The constant quantizer took 0.0.107's processor time or less — 25% less at
most, 5% more at worst — with 0.0.107's bytes, a 4K drag's 14% more: what x264's API saves is
libavcodec's copy of every picture. CRF was kept: a 4K drag at 30 frames a
second is about 3 Mbit/s with it and 18 without, which the walk would pay
for in quality on a link short of them. That was `ultrafast`'s search; once
the search reached 128 pixels a drag no longer needed the half-size
picture's motion to start from, and the constant quantizer came back
([below](#the-encoders-settings-again)). The tiles' regions are the same
encoder; their cost moved with `WLSV`'s, less, since most of a tiles
picture's time is its PNGs.

Further down the walk the bytes fall and the processor time stays, or falls
where the picture moves all over: a frame of video at 4K took 43 ms at 90,
37 at 50 and 34 at 20.

### 0.0.107 against CRF

| Sample | CPU ms a frame | p95 | wall ms, median (p95) | KB a frame | Tiles' CPU ms a frame |
|---|---|---|---|---|---|
| `browser-1920x1080` | 10.7 → 12.2 (+15%) | 12.5 → 13.9 | 3.4 (3.9) → 4.0 (4.5) | 174.2 → 159.2 | 5.6 → 5.8 (+3%) |
| `browser-2880x1800@2` | 23.7 → 26.8 (+13%) | 27.2 → 30.4 | 8.3 (9.0) → 8.7 (10.0) | 354.5 → 315.9 | 15.6 → 16.1 (+3%) |
| `browser-3840x2160@2` | 34.1 → 40.1 (+17%) | 39.2 → 45.5 | 13.6 (15.2) → 13.0 (14.7) | 434.0 → 401.5 | 30.0 → 30.5 (+1%) |
| `drag-1920x1080` | 6.8 → 7.7 (+13%) | 7.6 → 8.4 | 1.9 (2.2) → 2.4 (2.8) | 21.6 → 4.1 | 1.8 → 1.8 (+1%) |
| `drag-2880x1800@2` | 16.6 → 17.2 (+4%) | 20.5 → 19.4 | 5.2 (6.2) → 5.7 (6.7) | 113.1 → 20.6 | 10.8 → 10.8 (+0%) |
| `drag-3840x2160@2` | 22.5 → 25.4 (+13%) | 26.1 → 27.2 | 9.5 (15.8) → 8.2 (9.7) | 74.8 → 12.0 | 7.5 → 7.5 (-0%) |
| `terminal-1920x1080` | 5.8 → 6.5 (+13%) | 6.8 → 7.6 | 1.3 (1.7) → 1.7 (2.1) | 5.0 → 4.9 | 0.3 → 0.3 (-2%) |
| `terminal-2880x1800@2` | 13.0 → 13.1 (+1%) | 16.0 → 15.7 | 3.1 (4.2) → 3.6 (4.4) | 11.9 → 11.3 | 1.1 → 1.1 (+2%) |
| `terminal-3840x2160@2` | 18.6 → 20.9 (+12%) | 21.9 → 23.6 | 6.7 (8.5) → 5.8 (7.3) | 14.5 → 14.3 | 1.4 → 1.4 (+1%) |
| `video-1920x1080` | 11.4 → 12.3 (+8%) | 12.7 → 14.7 | 3.2 (3.7) → 3.8 (4.6) | 82.6 → 82.4 | 12.4 → 12.8 (+3%) |
| `video-2880x1800@2` | 24.6 → 29.0 (+18%) | 29.4 → 35.1 | 9.1 (10.2) → 9.4 (10.6) | 179.4 → 178.8 | 29.5 → 31.9 (+8%) |
| `video-3840x2160@2` | 35.0 → 43.0 (+23%) | 43.9 → 50.6 | 14.8 (17.0) → 13.8 (16.5) | 202.1 → 201.1 | 39.3 → 44.3 (+13%) |

### 0.0.107 against constant QP

| Sample | CPU ms a frame | p95 | wall ms, median (p95) | KB a frame | Tiles' CPU ms a frame |
|---|---|---|---|---|---|
| `browser-1920x1080` | 12.6 → 11.6 (-8%) | 14.4 → 13.7 | 3.8 (4.5) → 3.4 (3.8) | 174.2 → 172.5 | 6.4 → 6.3 (-2%) |
| `browser-2880x1800@2` | 28.2 → 24.6 (-13%) | 32.8 → 29.8 | 10.0 (11.1) → 7.7 (8.9) | 354.5 → 355.9 | 17.3 → 16.7 (-4%) |
| `browser-3840x2160@2` | 35.9 → 35.2 (-2%) | 42.1 → 41.5 | 15.3 (16.6) → 11.2 (12.9) | 434.0 → 433.7 | 31.2 → 30.8 (-1%) |
| `drag-1920x1080` | 7.3 → 7.6 (+5%) | 8.6 → 8.7 | 2.4 (2.7) → 1.9 (2.3) | 21.6 → 21.5 | 1.8 → 1.8 (+0%) |
| `drag-2880x1800@2` | 18.0 → 16.6 (-8%) | 21.2 → 18.6 | 5.6 (6.8) → 5.0 (6.1) | 113.1 → 114.6 | 11.4 → 11.3 (-1%) |
| `drag-3840x2160@2` | 24.7 → 21.7 (-12%) | 28.2 → 24.7 | 10.2 (11.7) → 6.0 (7.8) | 74.8 → 85.3 | 7.7 → 7.6 (-1%) |
| `terminal-1920x1080` | 6.3 → 5.9 (-7%) | 7.0 → 6.2 | 1.4 (1.6) → 1.2 (1.4) | 5.0 → 4.9 | 0.4 → 0.4 (-3%) |
| `terminal-2880x1800@2` | 14.8 → 12.1 (-18%) | 16.9 → 14.2 | 3.3 (4.8) → 2.7 (3.2) | 11.9 → 11.7 | 1.1 → 1.1 (+1%) |
| `terminal-3840x2160@2` | 21.6 → 16.2 (-25%) | 23.4 → 19.6 | 7.2 (8.5) → 3.9 (4.5) | 14.5 → 14.3 | 1.4 → 1.4 (-2%) |
| `video-1920x1080` | 10.7 → 9.8 (-8%) | 12.5 → 11.7 | 3.3 (3.7) → 2.9 (3.3) | 82.6 → 82.6 | 11.6 → 11.2 (-4%) |
| `video-2880x1800@2` | 24.6 → 23.7 (-4%) | 28.9 → 28.6 | 9.1 (10.5) → 7.6 (8.8) | 179.4 → 179.4 | 28.8 → 28.0 (-3%) |
| `video-3840x2160@2` | 36.7 → 34.2 (-7%) | 43.5 → 40.9 | 14.6 (16.6) → 11.0 (12.8) | 202.1 → 202.1 | 41.0 → 39.1 (-5%) |

### CRF down the walk

| Sample | at 90 (QP 18) | at 50 (QP 28) | at 20 (QP 35) |
|---|---|---|---|
| `browser-1920x1080` | 12.2 ms, 159.2 KB | 12.2 ms, 107.3 KB | 12.6 ms, 71.0 KB |
| `browser-2880x1800@2` | 26.8 ms, 315.9 KB | 27.3 ms, 209.2 KB | 27.3 ms, 142.1 KB |
| `browser-3840x2160@2` | 40.1 ms, 401.5 KB | 41.7 ms, 273.1 KB | 41.5 ms, 185.7 KB |
| `drag-1920x1080` | 7.7 ms, 4.1 KB | 7.8 ms, 2.8 KB | 7.5 ms, 2.3 KB |
| `drag-2880x1800@2` | 17.2 ms, 20.6 KB | 18.1 ms, 12.9 KB | 17.7 ms, 9.7 KB |
| `drag-3840x2160@2` | 25.4 ms, 12.0 KB | 25.7 ms, 9.8 KB | 26.1 ms, 7.2 KB |
| `terminal-1920x1080` | 6.5 ms, 4.9 KB | 6.1 ms, 3.4 KB | 6.3 ms, 2.3 KB |
| `terminal-2880x1800@2` | 13.1 ms, 11.3 KB | 13.1 ms, 7.7 KB | 13.4 ms, 5.5 KB |
| `terminal-3840x2160@2` | 20.9 ms, 14.3 KB | 20.1 ms, 9.6 KB | 19.8 ms, 6.6 KB |
| `video-1920x1080` | 12.3 ms, 82.4 KB | 11.2 ms, 26.9 KB | 10.1 ms, 9.8 KB |
| `video-2880x1800@2` | 29.0 ms, 178.8 KB | 25.9 ms, 56.5 KB | 23.3 ms, 20.7 KB |
| `video-3840x2160@2` | 43.0 ms, 201.1 KB | 37.3 ms, 66.1 KB | 33.6 ms, 25.4 KB |

### The walk on the hardware

`walk-sim` over the `video-1280x800` capture on testdesktop2, its UHD 630's
low-power encoder coding every frame, each encode's time fixed at 5 ms
(`--encode 5`) so that the walk followed the link and the hardware's bytes
alone. On 50 Mbit/s the walk stood at the ceiling: 120 frames, every one at
90. On 3 Mbit/s it walked the running stream down, 90 to 70 to 50, the
quantizer moving between frames with no keyframe but the first: 70 frames,
26 at 90, 7 at 70 and 37 at 50.

## The preset and the search

Measured on 2026-11-03 on lab1 (8 vCPUs of an AMD EPYC Rome, the instance
rebuilt that day), idle and alone, swap off. The question was which of
libx264's presets and motion searches sends the fewest bytes for the
processor's time, with the daemon's rate control held: CRF, every picture's
QP forced. `ultrafast`'s diamond search reaches 16 pixels from its
prediction, and the half-size search CRF seeds it with follows a window
dragged but not a page scrolled.

**How.** Debian trixie's `x264` 0.164.3108 command line, 6 threads, sliced,
`zerolatency`, no B-frames, a keyframe only at the start, each picture's QP
forced by a qpfile under `--crf`, which is `i_qpplus1` under CRF. Each sample
is `frame-samples`' 120 frames (uncover's 48–49), each captured frame once,
converted to 4:2:0 as the daemon converts: terminal, uncover, drag, browser
and video at 1920x1080, 2880x1800@2 and 3840x2160@2. Every setting at QP 18,
22, 26, 30 and 35, twice, the lower CPU time kept; each stream decoded by
FFmpeg against its source, PSNR of Y, U and V weighted 6:1:1. Bytes at equal
PSNR is the Bjøntegaard rate over the range both settings' curves cover; CPU
is at the PSNR `ultrafast` reaches at QP 26. Flood is not among the samples.
The runs, their scripts and the tables are the artifacts'
`bench/codec420-20261103/`.

**What it showed.** Geometric means over the 15 samples, against `ultrafast`:

| Setting | Bytes at equal PSNR | screen (12) | video (3) | CPU |
|---|---:|---:|---:|---:|
| `ultrafast` | 1.00 | 1.00 | 1.00 | 1.00 |
| `ultrafast`, `umh` over 128 | 0.56 | 0.49 | 0.99 | 1.22 |
| `ultrafast`, `umh` over 256 | 0.49 | 0.41 | 0.99 | 1.39 |
| `superfast` | 0.71 | 0.75 | 0.56 | 1.57 |
| `superfast`, `umh` over 64 | 0.45 | 0.42 | 0.56 | 1.63 |
| `superfast`, `umh` over 128 | 0.40 | 0.36 | 0.56 | 1.67 |
| the same, adaptive quantization off | 0.40 | 0.38 | 0.51 | 1.68 |
| `superfast`, `umh` over 256 | 0.35 | 0.31 | 0.56 | 1.87 |
| `veryfast` | 0.61 | 0.63 | 0.53 | 2.19 |
| `veryfast`, `umh` over 256 | 0.31 | 0.27 | 0.53 | 3.19 |

The scroll is what the search is for: the browser at 1080p and QP 26's
quality is 119 KB a frame at `ultrafast` and 18.6 KB with the multi-hexagon
over 128, at 2880x1800@2 235 against 67, at 4K 302 against 135. On video
it finds nothing a short search does not, and costs 1.5 to 1.7 times
`ultrafast`'s processor time there. What halves video's bytes is the rest of
`superfast`: CABAC, the deblocking filter, the intra partitions and the 8×8
transform. `superfast` over 128 is where the bytes stop falling faster than
the processor time rises: over 256 the browser at 2× scale is sent in about half the bytes
(4K, 52 KB a frame against 95) and video costs a third more of the
processor (4K, 85 ms a frame against 64) for the same bytes. Wall time a 4K
frame, at 6 threads, is at most 9 ms on the terminal, 23 on the browser.

That is the daemon's libx264 since 2026-11-03: `superfast`, the multi-hexagon over 128,
adaptive quantization off, which `superfast` would leave on and which would
move a macroblock's quantizer off its picture's. Its stream is High profile.
`motion-bench --libx264` at wlshare's dial, on the desktop (bytes do not
depend on the processor), gave what the command line did, within 6%: `WLSV`
of the browser at 1080p 154.5 KB a frame before and 22.8 after, at
2880x1800@2 306.1 and 66.5, the drag 3.1 and 1.4, the video 84.3 and 68.2,
its mean squared error 2.86 and 2.39.

## The stream at 4:4:4

Measured on 2026-11-10 and 2026-11-11. The question was whether `WLSV` as
High 4:4:4 Predictive, a colour sample for every pixel, was good enough
to take the place of the walked tiles, every tile RemoteFX Progressive,
the picture for a link that is not always wide and text that is to stay
crisp ([Progressive tiles](tiles-performance.md#progressive-tiles)).
It did, in protocol 13 (0.0.125), and was taken out again in 0.0.126, the
progressive tiles back in its place: on a large desktop its encoder took
two to four times their share of a core, as the table below shows, and a
browser decodes it in software if at all. The encoder's changes made for
it ([What did not change](#what-did-not-change),
[the settings](#the-encoders-settings-again),
[the settle frame](#the-settle-frame)) stayed, for the 4:2:0 stream and the
tiles' regions. RDP's AVC444, the same chroma as two 4:2:0
pictures a client puts back together, was weighed first and left: it codes
on any 4:2:0 encoder and decodes on any decoder, but the page would have to
copy both pictures' samples out of the decoder to combine them, which costs
it more than the decode. The three planes of protocol 16 are that idea
without the copy, every sample of the picture some stream's luma, which a
page reads off the decoder's own picture
([As H.264 at 4:4:4, in three planes](architecture.md#as-h264-at-444-in-three-planes)),
measured [below](#h264-at-444-in-three-planes).

**How.** `walk-sim` and `tiles-walk-sim` of 0.0.124, the 4:4:4 stream
patched into `walk-sim`, over the window captures at 1920x1080,
2880x1800@2 and 3840x2160@2 and the mixed sessions at 1920x1080
and 2880x1800@2, at 5, 10 and 25 Mbit/s, libx264 by `--libx264`: on lab1
(four vCPUs of an AMD EPYC Rome, two cores of two threads, 8 GB, idle and
alone, swap off) with its own encode times, so libx264 had two threads, and
on the desktop with `--encode 20`, which is the same every run. Each update
is decoded as a page would and compared with the desktop it was coded from,
the PSNR over B, G and R: the mean over the updates while the desktop
moves, and the page once nothing more is owed. Flood is left out. The runs,
their scripts and every table are the artifacts' `bench/wlsv-444-20261110/`.

**What it showed.** lab1's walks, the progressive tiles then the 4:4:4
stream as 0.0.125 coded it:

| Capture | Link | Frames/s | dB moving | dB at rest | Mbit/s | Encoder |
|---|---|---|---|---|---|---|
| window-1920x1080 | 5 | 24.1 → 23.4 | 38.0 → 43.7 | 45.7 → 47.4 | 3.96 → 3.80 | 10 → 10% |
| window-1920x1080 | 10 | 25.6 → 25.2 | 41.1 → 45.2 | 45.7 → 45.5 | 5.75 → 6.69 | 11 → 11% |
| window-1920x1080 | 25 | 25.6 → 25.3 | 41.2 → 45.2 | 45.7 → 45.4 | 5.75 → 6.70 | 11 → 12% |
| window-2880x1800@2 | 5 | 18.7 → 19.7 | 37.2 → 44.7 | 48.4 → 49.3 | 4.04 → 3.76 | 14 → 28% |
| window-2880x1800@2 | 10 | 24.4 → 21.9 | 40.7 → 47.1 | 48.4 → 49.3 | 6.75 → 6.92 | 17 → 33% |
| window-2880x1800@2 | 25 | 24.0 → 23.5 | 43.8 → 48.4 | 48.4 → 50.0 | 8.98 → 10.19 | 18 → 38% |
| window-3840x2160@2 | 5 | 7.2 → 18.6 | 36.0 → 42.2 | 47.7 → 50.1 | 3.33 → 3.56 | 12 → 47% |
| window-3840x2160@2 | 10 | 20.6 → 20.2 | 36.1 → 45.5 | 47.7 → 50.2 | 7.91 → 6.77 | 23 → 54% |
| window-3840x2160@2 | 25 | 23.0 → 22.1 | 43.8 → 48.9 | 47.7 → 50.1 | 14.23 → 14.97 | 27 → 62% |
| mixed-1920x1080 | 5 | 12.3 → 14.8 | 38.4 → 44.4 | 47.0 → 51.8 | 2.06 → 1.90 | 7 → 11% |
| mixed-1920x1080 | 10 | 15.6 → 15.1 | 39.1 → 46.3 | 47.0 → 51.6 | 3.48 → 3.35 | 9 → 13% |
| mixed-1920x1080 | 25 | 16.0 → 15.9 | 41.3 → 47.1 | 47.0 → 50.9 | 5.36 → 5.39 | 11 → 14% |
| mixed-2880x1800@2 | 5 | 6.4 → 12.6 | 40.5 → 42.4 | 47.6 → 49.9 | 2.12 → 1.99 | 10 → 31% |
| mixed-2880x1800@2 | 10 | 11.3 → 13.6 | 38.8 → 44.8 | 47.6 → 49.9 | 4.17 → 3.65 | 17 → 35% |
| mixed-2880x1800@2 | 25 | 15.0 → 13.9 | 41.8 → 47.8 | 47.6 → 50.2 | 9.00 → 8.03 | 23 → 40% |

- **While the desktop moves** it is 1.9 to 9.3 dB closer, at 0.86 to 1.17
  times the bytes, and holds its frame rate on a slow link and a large
  desktop, where the progressive tiles' fell: the 4K window at 5 Mbit/s at
  18.6 frames a second against 7.2, the mixed session at 2880x1800 at 12.6
  against 6.4. With room on the link it is level or up to 2.5 frames a
  second under, an encode being 4 to 6 ms at the median at 1920x1080 and
  15 to 17 at 3840x2160 where a progressive update took 2 and 5 to 8.
- **At rest** it ends from 0.3 dB under to 4.8 over, the two walks it ends
  under the window at 1920x1080 with room on the link; with the fixed
  encode time, 0.2 under to 5.1 over. Before the settle frame it ended as
  the walk had left it, up to 9.2 dB under on a slow link.
- **The processor**: the encoder's share of a core is level with the
  progressive tiles' at 1920x1080 on the window, 1.3 to 1.6 times theirs on
  the mixed session there, about twice at 2880x1800, and an update 1.6 to
  2.4 times at 3840x2160. Most of it is the whole picture's whatever
  changed: a keystroke at 4K is 15 ms of the processor where the
  progressive tiles, which touched only what changed, took a tenth of one.
- **Coloured text**, on the flood, which is in no other figure: at the
  ceiling at 1920x1080, 4:2:0 shows 24.6 dB, 4:4:4 36.6, and the
  progressive tiles 25.9 moving and 34.8 settled.
- **4:2:0 beside it**, as first measured, before the settings below: 4:4:4
  took 1.3 to 1.7 times its share of a core for 0.87 to 1.20 times its
  bytes, from 1.1 dB under to 4.3 over while moving.

**A browser decodes it in software**, where it decodes it at all. Chrome 156
on Windows (an i5-8500T, six cores, a UHD 630), through WebCodecs, the
samples' streams at the ceiling, each frame drawn through WebGL2, a frame:

| Stream | 4:2:0, hardware | 4:2:0, software | 4:4:4, software |
|---|---:|---:|---:|
| browser 1920x1080 | 2.8 ms | 7.9 | 9.6 |
| video 1920x1080 | 2.7 | 14.4 | 14.5 |
| browser 2880x1800@2 | 6.6 | 18.3 | 23.2 |
| video 2880x1800@2 | 6.9 | 23.2 | 34.5 |
| browser 3840x2160@2 | 10.1 | 26.4 | 34.4 |
| video 3840x2160@2 | 9.8 | 28.9 | 45.0 |

Chrome offers no hardware decoder for it. Chrome 156 and 157, on Windows
and a Mac, decode it through WebCodecs with a colour for every pixel;
Safari 27.2 on a Mac and Safari on an iPhone (iOS 18.7) refuse it there,
though their video element plays it; Firefox 160 refuses both. So the
gateway asked its page's decoder, and offered the stream where the answer
was yes.

### What did not change

A profile of the 4:4:4 stream on the 4K terminal sample, where a frame is a
keystroke, had
about nine tenths of libx264's time on macroblocks that had not changed:
the half-pel planes of all three planes, and each macroblock visited,
transformed and quantized to find it could be skipped, then copied forward.
Telling x264 which macroblocks the reads left alone
(`X264_MBINFO_CONSTANT`) took the second of those away, at either chroma.
On the samples at 3840x2160, the 4:4:4 stream's processor time a frame:

| Sample | Before | Told | Told, and the settings below | Progressive tiles |
|---|---:|---:|---:|---:|
| terminal | 25.5 ms | 19.2 | 15.1 | 1.9 |
| drag | 30.1 | 24.7 | 17.7 | 4.9 |
| uncover | 33.9 | 29.7 | 23.0 | 7.2 |
| browser | 65.7 | 63.3 | 51.0 | 23.0 |
| video | 86.4 | 84.2 | 78.3 | 34.3 |

The picture is as it was, to 0.2 dB, as long as a macroblock is flagged
only once two frames have coded it as it stands. Flagged from the frame
after its change it stayed as its first coding left it: the terminal 2.3 to
5.4 dB coarser, for the same saving.

### The encoder's settings, again

The progressive tiles had been tuned over weeks and the 4:4:4 stream ran on
what the 4:2:0 one had been given, so libx264's settings were swept for it:
on lab1, the samples at the ceiling at 1920x1080 and 3840x2160, each
setting twice and the lower processor time kept, as geometric means over
terminal, drag, uncover, browser and video against the settings before it.

| Setting | CPU a frame | Bytes | dB moving |
|---|---:|---:|---:|
| weighted prediction off | 0.92 | 0.99 | +0.04 |
| and a constant quantizer, in CRF's place | 0.81 of that | 1.03 | −0.01 |
| no sub-pixel search | 1.04 | 1.03 | −0.05 |
| chroma three steps coarser than luma | 1.00 | 0.98 | −0.19 |
| chroma six coarser, x264's own for 4:4:4 | 1.02 | 0.97 | −0.54 |
| the deblocking filter off | 1.00 | 0.99 | +0.31 |
| no intra partitions | 0.99 | 1.05 | −0.25 |
| no 8×8 transform | 1.01 | 0.99 | +0.18 |
| `ultrafast` | 0.86 | 1.27 | −0.26 |
| four threads where two | 1.52 | 1.05 | −0.07 |

The first two were taken, for both chromas, the encoder being one: at
4:2:0 the same pair is 0.69 of the processor time for 0.98 of the bytes.
Every picture's quantizer is still forced; under the constant quantizer,
with nothing to weigh, x264 makes no half-size picture and estimates no
rate on one, and with the search over 128 pixels a dragged window is a
quarter more of very few bytes where under `ultrafast`'s search it was five
times. The filter was left on, its 0.3 dB being this dial's and not looked
at lower. Four threads on four processors code a 4K video frame in 29 ms
where two take 44, for half as much processor time again: the daemon's
rule, the machine's less two, was left as it is.

### The settle frame

`WLSV` sent nothing once the desktop stopped, so a page was left as the
walk had left it. It is now sent two frames more, half a second on, of no
damage, at the dial's fine end. At wlshare's own dial one frame ended 0.2
to 0.3 dB short of two and a third added nothing; at the fine end, QP 16
where a picture that moves is at 18, the page ends 0.7 to 1.9 dB closer
again, for a frame of 12 to 73 KB at 1920x1080. Over the mixed session at
2880x1800 at 5 Mbit/s they are 78 frames in five minutes, 2 MB, the largest
206 KB, and the changes shown are as late as they were: 245 ms at the 95th
percentile where 234. What a settle can add to a picture already at its
quantizer is little, x264 dropping a residual that small.

## HEVC at 4:4:4 in software

Measured on 2026-11-28. The question was whether HEVC at 4:4:4 from a
software encoder could be a picture of its own for text that is to stay
crisp, where the progressive tiles are
([Progressive tiles](tiles-performance.md#progressive-tiles)): libx265
coding the shape hevc-wasm decodes in the page (4:4:4 at 8 bits, one slice,
the rows a wavefront, I and P pictures, none of the tools it refuses),
since a browser's own decoder takes HEVC only where its machine's does. It
is not taken. libx265 costs nine times the progressive tiles' processor for
a sixth more bytes, no setting or layout of it closes that, hevc-wasm's
refusals are not what it costs, and the standard's screen-content extension
is coded by libx265 only at its slowest and decoded by nothing. A run of
2026-11-03 against libx264 (the artifacts' `bench/x265-444-20261103/`) had
found the same order of cost at x265's own `ultrafast`.

**How.** lab1 (the instance of 2026-11-28: four vCPUs of an AMD EPYC 9845,
Zen 5, four cores of one thread, 8 GB), idle and alone, swap off. Debian
trixie's `x265` 4.1 and `x264` 0.164 command lines over the twelve samples
at 1920x1080 and 2880x1800@2 (browser, drag, terminal, uncover, video and
window; 120 frames, uncover 48 and 49), each captured frame once, converted
to BT.601 studio swing at 4:4:4. Two threads each, what the daemon gives
libx264 on four; `zerolatency`, a constant QP 18 on every picture (the
dial's 90), one keyframe, psy off, since with it x265 sets 4:4:4's chroma
six coarser. Processor time is the process's user and system time a frame,
reading the file included. The progressive tiles are `tiles-walk-sim` of 0.0.135 on a
link of 100 Mbit/s over the same samples, each update's processor time and
bytes summed. PSNR is over R, G and B: FFmpeg's of each decoded stream
against the source, and for the tiles the simulator's own, so the two sit
beside each other and are not one measure. One pass each. The runs, their
scripts and the browser page are the artifacts' `bench/hevc-444-20261128/`.

**The settings.** x265's `ultrafast` as it ships does not find a scroll:
the browser at 1920x1080 is 271 KB and 102 ms of the processor a frame.
With `--me umh --merange 128` it is 45 KB and 40 ms, and with
`--min-cu-size 8`, `ultrafast`'s least block being 16x16, 26 KB and 41 ms
at 48.4 dB of luma, where libx264 at 4:4:4 and the same QP sends 16 KB in
6 ms at 51.7. Nothing else moves the processor: the transform's depth, the
largest block, the merge candidates, the decision's level, the deblocking
filter off and AVX-512 leave that sample between 38 and 61 ms. With every
decision read back from a pass before (`--analysis-load` at its fullest),
the same bytes cost 16 ms there and 12 on the terminal, which is the least
any word of what did not change could leave. At 4:2:0 the same settings
are 33 and 17 ms where 4:4:4 is 41 and 26, so it is not the chroma's. A
coarser quantizer saves bytes and not the processor: at QP 24, 30 and 36
the terminal is 25 ms at each and the browser 41 to 45, and only the video
falls, from 105 to 88, 72 and 58.

**Against the progressive tiles**, the whole of each sample, `ultrafast`
with the wide search and the 8x8 block:

| Sample | Tiles, ms | libx265, ms | | Tiles, KB | libx265, KB |
|---|---:|---:|---:|---:|---:|
| terminal-1920x1080 | 94 | 3,096 | 33× | 659 | 710 |
| terminal-2880x1800@2 | 220 | 7,176 | 33× | 1,577 | 1,240 |
| drag-1920x1080 | 170 | 3,396 | 20× | 284 | 153 |
| drag-2880x1800@2 | 653 | 6,480 | 9.9× | 840 | 297 |
| uncover-1920x1080 | 158 | 1,690 | 11× | 993 | 454 |
| uncover-2880x1800@2 | 409 | 3,832 | 9.4× | 1,783 | 751 |
| browser-1920x1080 | 750 | 4,920 | 6.6× | 3,180 | 3,123 |
| browser-2880x1800@2 | 1,738 | 17,184 | 9.9× | 6,067 | 14,661 |
| window-1920x1080 | 671 | 6,624 | 9.9× | 4,341 | 5,448 |
| window-2880x1800@2 | 1,105 | 12,324 | 11× | 7,468 | 9,221 |
| video-1920x1080 | 1,674 | 12,564 | 7.5× | 11,638 | 13,248 |
| video-2880x1800@2 | 4,219 | 26,976 | 6.4× | 27,050 | 26,985 |
| all twelve | 11.9 s | 106.3 s | 9.0× | 65.9 MB | 76.3 MB |

libx265 holds 43 to 55 dB throughout, where the tiles show 36 to 42 while
the desktop moves (47 on the terminal) and 42 to 49 at rest. On its two
threads at 2880x1800 a frame of the browser takes 76 ms and one of the
video 115, 13 and 9 frames a second. Against this libx264 at 4:2:0 over the
same twelve it is 7.7 times the processor and 8% more bytes, 1.2 to 3.9 dB
lower in luma on the terminal and the browser and level on the video and
the windows.

**Only what changed.** The cost follows the pixels handed over, so each
1920x1080 sample was cut into streams of their own and each coded: one
region, the box around what changed, begun again with an intra picture
where a change falls outside it; and a fixed grid of 16 or 4 streams, a
cell coded when a pixel of it changed.

| The six at 1920x1080 | Processor | Bytes |
|---|---:|---:|
| Progressive tiles | 3.5 s | 21.1 MB |
| libx265, the whole frame | 32.3 s | 23.1 MB |
| one region | 48.1 s | 27.5 MB |
| a grid of 4x4 | 42.5 s | 27.3 MB |
| a grid of 2x2 | 39.0 s | 22.8 MB |

Only the terminal gains, 3,096 ms to 1,190 on the 4x4 grid, 13 times the
tiles' 94 still: libx265 is dear on the pixels that change, not only on
those that do not. The drag and the uncover took 24 and 17 streams, each
begun with an intra picture, for three and four times the whole frame's
processor and 15 and 6 times its bytes, and a scroll, which cannot be
predicted from the stream beside it, sends 2.7 times the bytes on the 4x4
grid. Five of the six samples change half the grid's cells or more a
frame; the tiles are cheap on a drag because a window moved is a copy.

**Without hevc-wasm's refusals.** With sign hiding, the asymmetric
partitions, the temporal motion vectors, weighted prediction and the strong
intra smoothing back, at the same settings, the six samples at 1920x1080
take 31.9 s and 22.9 MB where the restricted stream takes 31.7 and 23.1:
nothing, once the search is wide. (On 2026-11-03, under x265's own search,
the temporal vectors' refusal had cost a drag most of its bytes.) Transform
skip takes 7% off the bytes for 29% more of the processor, `superfast` 6%
for 12%, and `veryfast` reaches 19.1 MB, 9% under the tiles, at 52.9 s, 15
times theirs.

**The screen-content extension** (intra block copy) is not in Debian's
build. Built from 4.1's source with `ENABLE_SCC_EXT`, x265 refuses it
below `--rd 6`, its fullest decision:

| 1920x1080, a frame | `--rd 6` | with `--scc 1` | with `--scc 2` |
|---|---:|---:|---:|
| terminal | 65 ms, 4.4 KB | 84 ms, 2.9 KB | 109 ms, 3.1 KB |
| browser | 113 ms, 13.8 KB | 152 ms, 13.2 KB | 224 ms, 13.0 KB |
| video | 681 ms, 95.4 KB | 1,102 ms, 95.4 KB | 1,885 ms, 95.4 KB |

A third off the terminal's bytes, 5% off a scroll's and nothing off the
video's, for 3 to 18 times the processor the settings above take. FFmpeg's
decoder does not implement it.

**The decoders.** Every stream in hevc-wasm's shape, the regions' down to
128x128 among them, decoded by hevc-wasm's native `hevc-bench` gives
FFmpeg's pictures. A page that decodes ten frames of 960x544 through
WebCodecs and compares the last with the source, and a clip of one-pixel
stripes of colour alone, which only a 4:4:4 picture holds:

| Browser | HEVC 4:2:0 | HEVC 4:4:4 | The stripes at 4:4:4 | Screen content |
|---|---|---|---|---|
| Chrome 158, macOS (M2 Max) | 41.6 dB | 44.4 dB | kept, 26.7 dB | refused |
| Safari 27.2, the same machine | 37.6 dB | 37.8 dB, as NV12 | lost, 5.3 dB; kept by `<video>` | refused |
| Safari 27.2, an iPhone | 37.6 dB | 37.8 dB, as NV12 | lost, 5.3 dB | refused |
| Firefox 158, the same machine | none | none | | none |
| Chrome 158, Windows | 41.6 dB | a decoding error | | refused |

The stripes coded at 4:2:0 show 8.5 dB on each. Safari 27.2's WebCodecs
decoder takes the 4:4:4 stream and hands the page a 4:2:0 picture, on the
Mac and on the iPhone: an NV12 frame of a byte and a half a pixel, its
chroma every other sample's, the stripes gone from it on a 2D canvas, as an
image bitmap and as a WebGL texture alike, the paths read on the Mac. Its
`<video>` element there, given the same stream in an MP4 and drawn to a 2D
canvas, keeps them, and as a WebGL texture does not. Chrome keeps them on
every one of those paths. Ten pictures of a capture of a High Performance
Mac's own Screen Sharing stream, coloured text at 2880x464 a strip, say the
same against FFmpeg's of the same frame: Safari's WebCodecs is 33.6 dB from
it, where a 4:2:0 copy of the frame is 34.1, its `<video>` element 55.5 and
Chrome's WebCodecs 49.9. WebKit asked VideoToolbox for a 4:2:0 buffer
whatever the stream's chroma until
[327385@main](https://commits.webkit.org/327385@main) of 2026-11-20
([bug 331764](https://bugs.webkit.org/show_bug.cgi?id=331764)), which
Safari Technology Preview 259 has: on 2026-12-29, on macOS 26.7.1, its
WebCodecs decoder gives I444 frames and keeps the stripes on a 2D canvas, and
every frame of ten from a Mac's VideoToolbox and of ten from NVIDIA's NVENC is
FFmpeg's sample for sample. The WebKit of Safari 27.3.1 has it not: NV12, the
stripes gone. There a page that decodes frame by frame has 4:4:4's colour
only from hevc-wasm, which decodes the shape in the page whatever the
browser, and was not timed here. No browser decodes the screen-content extension.

**Beside it**, the same day, samples and measures: libvpx 1.15's VP9 and
libaom 3.12's AV1 at 4:4:4, realtime with their screen tuning, two threads,
a quantizer of 16 of 63, took 44.2 and 57.8 s, 3.7 and 4.9 times the tiles'
processor, for 47.5 and 40.2 MB, 28 and 39% fewer bytes, at 42 to 52 dB.
Chrome decodes both itself, on macOS and on Windows, Firefox the VP9 alone
and Safari neither. The VP9 was taken further
([VP9 at 4:4:4 in software](#vp9-at-444-in-software)).

## VP9 at 4:4:4 in software

Measured on 2026-11-28, after libx265 was not taken
([HEVC at 4:4:4 in software](#hevc-at-444-in-software)): the same question
of libvpx's VP9 at 4:4:4 (profile 1, 8 bits), which Chrome's and Firefox's
own decoders take and Safari's does not. It is measured against the
progressive tiles
([Progressive tiles](tiles-performance.md#progressive-tiles)), the picture
that keeps text's colour as it does, and not against the H.264 video, whose
4:2:0 is another picture. Which settings it is best coded with, what it
then costs and sends beside the tiles, and whether it follows the walk.
Over the twelve samples it takes 3.1 times the tiles' processor for 28%
fewer bytes, and shows a desktop that moves 3 to 13 dB finer. It is not
built: H.264 at 4:4:4 in three planes costs the same processor and shows
the desktop finer
([H.264 at 4:4:4 in three planes](#h264-at-444-in-three-planes)).

**How.** lab1 (the instance of 2026-11-28: four vCPUs of an AMD EPYC 9845,
Zen 5, four cores of one thread, 8 GB), rebooted for the run, idle and
alone, swap off, Debian trixie's libvpx 1.15.0. For the settings, a bench
of libvpx's API as a daemon would drive it (`vp9bench.c`): one frame in and
one out at the realtime deadline, a quantizer of 16 of 63 on every frame,
the processor time of the whole process and the wall time of each encode,
over the six scenarios at 1920x1080 (120 frames, each captured frame once),
the lower processor time of two passes, FFmpeg decoding each stream for the
PSNR over R, G and B. For the walk, a `walk-sim` with libvpx behind it,
and `walk-sim --vp9` with the same bytes, beside
`tiles-walk-sim --libx264` of 0.0.135 on the same modelled links, the samples first
and whole sessions the day after (Whole sessions, below). The runs, their
scripts and the tables are the artifacts' `bench/vp9-444-20261128/`.

**The settings.** The base is speed 9, two threads with row
multithreading, one tile column, screen content tuning and the loop filter
on. Each setting's processor time and bytes over the six samples against
it, and the PSNR of the sample it costs most:

| Setting | Processor | Bytes | PSNR |
|---|---:|---:|---:|
| speed 8 | +19% | +2% | −0.03 dB |
| speed 7 | +61% | −8% | −0.26 dB |
| speed 5 | +114% | −17% | −0.55 dB |
| one thread | −3% | 0% | −0.01 dB |
| four threads | +29% | 0% | 0 |
| two tile columns | +2% | +5% | −0.20 dB |
| no screen tuning | 0% | +119% | −3.27 dB |
| no loop filter | −9% | +4% | −1.16 dB |
| the last frame the only reference | −4% | +7% | −0.41 dB |
| constant bitrate, the quantizer held | −11% | +5% | −0.42 dB |
| quantizer 8 | +7% | +67% | +4.4 dB over all six |
| quantizer 32 | −11% | −52% | −7.3 dB over all six |

Nothing but the base is left standing. One thread takes half again as long
a frame for the 3%, four take a sixth off a frame's time for the 29%, and
two tile columns an eighth off it for a third more bytes of a scroll (the
browser, 12.9 KB a frame to 16.9). The two threads are of those libx264
would get, the machine's less two: on a machine of three processors or
fewer the encoder takes one thread, the frame half again as long, and the
desktop it shares keeps its two. Without screen tuning the browser is
125.5 KB a frame. The constant bitrate's saving is a scroll's bytes, 58%
more. Adaptive quantization, the static threshold, the golden frame's
interval, a chroma quantizer offset and frame-parallel decoding move
nothing; error resilience (18% more bytes), noise sensitivity (12% more of
the processor, 3 dB off the video) and the loop filter's sharpness (16
to 23% more bytes for about a decibel) are worse. The quantizer moves the
bytes and hardly the processor, as it did for libx265.

**What did not change.** libvpx takes a map of the 16x16 blocks worth its
look and copies the rest from the frame before
(`VP8E_SET_ACTIVEMAP`). Handed the blocks whose pixels changed, it takes a
quarter off the processor (the terminal 5.9 ms a frame to 2.7, the window
18.2 to 12.2) and sends two thirds more bytes of a drag, 6.2 KB a frame to
10.4, 0.9 dB coarser. A map of every block codes the base's bytes to the
byte, so the map costs nothing itself: what costs is the unchanged blocks
inside a window that moves, forced to copies that break up its motion.
Widened in each row of 64x64 blocks to everything from the first changed
block to the last, the map keeps a fifth off the processor for 2% more
bytes and 0.4 dB at worst, the drag at 8.2 KB. Coding each change in two
frames, as libx264's macroblocks are before they are flagged
([What did not change](#what-did-not-change)), gains nothing here.

**Against the progressive tiles**, the twelve samples, the tiles walked on
a link of 100 Mbit/s on the same boot:

| | Processor | Bytes |
|---|---:|---:|
| Progressive tiles | 11.9 s | 65.9 MB |
| VP9, every block looked at | 44.8 s, 3.8× | 47.1 MB, −28% |
| VP9, the map by rows | 36.8 s, 3.1× | 47.2 MB, −28% |
| the same with two tile columns | 36.6 s, 3.1× | 50.1 MB, −24% |

By sample the processor is 2.2 times the tiles' (the window at 1920x1080)
to 9.8 (the uncover at 2880x1800@2), the video 2.3 and 2.4. VP9 codes
every one of the 120 frames at 43 to 52 dB, where the tiles send 66 to 147
updates at 36 to 42 while the desktop moves (47 on the terminal) and 42 to
48 at rest. It sends more of a drag (3.5 times at 1920x1080, under a
megabyte either way) and of the uncover at 2880x1800@2 (1.7 times). A
frame of the video at 2880x1800@2 takes 52 ms at the median, 44 with two
tile columns.

**The walk.** Each frame is coded at the quantizer its dial asks: 16 at
wlshare's dial, and at every other dial the one whose step is to 16's as
H.264's is to QP 18's, 12 at the dial's fine end and 47 at the walk's
floor, set between frames with no keyframe. The map is the blocks the
damage touches and those last coded coarser than the frame asks, by rows,
and a settle frame is the whole picture at the fine end, two of them. Each
beside the tiles walked on the same link: frames or updates a second,
Mbit/s, the mean PSNR of what the page showed, and the encoder's share of
one core. At 1920x1080 but for the last two rows:

| Sample, link | Progressive tiles | VP9 4:4:4 |
|---|---|---|
| terminal, 100 Mbit/s | 14.9, 0.59, 47.0 dB, 1.0% | 14.2, 0.49, 50.1 dB, 5.9% |
| uncover, 100 | 8.4, 1.01, 37.4 dB, 2.0% | 6.7, 0.45, 47.0 dB, 8.3% |
| browser, 100 | 16.0, 3.35, 36.3 dB, 9.9% | 16.5, 1.84, 49.7 dB, 43.7% |
| browser, 2 | 5.2, 1.38, 30.2 dB, 4.3% | 11.1, 1.29, 46.4 dB, 30.7% |
| window, 100 | 26.7, 7.19, 39.3 dB, 14.1% | 25.1, 5.50, 44.3 dB, 38.7% |
| window, 5 | 15.8, 3.86, 37.7 dB, 8.9% | 17.4, 3.67, 43.5 dB, 29.1% |
| video, 100 | 18.8, 14.10, 38.4 dB, 25.0% | 19.1, 10.28, 43.0 dB, 70.8% |
| video, 10 | 11.3, 7.18, 36.6 dB, 15.2% | 12.6, 6.75, 41.9 dB, 47.3% |
| video, 5 | 5.6, 3.12, 34.9 dB, 8.5% | 9.3, 3.41, 38.5 dB, 32.8% |
| drag, 100 | 23.3, 0.37, 38.1 dB, 2.9% | 20.7, 1.63, 49.7 dB, 22.8% |
| drag, 2 | 20.4, 0.38, 38.0 dB, 2.7% | 9.6, 1.42, 44.1 dB, 13.8% |
| browser at 2880x1800@2, 100 | 16.9, 6.56, 37.7 dB, 23.7% | 16.6, 4.01, 50.1 dB, 99.4% |
| video at 2880x1800@2, 100 | 20.7, 36.36, 39.7 dB, 70.9% | 12.6, 18.12, 43.7 dB, 141.5% |

- The walk holds: the quantizer steps on a running stream, every frame
  decodes, and the picture settles.
- What moves is finer in every sample, by 3 dB on the terminal and 5 to 13
  on the rest, the tiles sending a tile coarse first and VP9 every frame at
  its quantizer. At rest it is finer too, by 0.8 dB (the window) to 4.3
  (the browser, 51.3 dB against 47.1), but for the video, where the tiles
  end 0.5 dB over it.
- It sends fewer bytes of everything but the drag, a sixth fewer of the
  terminal and about half of a scroll and the uncover, so on a link that
  falls behind it keeps more of the desktop: the browser at 2 Mbit/s 11.1
  frames a second where the tiles have 5.2 updates, the video at 5 Mbit/s
  9.3 where they have 5.6.
- It costs the processor 2.7 times the tiles' (the window) to 7.9 (the
  drag) at 1920x1080, and a frame is shown later for it, the
  browser's at 44 ms at the median where the tiles' update is at 32, the
  video's at 54 where theirs is at 37. At 2880x1800@2 the video outruns it:
  141% of a core for 12.6 frames a second, where the tiles make 20.7 on
  71%.
- A window dragged is where it loses: 4.4 times the tiles' bytes, 3 to 20
  KB a frame, its realtime search not following the window, and at 2 Mbit/s
  the walk takes it to dial 63 and 9.6 frames a second where the tiles hold
  20.4.
- Its keyframe is coarser than the frames after it, 47.8 dB, and those
  spend 30 to 48 KB each on what it left.
- An encode takes about a quarter more of the processor in the walk than
  in the bench (the browser 24.5 ms a frame against 19.0), the page's
  decode run between frames; the conversion to 4:4:4 is 0.7 ms a whole
  frame at 1920x1080.

**Whole sessions.** Measured on 2026-11-29 on the same machine, alone, by
`walk-sim --vp9` and `tiles-walk-sim --libx264` as they are at 0.0.136:
the whole window captures, 20 s of a video in a window over a page, and
the mixed sessions, 300 s at a desk, the last 73 of them still, on links
of 100, 10 and 5 Mbit/s, and the windows on one of 50 that falls to 5 from
6 s to 14 s. Each cell is frames or updates a second, Mbit/s, the mean PSNR of
what the page showed, the time within which 95% of the desktop's changes
were shown, and the encoder's share of one core:

| Capture, link | Progressive tiles | VP9 4:4:4 |
|---|---|---|
| window, 1920x1080, 100 | 25.7, 5.76, 41.2 dB, 31 ms, 11.0% | 25.3, 4.63, 45.5 dB, 38 ms, 32.3% |
| window, 1920x1080, 10 | 25.6, 5.76, 41.2 dB, 62 ms, 10.6% | 24.6, 4.23, 45.3 dB, 123 ms, 31.1% |
| window, 1920x1080, 5 | 24.4, 4.01, 38.0 dB, 119 ms, 9.5% | 22.9, 3.15, 43.7 dB, 259 ms, 27.0% |
| window, 1920x1080, 50 → 5 → 50 | 25.2, 4.41, 38.4 dB, 120 ms, 9.8% | 24.2, 3.86, 44.7 dB, 148 ms, 30.9% |
| window, 2880x1800@2, 100 | 24.0, 9.01, 43.8 dB, 34 ms, 16.5% | 23.5, 6.97, 47.7 dB, 48 ms, 53.4% |
| window, 2880x1800@2, 10 | 24.6, 6.78, 40.6 dB, 105 ms, 15.7% | 22.4, 6.10, 47.3 dB, 177 ms, 50.0% |
| window, 2880x1800@2, 5 | 18.2, 4.07, 37.4 dB, 184 ms, 12.5% | 19.3, 3.01, 43.6 dB, 238 ms, 40.0% |
| window, 2880x1800@2, 50 → 5 → 50 | 21.9, 6.10, 39.6 dB, 214 ms, 14.4% | 21.7, 5.04, 46.1 dB, 239 ms, 49.4% |
| window, 3840x2160@2, 100 | 22.9, 14.15, 43.8 dB, 40 ms, 26.6% | 22.3, 10.40, 47.5 dB, 67 ms, 86.1% |
| window, 3840x2160@2, 10 | 21.4, 7.90, 36.2 dB, 149 ms, 23.3% | 17.9, 6.77, 46.1 dB, 423 ms, 66.1% |
| window, 3840x2160@2, 5 | 6.9, 3.02, 36.4 dB, 392 ms, 10.4% | 17.5, 2.89, 40.1 dB, 435 ms, 53.8% |
| window, 3840x2160@2, 50 → 5 → 50 | 17.2, 7.99, 37.2 dB, 480 ms, 20.1% | 20.1, 6.27, 43.7 dB, 348 ms, 70.4% |
| mixed, 1920x1080, 100 | 16.1, 5.38, 41.3 dB, 39 ms, 10.2% | 16.0, 3.77, 46.1 dB, 57 ms, 31.0% |
| mixed, 1920x1080, 10 | 15.6, 3.49, 39.1 dB, 126 ms, 9.1% | 14.9, 2.86, 45.7 dB, 154 ms, 26.9% |
| mixed, 1920x1080, 5 | 12.2, 2.06, 38.5 dB, 316 ms, 6.3% | 14.3, 1.82, 43.8 dB, 216 ms, 24.2% |
| mixed, 2880x1800@2, 100 | 15.6, 11.42, 43.1 dB, 55 ms, 23.6% | 14.0, 6.98, 47.6 dB, 143 ms, 67.5% |
| mixed, 2880x1800@2, 10 | 11.2, 4.10, 38.8 dB, 294 ms, 16.2% | 12.0, 3.38, 45.3 dB, 234 ms, 53.5% |
| mixed, 2880x1800@2, 5 | 6.3, 2.11, 39.8 dB, 559 ms, 10.0% | 12.4, 1.78, 41.8 dB, 266 ms, 50.2% |

Over the mixed session on the link of 100 Mbit/s, where nothing is held
back, the processor's time, the bytes and the picture the session ends at:

| | Progressive tiles | VP9 4:4:4 |
|---|---:|---:|
| mixed, 1920x1080 | 22.9 s, 151 MB, 47.0 dB | 69.9 s, 3.1×, 106 MB, −30%, 50.0 dB |
| mixed, 2880x1800@2 | 53.2 s, 322 MB, 47.6 dB | 152.2 s, 2.9×, 197 MB, −39%, 50.4 dB |

- The samples' figures hold over a session: 2.8 to 3.8 times the tiles'
  share of the processor on all but the two runs below where the tiles
  fall far behind, 20 to 39% fewer bytes on a link with room, and what the
  page shows 2 to 10 dB finer on every capture and link, 3.8 to 4.9 on the
  links with room.
- On a link with room its changes are shown later, by the encode: 38 ms at
  p95 where the tiles are at 31, 67 where they are at 40 on the 4K window.
  At 2880x1800@2 the mixed session's full-screen video outruns it, 14.0
  frames a second and 143 ms where the tiles make 15.6 and 55.
- On a slow link it keeps more of a large or busy desktop: the mixed
  session at 2880x1800@2 over 5 Mbit/s at 12.4 frames a second and 266 ms
  where the tiles have 6.3 updates and 559, the 4K window over 5 at 17.5
  where they have 6.9, for about five times the tiles' processor there,
  the tiles coding so much less. The mixed session at 1920x1080 over 5 is
  14.3 against 12.2, 216 ms against 316.
- A window's video on a link it fills is where the tiles show a change
  sooner: over 10 and 5 Mbit/s at 1920x1080, 62 and 119 ms at p95 where
  VP9 is at 123 and 259, and the 4K window over 10 at 21.4 updates a
  second and 149 ms where VP9 has 17.9 frames and 423, the tiles showing
  it coarser, 36.2 dB where VP9 shows 46.1.
- Over the mixed sessions the longest wait is the tiles': 668 to 873 ms at
  1920x1080 where VP9's is 101 to 531, and 2.1 s at 2880x1800@2 over
  5 Mbit/s where VP9's is under a second. Over the windows it is VP9's on
  every run but the 4K window on the falling link, the most 1.0 s on the
  4K window over 5 Mbit/s where the tiles' is 792 ms.

## H.264 at 4:4:4 in three planes

Measured on 2026-12-02, before its release: what the three planes
([As H.264 at 4:4:4, in three planes](architecture.md#as-h264-at-444-in-three-planes))
cost and send beside the 4:2:0 video, VP9 at 4:4:4 and the progressive
tiles, by libx264 and by the hardware; whether `U` and `V` are worth asking
coarser than `Y`; and whether the three are coded on three threads. Over the
twelve samples at the ceiling, libx264's planes take 2.45 times the video's
processor, about VP9's, for 11% fewer bytes than the video, and show the
desktop 2.7 dB finer. By the hardware they take 2.5 times the hardware
video's processor too, for 9% fewer bytes and 2.8 dB, and keep up with a
whole screen that moves at 2880x1800@2 at a third to a half of the
video's frames, the GPU coding three pictures where the video has one. Coded on three
threads they take more of the processor by either encoder and gain no
frame, so they are coded one after another.

**How.** lab1 (the instance of 2026-12-02: four vCPUs of an AMD EPYC 9845,
four cores of one thread, 8 GB), idle and alone, swap off, libx264 by
`--libx264` with the machine's own encode times: `walk-sim` (`--planes`,
`--vp9`) and `tiles-walk-sim` as they are at 0.0.142 over twelve samples of 120 frames (terminal,
drag, uncover, browser, window and video at 1920x1080 and 2880x1800@2) at
100 Mbit/s, where the walk stays at the ceiling, twice, the second round
in the reverse order; then the 1920x1080 six at 10 and 5 Mbit/s and four
at 2880x1800@2 (browser, window, video, drag) at 10, once. Every update is
decoded as a page would, the planes each by a decoder of its own and put
together by the protocol's matrix, and compared with the desktop it was
coded from, the PSNR over B, G and R. testdesktop2 (two cores of an
i5-8400T, its UHD 630 by iHD) ran the hardware's: the bytes with
`--encode 10`, which is the same every run, and the processor with its own
encode times, kube1 and kube2 down. The mixed session at 1920x1080 over
5 Mbit/s was played on the desktop with `--encode 15`, for its bytes and
frames. The variants weighed are switches of a build of their own, not of
the tree. The runs, the scripts, that build's patch and the tables are the
artifacts' `bench/planes-444-20261202/`.

**At the ceiling, libx264.** Over the twelve samples, two rounds' mean:

| Picture | Processor | Bytes | PSNR | p10 | Frames a second |
|---|---:|---:|---:|---:|---:|
| H.264 4:2:0 | 17.4 s | 103.6 MB | 46.4 dB | 45.2 dB | 17.7 |
| three planes | 42.5 s (2.45×) | 92.2 MB (−11%) | 49.1 dB | 48.0 dB | 15.9 |
| VP9 4:4:4 | 43.1 s (2.48×) | 56.4 MB (−46%) | 46.9 dB | 45.8 dB | 16.0 |
| progressive tiles | 16.4 s (0.95×) | 125.7 MB (+21%) | 38.8 dB | 37.5 dB | 18.7 |

What the planes do not keep up with is a whole screen of motion: the video
at 2880x1800@2 is 6.2 frames a second where the 4:2:0 video's is 19.6 and
VP9's 8.1, three encodes of a frame on four processors. A drag, a scroll or
typing costs them about the 4:2:0 video's bytes at three times its
processor, since a change with little colour in it is a frame of `Y` alone
or nearly: the browser at 1920x1080 2.12 MB against 1.98, 51.3 dB against
45.2. The frames a second of the samples that do not move all over are
within a tenth or two of the video's, the terminal, drag, uncover and
browser.

**Down the walk, libx264.** The same pictures on a narrower link:

| Link | Picture | Processor | Bytes | PSNR | Frames a second |
|---|---|---:|---:|---:|---:|
| 1920x1080 over 10 Mbit/s | H.264 4:2:0 | 3.0 s | 13.6 MB | 45.4 dB | 12.9 |
| | three planes | 8.5 s | 13.2 MB | 48.0 dB | 12.0 |
| | VP9 4:4:4 | 10.1 s | 13.9 MB | 46.2 dB | 13.5 |
| | progressive tiles | 2.5 s | 15.5 MB | 37.6 dB | 13.4 |
| 1920x1080 over 5 Mbit/s | H.264 4:2:0 | 2.6 s | 8.6 MB | 45.5 dB | 11.0 |
| | three planes | 7.4 s | 9.1 MB | 48.1 dB | 10.6 |
| | VP9 4:4:4 | 7.7 s | 9.4 MB | 45.7 dB | 11.1 |
| | progressive tiles | 2.0 s | 10.7 MB | 37.5 dB | 11.3 |
| 2880x1800@2 over 10 Mbit/s | H.264 4:2:0 | 4.6 s | 17.3 MB | 44.8 dB | 10.5 |
| | three planes | 13.2 s | 16.6 MB | 46.1 dB | 9.4 |
| | VP9 4:4:4 | 15.8 s | 14.6 MB | 45.7 dB | 11.6 |
| | progressive tiles | 4.5 s | 19.1 MB | 36.8 dB | 12.5 |

The link holds every picture to about the same bytes, and the planes spend
them on a finer picture, 1.3 to 2.7 dB over the 4:2:0 video's and above
VP9's, for fewer frames where the desktop moves all over: the video over
5 Mbit/s at 1.8 frames a second where the 4:2:0 video has 2.7. The mixed
session at 1920x1080 over 5 Mbit/s: the 4:2:0 video 13.5 frames a second at
38.3 dB, the planes 12.4 at 40.4.

**A colour difference's plane is searched to a fraction of a pixel.** The
planes were first coded as the 4:2:0 video is, subpixel refinement 0. Down
the walk a dragged window's `U` and `V` cost five times their bytes once the
dial asked QP 20 or coarser: every P frame of `U` 2.2 KB at QP 20 and 0.4 KB
at 19. It is libx264's, not the planes': FFmpeg's libx264 on one thread,
handed the 122 pictures of `U` the daemon coded, codes them in 48 KB at
QP 18, 227 KB at 20 and about as much at every QP to 30. `U` there is two
levels, 134 the desktop and 128 the window, six apart: below refinement 3,
x264 tries a macroblock as skipped only beside one that was, and once the
quantizer's step is past such an edge the run of skips breaks at the moving
window and is not found again. Refinement 3 codes them in 45 to 48 KB from
QP 18 to 24, for 1.8 times that plane's processor. It is what `U` and `V` are coded with
since (`src/h264/x264.rs`), luma with 0 as before; at the ceiling it took
the planes' bytes 10% down (102.9 MB to 92.2) for 20% more of the processor
(35.6 s to 42.5), the mixed session from 12.3 frames a second at 39.9 dB to
12.4 at 40.4. Holding `U` and `V` at QP 19 or finer mends the drag too, at
the same processor, but costs a session the walk's room: the mixed one
fell to 8.6 frames a second, every plane's bytes the link's.

**The quantizer a plane.** `U` and `V` asked 3 QP coarser than `Y` (6 in
brackets): at the ceiling, by libx264, 2% fewer bytes than the planes as
built for 0.2 dB, and by the hardware 9% fewer (15%) for 0.2 dB (0.6); down
the walk the frames a second within half a frame either way. The walk
already spends what a coarser colour would save, so all three are asked
the dial's QP.

**Three threads.** The three planes coded beside each other, each on a
thread of its own, their frames gathered in order: by libx264 24% more of
the processor than one after another (44.0 s against 35.6, the planes
before the fix below) for the same bytes and 16.8 frames a second against
16.6; by the hardware 16% more at the ceiling (23.7 s against 20.4) and
42 to 46% more down the walk, a tenth of a frame a second fewer.
libx264's three encoders each have their own threads already, and the GPU
codes one picture at a time whichever thread hands it over. The planes are
coded one after another.

**The hardware.** testdesktop2, its own encode times, kube1 and kube2
down; the processor is the daemon's, the conversion and the pictures handed
to the GPU, the encode the GPU's:

| Link | Picture | Processor | Bytes | PSNR | p10 | Frames a second |
|---|---|---:|---:|---:|---:|---:|
| 100 Mbit/s, the twelve | H.264 4:2:0 | 8.1 s | 81.2 MB | 46.8 dB | 45.7 dB | 17.9 |
| | three planes | 20.4 s (2.51×) | 73.9 MB (−9%) | 49.6 dB | 48.4 dB | 15.1 |
| 10 Mbit/s, the 1920x1080 six | H.264 4:2:0 | 1.5 s | 12.1 MB | 45.9 dB | 44.2 dB | 13.9 |
| | three planes | 4.6 s | 11.1 MB | 48.6 dB | 46.8 dB | 12.6 |
| 5 Mbit/s, the 1920x1080 six | H.264 4:2:0 | 1.4 s | 7.6 MB | 46.1 dB | 44.2 dB | 11.3 |
| | three planes | 4.3 s | 7.5 MB | 48.7 dB | 46.5 dB | 10.8 |

At 1920x1080 the planes keep up with every sample, the video at 24.5
frames a second where the 4:2:0 video has 24.7. At 2880x1800@2 the GPU does
not: the window 13.7 frames a second against 24.5, the video 8.4 against
22.6, the browser's scroll 13.4 against 16.7, and the fewer frames are
fewer bytes, so the twelve come to 9% under the video's. With every encode
held to 10 ms, as fast at every size, they come to 20% over it (97.2 MB
against 81.3, 49.6 dB against 46.8): the bytes of a picture 2.8 dB finer.
`U` and `V` cost the hardware's planes nothing like libx264's below
refinement 3: its drag is 0.22 MB at every link.

**Through an encoding agent.** The three planes coded by an agent, each
plane a stream of its own, a connection
([Through an encoding agent, three of its streams](architecture.md#as-h264-at-444-in-three-planes)):
the daemon on testdesktop and the agent on testdesktop2, a guest and a
container of one host, with kube1 and kube2 down. Each run was a 20 s
session of the 1920x1080 video sample playing full screen at its 25 frames
a second, so every frame changes all three planes, with the agent's
pictures packed, copied, and in the memory the two share. Each row is
the mean of two passes, and the processor is user and system time:

| Agent's pictures | Picture | Frames | Daemon | Agent | Across the link | To the client |
|---|---|---:|---:|---:|---:|---:|
| packed | H.264 4:2:0 | 505.5 | 2.26 s | 2.26 s | 735 MB | 66.4 MB |
| | three planes | 494 | 5.99 s | 5.57 s | 1177 MB (1.60×) | 76.4 MB |
| copied | H.264 4:2:0 | 505.5 | 1.66 s | 1.37 s | 1578 MB | 66.2 MB |
| | three planes | 505.5 | 4.92 s | 4.11 s | 4724 MB (2.99×) | 77.1 MB |
| shared | H.264 4:2:0 | 506.5 | 1.40 s | 1.01 s | — | 66.2 MB |
| | three planes | 507 | 4.12 s | 3.04 s | — | 77.3 MB |

The three connections keep the video's frames, all but 2% of them where
the agent's pictures are packed. The agent's GPU took 8.1 ms a frame for
`Y`, 6.0 for `U` and 6.1 for `V`, one after another, where the 4:2:0
video's frame took 8.2. The daemon's processor is about three times the
video's, as it is with its own hardware, mostly the conversion into three
planes. Packed, the planes cross in 1.6 times the video's bytes, because
`U` and `V` are smooth and their flat chroma packs to nearly nothing.
Copied, they cross in 3 times, chroma and all, about 1.9 Gbit/s at 25
frames a second. The client gets 16% more bytes than for the video, on a
sample in colour everywhere, for the finer picture.
One connection carrying all three planes would save a plane's chroma and
two round trips a frame. It would not get back a frame the three
connections lose, so it is not built.

### Beside the progressive tiles, whole sessions

Measured on 2026-12-03, to judge whether libx264's planes could stand in
for the progressive tiles: the walks above are of 120 frames each and stop
at 2880x1800@2, so the whole window and mixed sessions were walked, and
the six samples at 3840x2160@2. Over every run the planes show the desktop
5 to 10 dB finer while it moves and 2 to 5 dB finer once it is still. At
5 Mbit/s they keep more frames than the tiles on every session, and at 10
on all but the window at 1920x1080, since a tile spends more bytes than a
P frame at its quality. Where the
link has room and much of a large desktop moves, the planes are held to
what four processors code: 8 to 12 frames a second at 2880x1800@2 and
3840x2160@2 where the tiles keep 12 to 21, and a video full screen at
3840x2160@2 at 3. There the 4:2:0 video keeps two thirds of the tiles'
frames or more, at 3 to 9 dB finer. The planes take 2.3 to 6.3 times the
tiles' processor, two to three times the video's. In the browser it is
the other way round: the browser's hardware decodes the planes, and the
tiles cost the page 1.9 to 6.1 times their processor.

**How.** lab1 (the instance of 2026-12-03: four vCPUs of an AMD EPYC
9845, four cores of one thread, 8 GB), idle and alone, swap off, 0.0.147,
libx264 with the machine's own encode times, one run after another:
`walk-sim`, `walk-sim --planes` and `tiles-walk-sim` over the window
captures at 1920x1080, 2880x1800@2 and 3840x2160@2 (20 s) and the mixed
sessions at 1920x1080 and 2880x1800@2 (300 s) at 5, 10 and 25 Mbit/s,
once; and over the six samples at 3840x2160@2 at 100 Mbit/s, twice, the
second round in the reverse order, and at 10, once. The busiest second is
the most processor any one second of the session's timeline took, 100%
one core. The runs and the script are the artifacts'
`bench/planes-vs-tiles-20261203/`.

**The sessions.** The planes, then the progressive tiles, the 4:2:0
video's in brackets:

| Session | Link | Frames a second | Shown p95 | PSNR | PSNR at the end | Processor | Busiest second |
|---|---|---|---|---|---|---|---|
| window 1920x1080 | 5 | 15.8 / 11.4 (18.9) | 550 / 392 ms | 35.7 / 29.3 dB | 47.9 / 45.0 dB | 46 / 10% | 70 / 14% |
| | 10 | 18.1 / 23.3 (22.9) | 192 / 148 ms | 39.5 / 30.5 dB | 47.7 / 45.0 dB | 52 / 20% | 69 / 24% |
| | 25 | 21.5 / 25.6 (25.3) | 150 / 66 ms | 44.3 / 36.7 dB | 47.6 / 45.0 dB | 66 / 26% | 85 / 30% |
| window 2880x1800@2 | 5 | 6.2 / 4.8 (10.0) | 1169 / 443 ms | 36.2 / 31.8 dB | 49.6 / 47.4 dB | 48 / 9% | 67 / 15% |
| | 10 | 12.3 / 11.0 (18.1) | 373 / 398 ms | 38.6 / 32.1 dB | 49.4 / 47.4 dB | 84 / 19% | 117 / 26% |
| | 25 | 12.4 / 21.2 (19.1) | 253 / 145 ms | 44.2 / 35.4 dB | 49.1 / 47.4 dB | 92 / 35% | 122 / 42% |
| window 3840x2160@2 | 5 | 3.6 / 3.2 (8.0) | 2117 / 1176 ms | 36.3 / 31.9 dB | 49.5 / 47.0 dB | 56 / 11% | 96 / 23% |
| | 10 | 7.1 / 4.9 (9.1) | 850 / 530 ms | 38.2 / 32.7 dB | 49.5 / 47.0 dB | 94 / 15% | 143 / 28% |
| | 25 | 8.3 / 18.0 (16.2) | 358 / 205 ms | 43.2 / 32.7 dB | 49.2 / 47.0 dB | 120 / 51% | 157 / 63% |
| mixed 1920x1080 | 5 | 11.4 / 8.9 (14.3) | 313 / 465 ms | 41.4 / 35.7 dB | 52.2 / 47.0 dB | 31 / 7% | 98 / 20% |
| | 10 | 13.0 / 12.8 (15.0) | 200 / 241 ms | 42.2 / 35.1 dB | 52.0 / 47.0 dB | 39 / 11% | 136 / 31% |
| | 25 | 12.8 / 15.6 (15.2) | 222 / 133 ms | 45.8 / 36.2 dB | 52.2 / 47.0 dB | 44 / 17% | 142 / 61% |
| mixed 2880x1800@2 | 5 | 6.0 / 5.2 (9.2) | 649 / 983 ms | 43.4 / 39.8 dB | 52.4 / 47.6 dB | 45 / 10% | 116 / 35% |
| | 10 | 8.6 / 7.4 (13.3) | 409 / 507 ms | 42.7 / 38.9 dB | 52.4 / 47.6 dB | 63 / 13% | 150 / 41% |
| | 25 | 8.6 / 12.1 (12.9) | 373 / 201 ms | 47.1 / 37.3 dB | 52.6 / 47.6 dB | 73 / 28% | 183 / 70% |

On the mixed sessions the planes keep more frames than the tiles at 5 and
10 Mbit/s and show the changes sooner, 313 ms at the 95th percentile
against 465 at 1920x1080 over 5 Mbit/s; at 25 the video's minutes take
them below the tiles, 12.8 frames a second against 15.6, and 8.6 against
12.1 at 2880x1800@2. The tiles' pictures at the end are their upgrades
to the full stage, 45.0 to 47.6 dB; the planes' are the settle frame's,
47.6 to 52.6.

**The samples at 3840x2160@2, at the ceiling.** Two rounds' mean:

| Picture | Processor | Bytes | PSNR, the six's mean | Window, frames a second | Video, frames a second | Video, shown p50 |
|---|---:|---:|---:|---:|---:|---:|
| H.264 4:2:0 | 19.4 s | 79.8 MB | 48.5 dB | 22.9 | 11.3 | 175 ms |
| three planes | 39.2 s (2.0×) | 53.4 MB | 50.3 dB | 10.5 | 3.0 | 628 ms |
| progressive tiles | 17.9 s (0.92×) | 107.8 MB | 40.6 dB | 23.1 | 17.4 | 136 ms |

The planes' bytes are fewer for the frames they do not code: the window
57 frames of the tiles' 125, the video 20 of 104. Of the samples that do
not move all over, the planes keep the video's frames at 1.6 to 3.5
times its processor, the drag the most: 5.6 s where the video's is 1.6
and the tiles' 0.75. At 10 Mbit/s the window and the video fall to 2.9 and
1.2 frames a second, against the tiles' 4.7 and 3.7 and the video's 5.1
and 2.0.

**In the browser.** For reference, what the page spends on each, the
H.264 decoded by the browser's hardware: wlshare on lab1 under a headless
sway at 1920x1080 replaying the mixed session's MP4 full screen, through a
local zDesk gateway to Chrome 158 on an M2 Max, the picture chosen at the
picker; over 30 s of each part, the processor of all of Chrome's processes,
two rounds' mean, 100% one core. The replay is the session coded at 4:2:0,
so its colour is smoother than a desktop's:

| Part | Picture | Batches a second | Mbit/s | Chrome | GPU process | Renderer |
|---|---|---:|---:|---:|---:|---:|
| desk work, from 20 s | H.264 4:2:0 | 27.7 | 3.84 | 25.6% | 15.6% | 6.4% |
| | three planes | 27.5 | 3.88 | 35.4% | 24.1% | 7.7% |
| | progressive tiles | 27.9 | 11.93 | 68.7% | 47.6% | 18.1% |
| the video in a window, from 125 s | H.264 4:2:0 | 27.7 | 18.75 | 24.6% | 11.7% | 6.9% |
| | three planes | 27.8 | 20.94 | 38.5% | 23.3% | 8.6% |
| | progressive tiles | 28.9 | 18.15 | 85.6% | 58.2% | 24.5% |
| the video full screen, from 165 s | H.264 4:2:0 | 27.5 | 40.20 | 25.9% | 9.3% | 7.0% |
| | three planes | 23.3 | 32.36 | 29.1% | 13.8% | 7.2% |
| | progressive tiles | 23.0 | 32.11 | 177.2% | 123.6% | 49.3% |

The planes cost the page 1.1 to 1.6 times the 4:2:0 video's processor,
three hardware decodes and the draw that puts them together; the tiles 2.7
to 6.8 times it, their wavelets decoded on the page's threads and every
tile's pixels handed to the GPU, so that a video full screen takes nearly
two cores of the Mac where the planes take less than a third of one. The
runs are the artifacts' `bench/planes-vs-tiles-20261203/browser/`.

## HEVC at 4:4:4 in hardware

Measured on 2026-12-02. HEVC at 4:4:4 from a hardware encoder is what the
roadmap has for text's colour in one stream
([HEVC 4:4:4](roadmap.md#texts-colour-on-the-whole-desktop-stream)),
libx265 being no option
([HEVC at 4:4:4 in software](#hevc-at-444-in-software)). The question was
what the hardware encoders at hand other than Intel's code of it, an Apple
silicon Mac's through VideoToolbox and NVIDIA's through NVENC on two
cards, and whether each machine's hardware decoder takes what the others
coded. All three code it at 8 and at 10 bits, set for low delay and with
no frame reordered, at every size tried up to 7680x4320. Of fifteen
streams, five an encoder, at 1920x1080 and 3840x2160, each one's hardware
decoder gives the frames libavcodec gives, byte for byte; nothing larger
was decoded on another machine. What it costs and what picture it gives for
its bytes is not measured: every stream here is FFmpeg's `testsrc2`, not a
desktop, and none was timed, so a setting for low delay is a setting and
says nothing of whether an encoder keeps up at a size.

**How.** The Mac is an M2 Max on macOS 27.2.1, its encoder and decoder
reached through VideoToolbox's own API with hardware required of both,
the encoder's `RealTime` set and its frame reordering off, the profile,
chroma and depth of what it codes read out of the stream's own parameter
set. The cards are a Tesla T4 (Turing, an AWS g4dn.xlarge) and an
L4 (Ada, a g6.xlarge), each on Debian 13 with its `non-free` driver
550.163.01, through Debian's FFmpeg 7.1.5: `hevc_nvenc` at preset `p4`
tuned `ull` with no B-frames, and for the decoder the `cuda` hwaccel with
its frames kept on the card until they are downloaded, so that a fall back
to software fails rather than passes. The image's cloud kernel has no DRM
and its headers were gone from the archive, so each instance was put on
Debian's standard kernel and the driver built for that. The software
decoder is libavcodec's, FFmpeg 9.0.2's on the Mac and 7.1.5's on the
cards, which agree on every stream. The probes, the fifteen streams and the
output are the artifacts' `bench/hevc-444-hardware-20261202/`.

**What each codes.** Every 4:4:4 stream of all three is the range
extensions' profile (`general_profile_idc` 4), Main 4:4:4 or Main 4:4:4 10.

| | The Mac, VideoToolbox | T4, NVENC | L4, NVENC |
|---|---|---|---|
| 4:4:4 at 8 bits | yes | yes | yes |
| 4:4:4 at 10 bits | yes | yes | yes |
| 2880x1800, 3840x2160, 5120x2880, 7680x4320 at 8 bits | yes | yes | yes |
| 7680x4320 at 10 bits, 8192x8192 at 8 | not tried | yes | yes |
| Set for low delay (`RealTime`; `-tune ull -bf 0`), untimed | taken | taken | taken |
| No frame reordered in the stream | none | none | none |
| Full range, flagged in the stream | yes | yes | yes |
| From RGB, the encoder converting | 4:2:0, and 4:4:4 once the profile is asked | 4:2:0, and 4:4:4 with `-rgb_mode yuv444` | the same |
| Lossless at 4:4:4 | not tried | yes | yes |
| 4:2:2 at 10 bits | yes | not tried | not tried |

- The Mac's hardware encoder lists `HEVC_Main444_AutoLevel` and
  `HEVC_Main44410_AutoLevel` among its profiles, neither of which the SDK's
  header declares, and codes 4:4:4 unasked from a biplanar 4:4:4 buffer
  (`444v`, `444f`, `x444`, `xf44`). From BGRA or AYUV it codes 4:2:0 until
  the first of those is set; packed `v308` it refuses. The profile
  decides the depth: an 8-bit buffer under Main 4:4:4 10 is coded at 10
  bits, a 10-bit one under Main 4:4:4 at 8. 7680x4320 is level 6.
- FFmpeg 9.0.2's `hevc_videotoolbox` names neither profile, and from
  frames in memory it codes 4:2:0 whatever it is handed, `yuv444p` and
  `nv24` alike. Handed a VideoToolbox frame (`-vf format=nv24,hwupload`,
  software refused) it codes 4:4:4 at 8 bits; a `p410le` frame uploaded
  the same way comes out 4:2:0 at 10. So FFmpeg reaches the 8-bit stream
  on a Mac, by that path alone, and the 10-bit one and the choice of
  profile are VideoToolbox's own API.
- NVENC takes planar 4:4:4 at 8 and at 16 bits, and planar RGB as it is,
  which it codes as GBR. Both cards give streams within a fraction of a
  percent of each other's size at 1920x1080. FFmpeg 7.1 hands `hevc_nvenc`
  no 4:2:2, converting it to 4:4:4, so 4:2:2 was not put to either card.
- AV1 at 4:4:4 is refused by the L4's `av1_nvenc`; the T4 has no AV1
  encoder.

**Each other's streams.** Five streams an encoder: 1920x1080 at 8 bits, at
8 bits full range and at 10 bits, 30 frames each, and 3840x2160 at 8 and at
10 bits, 10 frames each, one key frame and the rest predicted; none of
the larger sizes above. Each decoded by each machine's hardware and its
frames held to libavcodec's of the same stream:

| Decoded by | The Mac's streams | The T4's | The L4's |
|---|---|---|---|
| The Mac, VideoToolbox | the same bytes | the same bytes | the same bytes |
| T4, NVDEC | the same bytes | the same bytes | the same bytes |
| L4, NVDEC | the same bytes | the same bytes | the same bytes |

The Mac's decoder hands back 10 bits packed (`p444`) unless the unpacked
layout (`x444`) is asked for, and the unpacked is what was compared, the
packed never read; NVDEC gives ten bits in the high end of sixteen. The
Mac's own streams are 46 to 47 dB from their sources.

**What it leaves.** The speed of any of them, their bytes for a picture
against libx264's and the tiles' on the samples, a stream with B-frames,
one above 3840x2160 decoded on another machine, and a browser's decoder on
these streams: what browsers make of HEVC at
4:4:4 is the decoders' table of
[HEVC at 4:4:4 in software](#hevc-at-444-in-software), on other streams.
Intel's `VAProfileHEVCMain444`, the roadmap's, was not among the machines.

## HEVC at 4:4:4 in hevc-wasm's shape

Measured on 2026-12-03. hevc-wasm decodes HEVC in a page whose browser's
decoder takes no 4:4:4 (Chrome on a GPU without it, for one), but only the
one shape of stream a High Performance Mac's Screen Sharing sends: 4:4:4 at
8 bits, one slice a picture with its rows of coding tree blocks as a
wavefront, I and P pictures with short-term references, and none of
scaling lists, weighted prediction, reference list modification, temporal
motion vector prediction, sign hiding, transform skip or the rest it
refuses by name. The question was whether a Mac's hardware encoder, reached
through VideoToolbox's API as an encoding agent would reach it, codes that
shape. It does, in low-latency mode
(`kVTVideoEncoderSpecification_EnableLowLatencyRateControl`), the mode the
agent's H.264 encoder already opens for its quantizer on every frame
([The encoding agent](architecture.md#the-encoding-agent)), and it does not
otherwise: the session's default, the stream of
[HEVC at 4:4:4 in hardware](#hevc-at-444-in-hardware), has scaling lists,
which hevc-wasm refuses at the first unit. In that mode every stream tried,
eight desktop samples at four quantizers and five other sizes, decodes in
hevc-wasm's native harness to libavcodec's frames byte for byte, and a
sample of them the same in its WebAssembly module in Chrome. What it costs
and what picture it gives for its bytes is not measured.

**How.** The M2 Max of the section above, macOS 27.2.1, VideoToolbox's
own API from Swift, hardware required, `HEVC_Main444_AutoLevel`, real time,
no frame reordering, from the biplanar 4:4:4 buffer at full range.
hevc-wasm at `c978315`, six commits past its release 0.0.18, its
native harness `hevc-bench`, the decoder crate the WebAssembly module is
built from, on four threads; libavcodec FFmpeg 9.0.2's. A stream passes
when `hevc-bench` decodes all of it and each picture's MD5 is
libavcodec's. The samples are eight of `frame-samples`
(terminal at 1280x800 and 1920x1080, browser, drag, video and uncover at
1920x1080, browser at 2880x1800@2, drag at 3840x2160@2), converted to
full-range BT.709 4:4:4, each at quantizers 18, 30, 42 and 51 handed in on
every frame (`kVTEncodeFrameOptionKey_BaseFrameQP`, which the session says
it takes) with an IDR asked at frames 0 and 60; and the browser's first 30
frames scaled to 1366x768, 1281x721, 640x360, 130x66 and 5120x2880, sizes
the coding tree blocks do not divide and one above 4K, at quantizer 30. The
probes, the run and the streams at quantizer 30 are the artifacts'
`bench/hevc-wasm-shape-20261203/`.

**The shape, by setting.** testsrc2 at 1920x1080, 30 frames:

| | Scaling lists | Weighted prediction | List modification | hevc-wasm |
|---|---|---|---|---|
| The session's default | on | on | present | refused, scaling lists |
| `QuantizationScalingMatrixPreset` 0 | the session refuses the setting | | | refused |
| Low-latency mode | off | off | absent | decodes, libavcodec's frames |
| Low-latency mode, a quantizer on every frame | off | off | absent | decodes, libavcodec's frames |
| Screen Sharing's, captured 2026-10-12 | off | off | absent | decodes |

The encoder's session lists `QuantizationScalingMatrixPreset` and
`EnableWeightedPrediction` among its properties, neither in the SDK's
headers; it refuses the first (`kVTPropertyNotSupportedErr`), and the
second, off already, leaves the default session's stream as it was. In
low-latency mode the stream's every other field hevc-wasm reads is
Screen Sharing's: Main 4:4:4 (`general_profile_idc` 4), 32x32 coding tree
blocks, the wavefront with an entry point a row, one slice a picture,
temporal motion vector prediction enabled in the SPS and off in every
slice, no AMP, sign hiding or transform skip, full range flagged.

NVIDIA's streams of the section above, at 8 bits on the T4 and the L4
(`hevc_nvenc -preset p4 -tune ull -bf 0`), are not the shape: hevc-wasm
refuses each at its first unit for asymmetric motion partitions, and they
have transform skip on and no wavefront besides, their coding tree blocks
32x32 in one slice. NVENC was not tried at other settings.

**The samples.** Every stream decodes, every picture libavcodec's:

| Sample | Pictures | Bytes at 18 | at 30 | at 42 | at 51 |
|---|---|---|---|---|---|
| terminal-1280x800 | 120 | 482,509 | 295,955 | 127,876 | 31,013 |
| terminal-1920x1080 | 120 | 620,251 | 387,136 | 166,956 | 41,222 |
| browser-1920x1080 | 120 | 5,887,430 | 3,572,979 | 1,517,499 | 439,300 |
| drag-1920x1080 | 120 | 269,486 | 166,412 | 94,959 | 48,963 |
| video-1920x1080 | 120 | 19,706,003 | 3,709,682 | 625,944 | 194,244 |
| uncover-1920x1080 | 48 | 388,120 | 242,325 | 116,773 | 38,362 |
| browser-2880x1800@2 | 120 | 17,802,519 | 9,579,673 | 3,901,873 | 1,747,217 |
| drag-3840x2160@2 | 120 | 594,506 | 365,426 | 199,170 | 123,619 |

The browser's 30 frames at 1366x768, 1281x721, 640x360, 130x66 and
5120x2880 decode the same, cropped to their size by the stream's
conformance window. The bytes are a stream's at a fixed quantizer and are
not set against anything here: the samples' other streams in this document
are at the dial's quantizers, not these.

**In Chrome.** The WebAssembly module itself, built from the same commit
(`./build.sh`), in Chrome 158 on the same Mac with a fresh profile, the
page cross-origin isolated: the module in a decode worker with a pool of
four threads, as zDesk's page runs it, a unit at a time, each picture's
SHA-256 (`crypto.subtle`) held to that of libavcodec's frame. A sample of
the streams above, every sample's at quantizer 30 (terminal, browser,
video, uncover and drag at 1920x1080, browser at 2880x1800@2, drag at
3840x2160@2) and the browser at 1281x721 and 5120x2880, decodes to
libavcodec's frames, every picture; the default session's stream is
refused for its scaling lists, as natively. The page's times a picture
are not given: the machine was not idle. The page and its run are the
artifacts' `bench/hevc-wasm-shape-20261203/browser/`.

**What it leaves.** The encoder's time a frame at each size, the bytes and
the picture against H.264 in three planes and the tiles at the dial's
quantizers, the module's time a picture in a browser on an idle machine,
the streams outside the sample in the browser, a browser other than
Chrome, and a Mac other than the M2 Max or a macOS other than 27.2.1.

## The processor ahead of the bytes

Measured on 2026-11-12. The software encoder runs on a host with no GPU for
it, beside the desktop it shares, and what it had been set by was bytes:
`superfast` and the wide search send two fifths of `ultrafast`'s. The
question was what libx264 can give up to take less of the processor, the
bytes and the picture counting for less than that. The hardware's encoder
is not in this: its settings are as they were.

**How.** lab1 (four vCPUs of an AMD EPYC Rome, two cores of two threads, 8
GB, the instance of that day), idle and alone, swap off, so libx264 had two
threads. The figures below are of the same runs made again on 2026-11-17,
once the video and window samples were recut to the first explosion at its
peak, where they had been its growth out of a black picture: the same
builds, on lab1 rebuilt that day (four vCPUs of an AMD EPYC Milan, two cores
of two threads, 8 GB), every bench again so that a table is of one machine;
the samples that did not change gave their bytes of before to the byte.
`motion-bench --libx264` over `frame-samples`' terminal, drag, uncover,
browser and video at 1920x1080 and 3840x2160@2, 120 frames each (uncover's
48–49), `WLSV` held at wlshare's dial (90, QP 18): each setting over every
sample before the next, twice, the lower processor time kept. The settings
were changed one at a time from the encoder as it stood (`superfast`, the
multi-hexagon over 128, a constant quantizer, CABAC), then together. The
figures are geometric means over the ten samples against that encoder: the
processor time a frame, the bytes, and how far the page was from the desktop
while it moved, the PSNR over B, G and R. What was taken was then run at
dials 50 and 20, once, and over the longer captures. The runs, their scripts
and every table are the artifacts' `bench/x264-cpu-20261112/`.

**What it showed.**

| Setting | CPU a frame | still (terminal, drag, uncover) | browser | video | Bytes | dB moving |
|---|---:|---:|---:|---:|---:|---:|
| CAVLC in CABAC's place | 0.93 | 0.96 | 0.93 | 0.84 | 1.08 | 0.00 |
| no sub-pixel search | 0.86 | 0.82 | 0.89 | 0.95 | 1.04 | −0.06 |
| the deblocking filter off | 0.96 | 0.96 | 0.96 | 0.95 | 1.00 | +0.12 |
| no 8×8 transform | 1.01 | 1.01 | 0.99 | 1.02 | 0.98 | +0.09 |
| no intra partitions in a P frame | 1.00 | 1.00 | 1.01 | 0.97 | 1.05 | −0.10 |
| the search over 64 | 0.99 | 0.99 | 1.12 | 0.87 | 1.16 | −0.04 |
| the search over 32 | 0.98 | 0.95 | 1.32 | 0.82 | 1.30 | −0.07 |
| a diamond search over 16 | 1.03 | 1.02 | 1.46 | 0.75 | 2.56 | −0.19 |
| one thread where two | 0.95 | 0.95 | 0.94 | 0.97 | 0.98 | −0.01 |
| CAVLC and no sub-pixel search | 0.76 | 0.75 | 0.78 | 0.78 | 1.13 | −0.06 |
| and the filter off: **taken** | 0.73 | 0.71 | 0.75 | 0.74 | 1.12 | +0.05 |
| and no intra partitions in a P frame | 0.73 | 0.74 | 0.74 | 0.69 | 1.17 | −0.14 |
| `ultrafast`, the search over 128 | 0.71 | 0.71 | 0.75 | 0.69 | 1.25 | −0.20 |
| `ultrafast` as it comes | 0.60 | 0.67 | 0.62 | 0.42 | 3.06 | −0.23 |

- **Three settings carry it.** With no sub-pixel search x264 makes no
  half-pel planes, three more pictures filtered out of every one it codes
  whatever changed in it, which is most of a frame's work where little of a
  desktop moved: 18% off the still samples. CAVLC is 16% off a video, whose
  bytes are what CABAC is paid by. The deblocking filter is 4–5%, and at
  this dial the page is closer without it.
- **The wide search stays.** A shorter one takes 13–25% off a video and
  nothing else: a scroll it does not find costs more of the processor to
  code than the search did, 1.1 to 1.5 times, for 2 to 5 times the bytes,
  and under the diamond a dragged window is 9 to 20 times its bytes.
  `ultrafast` as it comes is
  the least of the processor, four tenths of a video's, for three times the
  bytes over the samples and 6.6 times a scroll's.
- **What was left.** The intra partitions and the 8×8 transform, the rest of
  what `superfast` has over `ultrafast`: giving both up is 3% less of the
  processor for 12% more bytes and a quarter of a decibel.
- **Down the walk** what was taken is 0.74 of the processor time at dials 50
  and 20, for 1.18 and 1.19 times the bytes. The page is 0.2 dB further off
  there, most of it video, which is 0.5–0.6 dB coarser at the ceiling, 1.0
  at 50 and 0.7 at 20; without the filter's part, the other two settings
  alone, a video is 0.2–0.4 dB coarser at every dial.
- **The tiles' regions**, the same encoder at wlshare's dial: the held
  picture's processor time over the samples is 0.91 of what it was, a video's
  0.81, for 1.05 times its bytes, the rest of its time being its stills.

What was taken, at wlshare's dial, `WLSV`:

| Sample | CPU ms a frame | p95 | KB a frame | dB moving |
|---|---|---|---|---|
| `terminal-1920x1080` | 3.8 → 2.7 (−29%) | 4.0 → 3.7 | 4.4 → 4.6 | 51.6 → 51.7 |
| `terminal-3840x2160@2` | 15.5 → 11.3 (−27%) | 16.5 → 15.6 | 11.4 → 11.5 | 52.9 → 53.1 |
| `drag-1920x1080` | 4.8 → 3.2 (−33%) | 6.8 → 3.8 | 1.5 → 1.7 | 50.4 → 50.4 |
| `drag-3840x2160@2` | 16.8 → 12.4 (−26%) | 18.8 → 15.2 | 2.8 → 3.4 | 52.0 → 52.0 |
| `uncover-1920x1080` | 5.6 → 3.9 (−31%) | 7.8 → 5.5 | 8.7 → 9.1 | 46.6 → 46.7 |
| `uncover-3840x2160@2` | 19.9 → 14.5 (−27%) | 22.7 → 15.9 | 19.0 → 20.4 | 50.8 → 51.1 |
| `browser-1920x1080` | 8.1 → 6.2 (−24%) | 13.4 → 9.5 | 14.8 → 16.3 | 44.5 → 44.7 |
| `browser-3840x2160@2` | 46.0 → 34.2 (−26%) | 82.5 → 60.7 | 111.5 → 118.7 | 47.5 → 48.2 |
| `video-1920x1080` | 17.6 → 12.6 (−29%) | 23.9 → 17.1 | 92.0 → 115.4 | 42.9 → 42.3 |
| `video-3840x2160@2` | 67.9 → 52.7 (−22%) | 90.4 → 72.6 | 214.6 → 270.2 | 45.1 → 44.6 |

Over more of a desktop than the samples, once each: the walk and the minutes
at the desk (`mixed`) whole, the video in a window, and the small movements
(`small`, `many`), at 1920x1080 and 2880x1800@2; the window is its sample,
120 frames. The processor time is as the samples had it, 0.70 of what it was
and 0.65 to 0.79 by capture, and the bytes are more than theirs: 1.27 times,
the walk 1.15–1.16, `small` and `mixed` 1.20–1.25, the window 1.27–1.28, and
`many`, which sends the fewest, 1.5. The held picture over the same
captures: 0.85 of the processor time for 1.14 times the bytes, 0.10 dB
further off.

| Capture | CPU ms a frame | p95 | KB a frame | dB moving |
|---|---|---|---|---|
| `walk-1920x1080` | 16.9 → 12.4 (−27%) | 33.2 → 24.2 | 74.4 → 86.6 | 43.9 → 43.5 |
| `walk-2880x1800@2` | 45.6 → 36.1 (−21%) | 92.5 → 77.9 | 147.3 → 169.1 | 45.5 → 45.1 |
| `window-1920x1080` | 8.7 → 5.6 (−35%) | 10.6 → 6.6 | 37.6 → 48.0 | 43.6 → 44.4 |
| `window-2880x1800@2` | 17.4 → 11.3 (−35%) | 20.7 → 13.0 | 63.9 → 80.9 | 44.0 → 43.9 |
| `small-1920x1080` | 4.0 → 2.7 (−32%) | 5.9 → 4.2 | 1.3 → 1.6 | 44.4 → 44.3 |
| `small-2880x1800@2` | 10.3 → 6.9 (−32%) | 15.4 → 10.8 | 2.5 → 3.1 | 46.9 → 46.9 |
| `mixed-1920x1080` | 10.0 → 7.1 (−28%) | 18.6 → 13.4 | 35.8 → 44.9 | 42.1 → 42.1 |
| `mixed-2880x1800@2` | 26.8 → 19.6 (−27%) | 46.8 → 35.5 | 79.6 → 96.3 | 45.6 → 45.3 |
| `many-1920x1080` | 4.7 → 3.3 (−30%) | 6.8 → 4.6 | 4.1 → 6.0 | 43.7 → 43.7 |
| `many-2880x1800@2` | 11.8 → 8.7 (−26%) | 16.4 → 13.2 | 7.5 → 11.5 | 46.4 → 46.3 |

### The clock

`motion-bench`, `walk-sim` and `tiles-walk-sim` read the process's processor
clock around each encode, and read as libx264 returns it is short of what
libx264's other threads took: on lab1 at two threads, a frame of the
terminal at 1920x1080 read 1.7 ms where a profile, and the same run held to
one processor, say 4.8. What was missed was counted in whatever the process
did next, so a run's whole time was right and the encoder's share of it low,
by more the shorter the frame: a video's frame at 1920x1080 read 13.8 ms
where it is 17.5 (the recut sample, on lab1 rebuilt 2026-11-17). Left 2 ms
the clock has all of it, and since 2026-11-12 the three read it after 3 ms
of sleep, which takes no processor time. With that, two threads read 3–12%
over one on the terminal, the browser and video, and four 11–24%, which is
the sliced picture's own cost: the "four threads where two" above, 1.52
times the processor time, is 1.04 to 1.17 read this way. Every processor
time of libx264's in this document from before that day, on more than one
thread, is low the same way, the still samples' most, and a ratio between
two settings is off with it; the bytes and the decibels do not come from the
clock.


## The hardware beside libx264

Measured on 2026-11-12, once libx264 was set for the processor: what a host
whose GPU has an encoder sends, and how close its page is, beside a host
with none, at the same quantizer. As it then stood, the low-power encoder at
its driver's own quality level, the hardware sent twice libx264's bytes over
the samples; it has since been set for the bytes and the picture
([below](#the-level-and-the-encoder)), and the figures here are of the
encoder as it is.

**How.** testdesktop2 (two cores of an i5-8400T, its UHD 630 by iHD 25.2.3):
the shader encoder at the highest of its seven quality levels, which the
daemon finds there first, and the low-power encoder at the same level,
which is what a driver with no shader encoder has. `motion-bench`
over the ten samples of [the section above](#the-processor-ahead-of-the-bytes),
`WLSV` held at dials 90, 50 and 20 and the tiles picture held, by the
hardware and by `--libx264`, which has one thread on two cores, libx264's
twice, the bytes the same both times. The runs and the scripts are the
artifacts' `bench/hw-quality-20261112/`, and those of the encoder as it
stood `bench/x264-cpu-20261112/hardware-beside/`. The video's rows, and
what is summed over them, are of the video samples as recut on 2026-11-17,
the first explosion at its peak where they had been its growth out of a
black picture: run again on testdesktop2 that day by the same builds, which
gave the terminal's bytes of before to the byte
(`hw-quality-20261112/recut-20261117/`).

`WLSV` at wlshare's dial, libx264 → the shader encoder:

| Sample | KB a frame | × | dB moving |
|---|---|---:|---|
| `terminal-1920x1080` | 4.4 → 4.0 | 0.92 | 51.5 → 52.4 |
| `terminal-3840x2160@2` | 11.4 → 10.9 | 0.95 | 53.1 → 53.4 |
| `drag-1920x1080` | 1.6 → 1.4 | 0.89 | 50.3 → 51.0 |
| `drag-3840x2160@2` | 3.2 → 5.2 | 1.63 | 52.0 → 52.3 |
| `uncover-1920x1080` | 9.1 → 8.1 | 0.89 | 46.7 → 47.0 |
| `uncover-3840x2160@2` | 20.7 → 18.6 | 0.90 | 51.1 → 51.4 |
| `browser-1920x1080` | 14.9 → 9.9 | 0.66 | 44.7 → 44.8 |
| `browser-3840x2160@2` | 108.3 → 75.4 | 0.70 | 48.2 → 47.9 |
| `video-1920x1080` | 115.4 → 97.0 | 0.84 | 42.3 → 43.8 |
| `video-3840x2160@2` | 270.0 → 244.4 | 0.91 | 44.6 → 45.9 |

The shader encoder's bytes against libx264's down the walk, the geometric
mean of the two sizes, and how much closer its page is at each size, in dB:

| | dial 90 | 50 | 20 |
|---|---|---|---|
| terminal | 0.94, +0.8 and +0.3 | 0.91, −0.3 and −2.9 | 0.89, +0.1 and −1.4 |
| drag | 1.20, +0.7 and +0.3 | 1.20, −0.2 and −1.1 | 1.11, +1.2 and −0.6 |
| uncover | 0.90, +0.3 and +0.3 | 0.84, +0.5 and +0.8 | 0.78, +0.4 and +0.3 |
| browser | 0.68, +0.2 and −0.3 | 0.71, +1.1 and +0.4 | 0.69, +1.0 and +0.2 |
| video | 0.87, +1.5 and +1.3 | 0.77, +1.2 and +1.1 | 0.78, +1.1 and +0.9 |
| all ten | 0.90, +0.5 | 0.87, +0.1 | 0.84, +0.3 |

The low-power encoder's, the same way:

| | dial 90 | 50 | 20 |
|---|---|---|---|
| terminal | 1.28, +0.2 and −0.2 | 1.07, −1.2 and −3.3 | 1.00, −0.3 and −1.4 |
| drag | 4.37, −0.9 and −0.7 | 4.02, −1.2 and −1.6 | 3.37, −0.2 and −1.0 |
| uncover | 1.13, +0.1 and −0.1 | 0.97, −0.5 and −0.1 | 0.92, −0.3 and −0.1 |
| browser | 1.01, +0.1 and −0.4 | 0.87, +0.3 and −0.5 | 0.85, +0.6 and −0.1 |
| video | 0.88, +1.3 and +1.0 | 0.70, +0.6 and +0.5 | 0.72, +0.7 and +0.5 |
| all ten | 1.41, 0.0 | 1.20, −0.7 | 1.14, −0.2 |

- **The shader encoder sends fewer bytes than libx264 for a closer page.** A
  tenth to a sixth fewer over the ten, nine of them fewer at the ceiling,
  the page half a decibel closer there. A video is an eighth fewer and a
  fifth fewer down the walk, 0.9 to 1.5 dB closer: it has the CABAC, the
  search to a fraction of a pixel and the deblocking filter libx264 gave up
  for the processor. A scrolled page is three tenths fewer at every dial.
- **A dragged window is the one it loses**, by a tenth to a fifth: at
  wlshare's dial 5.2 KB a frame to libx264's 3.2 at 3840x2160@2, and fewer
  than libx264's at 1920x1080.
- **The terminal at 3840x2160@2 is further down the walk**: 2.9 dB at dial
  50 and 1.4 at 20 by the shader encoder, 3.3 and 1.4 by the low-power one.
- **The low-power encoder is level with libx264 but for the drag**: a
  scroll in its bytes at the ceiling and a seventh fewer down the walk, a
  video in an eighth to three tenths fewer, a terminal and an uncovered
  window in up to 1.3 times at the ceiling and the same down the walk, and
  a dragged window in 3 to 5 times, of few: 6 and 16 KB a frame.
- **The tiles' regions.** Five of the ten samples' held pictures have no
  region, and are the same bytes by either. Over the ten the shader
  encoder's is 0.94 of libx264's bytes: a video 0.86 to 0.93 of them and 1.1
  to 1.5 dB closer, the scroll at 3840x2160@2 0.68 and 0.3 dB further, the
  terminal and the uncovered window at that size within a few hundredths,
  the terminal 1.3 dB further. The low-power encoder's is 0.98: the scroll
  0.94, the terminal 1.07.

### The level and the encoder

The hardware's encoder was the low-power one first, at whatever quality
level its driver chose, and sent 2.13 times libx264's bytes over the ten
samples at wlshare's dial, 1.80 at dial 50 and 1.67 at 20, its page 0.2 to
0.9 dB further: a scroll in 2.8 times, a dragged window in 12. Since
2026-11-12 the driver is asked for the highest of its quality levels, which
VA-API numbers 1, and the shader encoder is tried first. Each one's bytes
against what was sent before, and how much closer the page is, in dB, over
its samples:

| Dial 90 | Low-power, level 1 | Shader, the driver's level | Shader, level 1 |
|---|---|---|---|
| terminal | 1.00, −0.1 | 0.79, +0.1 | 0.73, +0.5 |
| drag | 0.36, +0.4 | 0.24, +1.7 | 0.10, +1.7 |
| uncover | 0.99, 0.0 | 0.82, 0.0 | 0.78, +0.3 |
| browser | 0.36, +0.5 | 0.31, +0.5 | 0.24, +0.6 |
| video | 1.00, 0.0 | 1.01, +0.1 | 0.99, +0.2 |
| all ten | 0.67, +0.2 | 0.55, +0.5 | 0.43, +0.7 |
| all ten, dial 50 | 0.67, +0.3 | | 0.49, +1.0 |
| all ten, dial 20 | 0.68, +0.3 | | 0.50, +0.8 |

- **The level is the search's reach.** At its driver's level the low-power
  encoder found nothing that had moved more than 160 pixels in a frame. A
  picture slid down by a distance each frame, at 1920x1080, was coded from
  the frame before through 160 pixels, and at 192 every frame was 731 KB,
  a keyframe's size or more; sideways through 128. The sample's page moves
  20 to 240 pixels a frame at 1920x1080, and twice that at 3840x2160@2:
  read out of the streams' own motion vectors, the frames that moved past
  the reach were half of them, with libx264's vector in 2 of 108, a fifth
  of each coded as intra, and were three quarters to four fifths of what
  the hardware sent over libx264. At level 1 the same picture slid 192 and
  256 pixels, down or sideways, is coded from the frame before, in 0.9 to
  1.5 times libx264's bytes for it, and the scrolled page in libx264's.
- **The shader encoder skips what the low-power one codes.** The dragged
  window was found by the low-power encoder, which had libx264's vector in
  109 of 119 frames at 1920x1080 and coded 8 times as many macroblocks as
  libx264, where libx264 skips them, at about 14 bytes each; and after a
  keyframe of a still page at 1920x1080 its next four frames are 38, 4.3,
  2.0 and 1.1 KB at either level, where libx264's are 136 bytes and 12
  each. The shader encoder's are 8.9 KB and about 0.2 each, and its drag a
  tenth of what the low-power encoder sent. Its slid picture is half to
  nine tenths of libx264's bytes at every distance from 128 pixels to 256.
- **What it costs is the GPU's time.** A frame at 3840x2160 comes back from
  the shader encoder at level 1 in 13.5 ms, and from the low-power one in
  15.2, where the low-power one at its driver's level took 10.6; at
  1920x1080 4.3 ms by either, where it took 3.0. The shader encoder runs on
  the execution units the desktop is drawn with, which the fixed-function
  block leaves alone.
- **Tried on the low-power encoder and not taken**, on the dragged window
  and the scrolled page at 1920x1080: the rectangles that changed, handed
  over as dirty ones, which changed no byte of the drag; trellis
  quantization, a third more bytes of the drag and a seventh more of the
  scroll; its rounding offsets, within 3% of the bytes for a page 0.2 to
  0.7 dB further; and the lowest quality level, a quarter more of the drag.

## The encoding agent's link

Measured on 2026-11-17 on the link the encoding agent was made for, a
virtual machine to its host's container
([The encoding agent](architecture.md#the-encoding-agent)): testdesktop, a
KVM guest of 4 vCPUs of an i5-8400T, idle, sending to testdesktop2, a
container on the same Proxmox host with its UHD 630 (VA-API, the shader
encoder), vmbr0 between them: virtio-net, the bridge, a veth. The
account's `RLIMIT_MEMLOCK` was the default 8 MiB.

**The link as it was.** A whole 1920×1080 picture, 3.11 MB, and a 20 kB
access unit back cross in 1.2–1.3 ms, for about 0.76 ms of the daemon's
system time and 0.77 ms of the agent's to read it. Compressing the
pictures on that link costs processor and time and saves bytes nobody is
short of: LZ4 at its fastest packs a scroll's picture in about 1.3 ms and a
camera's video in 3.7–4.3 ms, where the whole picture crosses raw in 1.3.

**`MSG_ZEROCOPY`.** A real stream to a real agent, every frame the whole
picture changed, 20 ms apart, the calling thread's system time around a
frame, its first 10 left out; `main` before it (`f0d1b1e`, a copying
`writev`) against it, each run twice or more. The access units were the
same, byte for byte, and a frame took as long:

| picture | copied, system ms a frame | zero-copy, system ms a frame | a frame, ms |
|---|---|---|---|
| 1920×1080 | 0.76–0.87 | 0.16–0.22 | 8.2–8.5 |
| 3840×2160 | 2.7–3.0 | 0.39–0.46 | 25.8–26.9 |

At 3840×2160 every call went zero-copy, 12 a frame of a megabyte at most,
none refused. One call of the whole 12 MB picture, before calls were cut to
a megabyte, was refused outright and the frame copied: the kernel charges a
call's whole length against `RLIMIT_MEMLOCK` before it sends any. With the
limit lowered to 2 MiB the first call goes and the rest of the frame is
copied, 2.4 ms; at 512 KiB every frame is copied, 2.8 ms.

**Shared memory.** The same stream, its picture in 64 MiB both machines
map (the guest's `ivshmem-plain` device, the container's bind mount of the
file behind it), against the same build's zero-copy socket, each run twice,
310 frames each, the first 10 left out of the daemon's figures. The daemon's
time is its thread's on a processor around a frame, to the nanosecond
(`CLOCK_THREAD_CPUTIME_ID`); the agent's is its process's, and the host's
`vhost-net` thread's, which moves the guest's packets onto the bridge, is
its own, both read from `/proc` over the whole run. The access units were the
same, byte for byte, and the encoder's own time (6.9 and 22 ms a frame) the
same, uploading the picture from the shared memory as from the agent's own:

| picture | daemon, ms a frame | agent | host's `vhost-net` | the three | a frame, ms |
|---|---|---|---|---|---|
| 1920×1080, socket | 0.24–0.25 | 2.9 | 1.1 | 4.2 | 8.2 |
| 1920×1080, shared | 0.43–0.47 | 2.0 | 0.1 | 2.5 | 7.5–7.7 |
| 3840×2160, socket | 0.49–0.53 | 9.7–9.8 | 3.6 | 13.9 | 25.5–25.6 |
| 3840×2160, shared | 1.56–1.71 | 6.5–7.1 | 0.1 | 8.2–8.9 | 23.6–24.1 |

The agent's figure is the encoder's work with the rest, which the shared
memory leaves as it was. What the daemon spent more, as first built, was its
copy of the picture into the device's memory, about 0.2 ms a 1920×1080
picture and 1 ms a 3840×2160 one, where a zero-copy send leaves its copy to
the host; what the host spends less, that copy and the agent's read, is six
to nine times as much, and every frame is back sooner by what they took.

**Converted straight into it.** The copy is gone since: the stream's planes
at the daemon are its picture in the device's memory, and the daemon
converts the desktop to NV12 there. Converting into the write-combined
mapping costs what converting into the daemon's own memory does (1.36 ms
against 1.39 a 1920×1080 picture, 5.26 against 5.27 a 3840×2160 one, in the
guest, alone). Measured the same way, the daemon's whole frame, the whole
desktop converted from `B, G, R, X` and the frame sent and answered, 310
frames at 1920×1080 and 160 at 3840×2160, the first 10 left out, twice,
each build against the same agent, their access units the same byte for
byte:

| picture | conversion, ms a frame | `frame()`, copied in | `frame()`, converted in | socket's `frame()` |
|---|---|---|---|---|
| 1920×1080 | 1.36–1.39 | 0.43 | 0.09–0.10 | 0.22 |
| 3840×2160 | 5.16–5.24 | 1.55–1.56 | 0.11 | — |

So the shared memory costs the daemon less than a send, not more. With the
agent's and the host's figures above, which nothing on their side changed,
a frame costs the host, past the daemon's conversion, about 2.2 ms at
1920×1080 and 6.7–7.3 at 3840×2160, against 4.2 and 13.9 over the socket:
about half. The conversion is the same either way, 1.37 ms and 5.2;
counted in both, a frame is 3.6 ms against 5.6 at 1920×1080 and 11.9–12.5
against 19.1 at 3840×2160, a little over a third less.

The tools and logs are the artifacts' `bench/agent-link-20261117/`, the
zero-copy runs in its `results/zerocopy-built-20261117/`, and the shared
memory's in its `results/shared-memory-20261117/`, converted straight into
it in `results/shared-memory-direct-20261117/`.

**Packed, for a LAN.** Between two machines on a LAN the link is what a
frame waits on, a whole 1920×1080 picture being 25 ms of a gigabit link,
and the daemon packs each picture's rows before they go, as it does
whatever crosses the connection
([Packed, whatever crosses the connection](architecture.md#the-encoding-agent)).
What each sample's frames are as the link carries them, what they pack to,
and what the daemon's packer and the agent's reader take over them, on one
thread: 0.0.137's, which wrote 16 differences at a width, and 0.0.138's,
which writes 32 and one byte for a row that is the one above. Measured on
2026-12-01 on testdesktop, the guest of the sections before, 4 vCPUs of an
i5-8400T, in the five minutes its host's Kubernetes guests were shut down
(19:17–19:22 UTC, the host 98–99% idle; the 3840×2160 video in two minutes
more, 21:11–21:13, its sample captured after the first): the packer and
the reader alone,
in memory, held to one vCPU, each figure the median of four rounds, which
were within 4% of each other but for the window's under 0.0.137, 9%, and
every picture read back and held to its source byte for byte. The video
and the window are of the clip the samples have had since that day,
*DrivingPOV*, a street driven down in daylight, under 1% of whose luma is
black or nearly (under 24, black being 16):

| sample | a frame, MB | packed, of that: 0.0.137 | 0.0.138 | pack, ms a frame: 0.0.137 | 0.0.138 | unpack, ms a frame: 0.0.137 | 0.0.138 |
|---|---|---|---|---|---|---|---|
| video, 1920×1080 | 3.11 | 44.5% | 47.8% | 2.25 | 1.71 | 3.22 | 2.23 |
| video, 3840×2160 | 12.44 | 35.8% | 37.6% | 8.92 | 6.69 | 12.71 | 8.86 |
| window, the video in one | 0.98 | 51.2% | 55.1% | 0.70 | 0.52 | 0.99 | 0.67 |
| browser, a scroll | 3.11 | 11.1% | 9.9% | 1.13 | 0.47 | 1.57 | 0.56 |
| drag | 0.79 | 23.2% | 29.5% | 0.32 | 0.19 | 0.45 | 0.26 |
| small, a desk's small movements | 0.21 | 15.0% | 14.6% | 0.084 | 0.045 | 0.118 | 0.058 |
| terminal | 0.06 | 14.3% | 13.2% | 0.024 | 0.012 | 0.031 | 0.014 |

The same samples and the same two packers on lab1 that day, a Linode KVM
guest of 4 vCPUs of an AMD EPYC 9845, idle and with no swap, four rounds
within 1% of each other wherever a frame takes a tenth of a millisecond or
more, where the packers this one was chosen from were measured. Its
0.0.138 is the packer as it is; testdesktop's above was a build before a
flat block of a row that is not whole blocks came to be zeroed without
being read, which on lab1 took the drag's unpacking from 0.15 ms to 0.14
and moved nothing else by more than 2%:

| sample | pack, ms a frame: 0.0.137 | 0.0.138 | unpack, ms a frame: 0.0.137 | 0.0.138 |
|---|---|---|---|---|
| video, 1920×1080 | 1.80 | 1.08 | 1.88 | 1.32 |
| video, 3840×2160 | 7.09 | 4.31 | 7.51 | 5.29 |
| window, the video in one | 0.57 | 0.35 | 0.59 | 0.42 |
| browser, a scroll | 0.52 | 0.21 | 0.95 | 0.26 |
| drag | 0.19 | 0.11 | 0.28 | 0.14 |
| small, a desk's small movements | 0.043 | 0.022 | 0.071 | 0.030 |
| terminal | 0.011 | 0.005 | 0.018 | 0.006 |

So 0.0.138 packs a video in a quarter less of the daemon's processor on
the older machine and two fifths less on the newer, and unpacks it in
three tenths less of the agent's on both, for 5–7% more bytes; and a
scroll, whose rows are the ones above, in two fifths of what packing it
took and about a third of what unpacking it did, for fewer bytes. What
the other desktops pack to went either way, a drag and the window more
and the small movements and the terminal fewer; the desk's own take half
to three fifths of the processor they did, and the window, a video's
rows, as the video does. At 30 frames a second the video is then about 360 Mbit/s at
1920×1080, where it is 750 as it is, and about 1120 at 3840×2160, where it
is 3000: well inside a gigabit link at 1920×1080, and at 3840×2160 over
the 940 Mbit/s such a link has for pictures. The wire alone has time for 25
of the 30 there, 40 ms a frame, and a frame is packed before it is sent and
coded after it is read, one after another, so a session over such a link
makes fewer than that: how many is not measured, there being no LAN here.
Under 0.0.137's format it was 330 and 1070, two milliseconds less of the
wire a 3840×2160 frame and over two more of packing it.

**Why this coder.** Measured on lab1 the same day and on the same samples,
each coder three times (`linkbench pred`, whose fixed widths are a stand-in
that packs with BMI2's `pext`). LZ4 at its closest, over the samples as
they are, left 73.1% of the 1920×1080 video for 6.5 ms a frame and 66.9% of
the 3840×2160 one for 26.5, and zstd 59.2% and 55.1% for 9.2 and 36.4; of
the scroll LZ4 left 3.9% for 0.74 ms and zstd 1.5% for 1.02: a match finder
is the better coder of a desktop and the worse of a video, and it is the
video the link is short of. Behind the same predictor, an order-0 Huffman
coder left 38.7% of the 1920×1080 video for 10.0 ms and zstd 39.8% for
10.7, where the fixed widths leave 44.5% at 16 and 47.8% at 32 for 2.2 and
1.3 in the stand-in, and 1.08 as built: a fifth fewer bytes for seven
times the processor and more. Of the other predictors behind the fixed
widths, at 16: the same sample of the picture before left 59.2%, a video
that moves having little of the picture before where it was; the better of
the two for every 16 rows was the neighbours' every time, 44.5% for 2.5 ms;
and the median of the three neighbours 42.7% for 2.2, unpacking in 6.0
where this unpacks in 1.2. On arm64 the same source packs to the same
bytes, which its tests hold it to; it is not timed there, there being no
quiet arm64 machine to take it on.

**Why 32 at a width.** Measured on 2026-12-01 on lab1, as the table above,
on six clips with nothing black in them, 120 frames of each at 1920×1080
and 3840×2160: SVT MultiFormat's *Crowd Run*, *Park Joy*, *Ducks Take
Off*, *In to Tree* and *Old Town Cross* and Netflix's *DrivingPOV*, from
[Xiph's collection](https://media.xiph.org/video/derf/), each through
H.264 at 8 Mbit/s at 1920×1080 and 35 at 3840×2160 and back, as a desktop
playing it has it. Under 16 at a width they were 41–48% of their bytes at
1920×1080 and 36–41% at 3840×2160, for 1.8 ms to pack and 1.9 to unpack a
1920×1080 picture and 7.2 and 7.6 a 3840×2160 one; and the five of SVT's as
the camera gave them, their grain with them, which no desktop shows and
which bounds it, 66–71% and 63–74%. Two cheaper packers were held to that
one. 32 at a width with the row's byte was 4–8% more bytes over the six,
and 7% over the captured sample above, for a third less of the two ends'
processor: a block's width is its largest difference's, so a larger block
writes more of them wider than they need and has half the widths to work
out and to read. A sample predicted from the one above it alone, 32 at a
width, which the reader undoes in one addition, was over two fifths less
processor for 10–34% more bytes, the most where the picture is water,
*Ducks Take Off* going from 45.2% of its bytes to 60.3%: what it costs is
the picture's to say, and it was left. The row's byte is nothing to a
video, 32 at a width without it being within a tenth of a point of it, and
is what a desktop's rows cost where they repeat; LZ4 behind the packed
rows gave a video a third of a point of its bytes either way for a tenth
to two fifths more packing, and a scroll 3.8% of its bytes where this
leaves 9.9%. The tools, the inputs' hashes and every round are the
artifacts' `bench/agent-pack-20261201/`.

A real stream to a real agent over the link where packing costs most: a
guest's to its host's container, with no shared memory, as a guest or a
container that cannot share it has, packing being on by default since
this release. 0.0.138's, its packages' binaries, which sent the pictures as
they are by default, straight from the picture's planes, and this
release's, built from its branch, packing them and with `compress = false`
copying each row once into the buffer it is sent from, a byte before it,
the agent reading it straight into its picture, in the same six minutes
with the Kubernetes guests down: the daemon on testdesktop under a headless
sway of its own, the video sample played full screen and looped at
1920×1080 and at 3840×2160, its agent on testdesktop2 (the UHD 630, the
shader encoder), 20 s each, twice, the three by turns. Each process's
processor is read from `/proc` around the session, and on the Proxmox host
the guest's `vhost-net` thread, which moves its packets onto the bridge;
every stream decoded whole:

| | frames in 20 s | daemon's process, ms a frame | agent's process | host's `vhost-net` | the three |
|---|---|---|---|---|---|
| 1920×1080, 0.0.138, as they are | 503–505 | 2.66–2.67 | 2.71–2.74 | 0.93 | 6.32–6.34 |
| 1920×1080, packed | 503–505 | 4.43–4.44 | 4.41–4.44 | 0.50–0.51 | 9.34–9.39 |
| 1920×1080, copied | 505–508 | 3.25–3.29 | 2.73–2.74 | 0.91 | 6.89–6.93 |
| 3840×2160, 0.0.138, as they are | 374–375 | 9.25–9.41 | 11.97–12.06 | 3.56–3.57 | 24.87–24.96 |
| 3840×2160, packed | 350 | 16.66–16.74 | 18.14 | 1.60–1.63 | 36.40–36.51 |
| 3840×2160, copied | 369–372 | 11.79–11.99 | 11.49–11.77 | 3.82–4.63 | 27.58–27.91 |

So packing costs that link about 3.0 ms of processor a 1920×1080 frame:
1.8 more of the daemon's and 1.7 of the agent's, net of what their sockets
save, of which `vhost-net` gives back 0.4, moving under half the bytes, and
the frames as many. At 3840×2160 it is 11.6 ms a frame, 7.4 and 6.1 less
2.0, and 7% fewer frames, 350 against 374–375: testdesktop's four vCPUs
are short there, about two of them mpv's decoding the sample in software,
and a frame is packed, sent and coded before the next is begun. Two
windows the day before, 0.0.138 against packing alone, came to the same
within 0.7 ms. Copied costs 0.6 ms a 1920×1080 frame more than 0.0.138 and
2.8 ms a 3840×2160 one, all of it the daemon's copy: it gives back 2.5 of
packing's 3.0 ms and 8.7 of its 11.6, and its frames are 0.0.138's within
1%. The video packed to 47% of its bytes at 1920×1080 and 39% at
3840×2160, and copied rows crossed as their pictures' bytes and 0.03%, by
the agent's log. The whole host's busy time, read in the earlier windows,
was within what its other guests move it by, a second a run either way.
Not measured: a LAN itself, and so how much sooner a frame is back over
one.

The session's scripts and figures are the artifacts'
`bench/agent-copy-20261202/`, the earlier windows'
`bench/agent-pack-always-20261202/`; the packer's tools and logs are
`bench/agent-pack-20261201/`, testdesktop's in its `results-testdesktop/`,
and the studies before it `bench/agent-link-20261129/`.

### Lossless packing for a 4:4:4 agent link

A picture at 4:4:4 carries its chroma whole on the agent's link, twice the
luma's samples, and this is how they are packed (`agent/pack.rs`). It was
measured on 2026-12-01, on the pictures of VP9 at 4:4:4 coded by libvpx
on the agent; every picture in three whole planes is packed the same, the
mock's of the hardware HEVC encoder's among them. H.264's three planes at
4:4:4 are not: each is a picture at 4:2:0, packed as the video's
([Through an encoding agent](#h264-at-444-in-three-planes)). Luma stays as it is. Each chroma plane is packed
apart, predicted from the row above it smoothed: a sample less
`avg(avg(above-left, above-right), above)`, where `avg` rounds up, which is
`(UL + 2U + UR + 3) >> 2` and two `pavgb`, a row's ends taking the sample
above for the neighbour they lack and a rectangle's first row predicted by
its left as luma's is. A block is still 32 samples and a row still begins
with its byte, the row above again or packed; but a block's header is a
byte, not four bits: its width in the high four, and a bit for each of its
four eights, set where that eight is written a bit narrower than the
block. The reader adds each difference to what the row above it says, with
nothing waiting on the sample to its left.

The chroma of a played picture is a smooth surface that rounding dithers
between two values, 133, 134, 133, 134: from the sample above, the
differences are -1, 0 and 1 and every block two bits. The smoothed row
rounded up sits on the upper of the two, leaving 0 and -1, one bit; and an
eight that holds none of a block's few wider differences is written
narrower, so that one in 32 no longer widens the other 24.

Measured as 0.0.138's packer was, on lab1, one thread, its processor time,
four rounds in turned order, without the session: the inputs the daemon's
own conversion makes (BT.601 at studio swing), the video and window samples
of DrivingPOV and of the explosions clip whole, the desktop's, and the six
clips of 0.0.138's benchmark, 120 frames each through H.264 at 8 and 35
Mbit/s and back and through RGB. U and V together, as a share of their
bytes, and the milliseconds to pack and to read both planes of the
DrivingPOV sample, under luma's predictor, the sample above, the row above
smoothed, it with the narrower eights, and that with a block's choice of
the gradient where the smoothed block is three bits or wider, said in the
width's spare codes:

| | DrivingPOV | its 3840×2160 | in a window | six clips | at 3840×2160 | `many` | pack / read, ms | at 3840×2160 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| the gradient | 35.2% | 30.9% | 36.3% | 24.2–29.2% | 25.3–27.9% | 8.8% | 1.48 / 1.94 | 5.92 / 7.75 |
| the sample above | 33.4% | 27.2% | 35.8% | 22.4–32.0% | 23.7–29.9% | 10.2% | 1.46 / 1.55 | 5.77 / 6.17 |
| the row above smoothed | 29.9% | 22.6% | 33.2% | 21.1–31.0% | 22.2–29.0% | 10.9% | 1.50 / 1.61 | 6.01 / 6.40 |
| it, eights narrower | 25.3% | 18.8% | 28.5% | 17.0–26.8% | 18.1–25.0% | 10.9% | 2.03 / 1.51 | 7.84 / 6.02 |
| and a block's choice | 24.1% | 18.3% | 26.5% | 16.5–23.1% | 17.7–22.0% | 8.6% | 3.20 / 2.37 | 10.51 / 8.70 |

With luma as 0.0.138 packs it, 0.73 and 0.97 ms at 1920×1080 and 2.94 and
3.89 at 3840×2160, the DrivingPOV sample is 2.16 MB a picture at 1920×1080
and 6.62 MB at 3840×2160, 519 Mbit/s and 1.59 Gbit/s at 30 frames a
second, and the clips 427–537 Mbit/s and 1.58–1.88 Gbit/s. The daemon packs
a frame whole before it sends it (`frame()`), so its packing and its time
on the wire add up; the agent reads the rows as they arrive, so its reading
overlaps the wire, and adding all three, as here, is a serialized estimate,
the most a frame takes, not measured as a stream. So added, at
940 Mbit/s and at 2.31 Gbit/s, the smoothed row with the narrower eights
is the quickest on 17 of the 18 video inputs and on 16, the half-black
explosions at 3840×2160 the exception at both and Park Joy at 3840×2160 at
the second, the sample above with the narrower eights by under 0.3%; over
the 18 the sample above takes 7% and 3% longer, the gradient 10% and 7%.
By the same serialized sum, the block's choice pays for its processor only
below 114–637 Mbit/s and is left, the desktops it helps, `many` and stripes, ramps and noise at odd
sizes (31% under the gradient where the smoothed row is 50%), being few
bytes or none on a desktop. On the desktop's inputs every option is within
0.2 ms of the others. The same narrower eights take 9–10% off luma under the
gradient, 53.7% to 48.7% of the DrivingPOV sample's, for a third more
packing, which is NV12's format as much as this one's and is left to it.

zstd at level 1 behind the packed chroma takes the DrivingPOV sample to
22.0% and 15.8%, for 1.63 ms more packing and 0.71 more reading at
1920×1080 (0.79 in ruzstd-decompress, zDesk's decoder) and 5.05 and 2.09 at
3840×2160: added up as above, serialized, 4% longer at 940 Mbit/s and 13% at 2.31
Gbit/s. LZ4 behind it took a quarter of a point at most off a video's bytes
and halved `many`'s chroma, 0.18 ms quicker a frame at 940 Mbit/s and none
at 2.31 Gbit/s. Neither is taken.

Not measured: the Proxmox guests, and a session's stream at 4:4:4 through
an agent. The tools, inputs and rounds are the
artifacts' `bench/agent-pack-444-20261201/bench/`, and the studies it was
chosen from the rest of that folder.
