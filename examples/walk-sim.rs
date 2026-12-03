//! The walk on a modelled link: captures played through the video encoder
//! ([`crate::rfb::video`]) and the walk as a session plays them, one frame in
//! flight, through the zDesk gateway to a browser on a link of a given rate
//! and round trip. The model of the link and the gateway is `sim`, which
//! `tiles-walk-sim` plays the tiles picture over.
//!
//! ```text
//! walk-sim CAPTURE [CAPTURE...] [--link MBPS[,MBPS@SECS...]] [--rtt MS]
//!          [--hop MS] [--paint MS] [--jitter MS] [--libx264] [--vp9 | --planes]
//!          [--encode MS] [--timeline FILE] [--stream FILE]
//!          [--shot MS:FILE | end:FILE]...
//! ```
//!
//! The stream is the daemon's H.264 ([`h264`]): the hardware's where the
//! machine has a VA-API encoder, unless `--libx264` takes libx264; or, with
//! `--vp9`, VP9 at 4:4:4 by libvpx ([`vp9`]), the video of a client that
//! asks for it in that codec, framed as the H.264 is; or, with `--planes`,
//! H.264 at 4:4:4 in three planes ([`h264::ThreePlanes`]), each plane a
//! stream of that same H.264 encoder's, the video of a client that lists
//! `WLS4`. `--link`
//! is the browser's link in Mbit/s, 10 by default, and the rate it changes to
//! from each `@` second on; `--rtt` its round trip, 40 ms; `--hop` the round
//! trip between the session and the gateway, 1 ms; `--paint` how long the
//! browser takes to paint a frame once it has it and the one before is
//! painted, 5 ms, and `--jitter` up to how much more, at random. The walk
//! ([`QualityWalk`]) moves each frame's quality from wlshare's dial
//! ([`crate::rfb::QUALITY`]) down, and the frames after it. A desktop that
//! has not changed for half a second since its last frame is sent its settle
//! frames ([`VideoEncoder::settle`]) as the session sends them, each once the
//! one before is fenced, none a verdict, the first settling the walk where it
//! stands. `--timeline` writes
//! every frame as a JSON object a line: `t_ms`, `kind` (`key`, `frame` or
//! `settle`),
//! `quality`, `interval_ms`, `bytes`, `encode_ms`, `cpu_ms` (the processor
//! time of that read and encode, on every thread), `delivery_ms`,
//! `latency_ms` and `psnr_db` (how close the frame left the page to the
//! desktop it was coded from).
//!
//! Time is the simulation's own: an encode, the read of what changed with
//! it, takes what it took on this machine, or `--encode` for a run that is the
//! same every time; a frame crosses the link at its rate after any frame
//! before it, the gateway reading it, and its fence, once the frame's share of
//! its 512 KiB is free, the whole of it at most, ahead of the browser; and the
//! desktop is the capture's frames at the times they were captured, so a
//! session that falls behind skips the frames it had no time for and carries
//! their damage in the next. Several captures play one after the other in one
//! session. The capture is the daemon's default, 30 Hz. What it says of a run,
//! one JSON object on stdout, is how long each change of the desktop took to
//! be painted (`shown_mean_ms`, `shown_p50_ms`, `shown_p95_ms`,
//! `shown_max_ms`), the frames a second (`fps`, of `frames`, `motion_frames`,
//! `keyframes` and `settles`, whose bytes are `settle_bytes`), the quality the motion was coded at (`motion_q_mean`,
//! `motion_q_p10`), the link it used (`mbps`, and `delivery_p50_ms`,
//! `delivery_p95_ms`), how often the walk moved, its quality or its frames
//! (`moves`, and `downs` of them toward coarser or fewer) and
//! the processor time the encoder took as a share of one core over the
//! session (`encoder_cpu_pct`), beside what it was run with: `capture`,
//! `picture` (`video`), `encoder`, `link` (each rate in Mbit/s and the second
//! it starts at), `rtt_ms` and `ceiling`.
//! Every frame is decoded as a page decodes it, by libavcodec's software
//! decoder ([`decode`]), H.264's or VP9's, its picture turned back from
//! BT.601 at studio swing by `yuv`, or with `--planes` each plane by a
//! decoder of its own and each pixel worked out from its three samples by
//! the protocol's matrix, as zDesk's page does, outside the time counted: `psnr_mean_db` and `psnr_p10_db` are
//! how close each frame left the page to the desktop it was coded from, over
//! B, G and R, as `tiles-walk-sim`'s are, and `psnr_end_db` the page as the
//! last frame left it, its settle frames among them.
//! `--stream` writes every frame's body as it was sent, the length word and
//! the access unit, one after another, for a decoder to be timed on.
//! `--shot MS:FILE` writes the page as the first frame sent `MS` into the
//! session or after left it, a PNG, and beside it the desktop that frame was
//! coded from (`-desk` before the extension); `end:FILE` the page and the
//! desktop when the session is over.

use std::fs::File;
use std::io::Write as _;
use std::time::{Duration, Instant};

use yuv::{YuvPlanarImage, YuvRange, YuvStandardMatrix};

use crate::rfb::Rect;
use crate::rfb::video::{SETTLE_AFTER, VideoEncoder};
use crate::walk::QualityWalk;
use sim::{Desk, Error, Gateway, Shots, Source, json, millis, pct};

// The daemon's own modules, of which the simulation uses the encoder and the
// walk and nothing more, and the model of the link `tiles-walk-sim` shares.
#[path = "../src/decode.rs"]
#[allow(dead_code)]
mod decode;
#[allow(dead_code)]
#[path = "../src/h264/mod.rs"]
mod h264;
#[allow(unused)]
#[path = "../src/rfb/mod.rs"]
mod rfb;
mod sim;
#[allow(dead_code)]
#[path = "../src/vp9.rs"]
mod vp9;
#[allow(dead_code)]
#[path = "../src/walk.rs"]
mod walk;
#[allow(dead_code)]
#[path = "../src/wlcap.rs"]
mod wlcap;

#[global_allocator]
static ALLOCATOR: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

/// Which picture the stream is.
#[derive(Clone, Copy, PartialEq)]
enum Picture {
    H264,
    Vp9,
    Planes,
}

/// What a page holds of the stream: each frame decoded by libavcodec's
/// software decoder, H.264's or VP9's, and turned back to `B, G, R, X`, cut
/// to the desktop; or, of three planes, each plane by a decoder of its own,
/// its luma kept as the plane's samples, and the pixels worked out from
/// them.
struct Page {
    decoder: decode::Decoder,
    planes: Vec<u8>,
    scratch: Vec<u8>,
    size: (usize, usize),
    canvas: Vec<u8>,
    /// With `--planes`: `U`'s and `V`'s decoders, `Y`'s being `decoder`,
    /// and each plane's samples as last decoded, of the size coded.
    chroma: Option<[decode::Decoder; 2]>,
    samples: [Vec<u8>; wlshare_proto::video::PLANES],
}

impl Page {
    fn new(picture: Picture) -> Result<Self, Error> {
        Ok(Self {
            decoder: if picture == Picture::Vp9 {
                decode::Decoder::vp9()?
            } else {
                decode::Decoder::new()?
            },
            planes: Vec::new(),
            scratch: Vec::new(),
            size: (0, 0),
            canvas: Vec::new(),
            chroma: if picture == Picture::Planes {
                Some([decode::Decoder::new()?, decode::Decoder::new()?])
            } else {
                None
            },
            samples: Default::default(),
        })
    }

    /// Decode `unit`, a frame of a `w`×`h` desktop, and draw it.
    fn draw(&mut self, unit: &[u8], size: (usize, usize)) -> Result<(), Error> {
        if self.chroma.is_some() {
            self.draw_planes(unit, size)
        } else {
            self.draw_whole(unit, size)
        }
    }

    /// [`Self::draw`] of a frame of three planes: each plane's access unit
    /// decoded by its own decoder to a grey picture at 4:2:0 of even sides,
    /// whose luma is the plane, a plane the frame has none of as it was;
    /// and each pixel from its three samples by the protocol's matrix
    /// ([`wlshare_proto::video::plane_samples`] the other way).
    fn draw_planes(&mut self, frame: &[u8], (w, h): (usize, usize)) -> Result<(), Error> {
        let units = wlshare_proto::video::split_planes(frame)?;
        let coded = (w.next_multiple_of(2), h.next_multiple_of(2));
        let [u, v] = self.chroma.as_mut().unwrap();
        let decoders = [&mut self.decoder, u, v];
        for ((unit, decoder), samples) in units.iter().zip(decoders).zip(&mut self.samples) {
            let Some(unit) = unit else {
                if samples.len() != coded.0 * coded.1 {
                    return Err("a frame of three planes left a plane undrawn".into());
                }
                continue;
            };
            let picture = decoder
                .decode(unit, &mut self.planes)?
                .ok_or("a plane decoded to no picture")?;
            if (picture.width, picture.height) != coded || picture.full_chroma {
                return Err(format!(
                    "a {w}x{h} desktop's plane decoded as {}x{}",
                    picture.width, picture.height
                )
                .into());
            }
            samples.clear();
            samples.extend_from_slice(&self.planes[..coded.0 * coded.1]);
        }
        self.size = (w, h);
        self.canvas.resize(w * h * 4, 0);
        let [luma, blue, red] = &self.samples;
        for (y, row) in self.canvas.chunks_exact_mut(w * 4).enumerate() {
            let at = y * coded.0;
            for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let luma = (f32::from(luma[at + x]) - 16.0) / 219.0;
                let blue = (f32::from(blue[at + x]) - 128.0) / 214.0;
                let red = (f32::from(red[at + x]) - 128.0) / 214.0;
                let level = |value: f32| (value * 255.0).round().clamp(0.0, 255.0) as u8;
                *pixel = [
                    level(luma + 1.772 * blue),
                    level(luma - 0.344_136 * blue - 0.714_136 * red),
                    level(luma + 1.402 * red),
                    0,
                ];
            }
        }
        Ok(())
    }

    /// [`Self::draw`] of a frame of one stream, H.264 or VP9.
    fn draw_whole(&mut self, unit: &[u8], (w, h): (usize, usize)) -> Result<(), Error> {
        let picture = self
            .decoder
            .decode(unit, &mut self.planes)?
            .ok_or("a frame decoded to no picture")?;
        let (pw, ph) = (picture.width, picture.height);
        // A picture at 4:2:0 is coded with even sides, one at 4:4:4 as it is.
        let coded = if picture.full_chroma {
            (w, h)
        } else {
            (w.next_multiple_of(2), h.next_multiple_of(2))
        };
        if (pw, ph) != coded {
            return Err(format!("a {w}x{h} desktop decoded as {pw}x{ph}").into());
        }
        let (cw, ch) = picture.chroma();
        let (luma, chroma) = self.planes.split_at(pw * ph);
        let (u, v) = chroma.split_at(cw * ch);
        let planar = YuvPlanarImage {
            y_plane: luma,
            y_stride: pw as u32,
            u_plane: u,
            u_stride: cw as u32,
            v_plane: v,
            v_stride: cw as u32,
            width: pw as u32,
            height: ph as u32,
        };
        self.scratch.resize(pw * ph * 4, 0);
        let to_bgra = if picture.full_chroma {
            yuv::yuv444_to_bgra
        } else {
            yuv::yuv420_to_bgra
        };
        to_bgra(
            &planar,
            &mut self.scratch,
            (pw * 4) as u32,
            YuvRange::Limited,
            YuvStandardMatrix::Bt601,
        )?;
        self.size = (w, h);
        self.canvas.resize(w * h * 4, 0);
        for (to, from) in self
            .canvas
            .chunks_exact_mut(w * 4)
            .zip(self.scratch.chunks_exact(pw * 4))
        {
            to.copy_from_slice(&from[..w * 4]);
        }
        Ok(())
    }

    /// How close the page is to `pixels`, the desktop: the PSNR over B, G
    /// and R, 99 dB for the same picture.
    fn psnr(&self, pixels: &[u8]) -> f64 {
        let sum: u64 = self
            .canvas
            .as_chunks::<4>()
            .0
            .iter()
            .zip(pixels.as_chunks::<4>().0)
            .map(|(a, b)| {
                (0..3)
                    .map(|i| u64::from(a[i].abs_diff(b[i])).pow(2))
                    .sum::<u64>()
            })
            .sum();
        if sum == 0 {
            return 99.0;
        }
        let mse = sum as f64 / (self.canvas.len() / 4 * 3) as f64;
        (10.0 * (255.0f64.powi(2) / mse).log10()).min(99.0)
    }
}

fn main() -> Result<(), Error> {
    let mut paths = Vec::new();
    let mut rates = vec![(Duration::ZERO, 10e6 / 8.0)];
    let (mut hop, mut libx264, mut encode_ms) = (1.0, false, None::<f64>);
    let (mut vp9, mut planes) = (false, false);
    let (mut rtt, mut paint, mut jitter) = (40.0, 5.0, 0.0);
    let mut timeline = None;
    let mut shots = Shots::default();
    let mut stream = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} takes a value"));
        match arg.as_str() {
            "--link" => rates = sim::link_steps(&value()?)?,
            "--rtt" => rtt = millis(&arg, value()?)?,
            "--hop" => hop = millis(&arg, value()?)?,
            "--libx264" => libx264 = true,
            "--vp9" => vp9 = true,
            "--planes" => planes = true,
            "--encode" => encode_ms = Some(millis(&arg, value()?)?),
            "--paint" => paint = millis(&arg, value()?)?,
            "--jitter" => jitter = millis(&arg, value()?)?,
            "--timeline" => timeline = Some(value()?),
            "--stream" => stream = Some(value()?),
            "--shot" => shots.add(&value()?)?,
            _ if arg.starts_with("--") => return Err(format!("unknown flag {arg}").into()),
            _ => paths.push(arg),
        }
    }
    if paths.is_empty() {
        return Err("walk-sim takes a capture to play".into());
    }
    let name = sim::run_name(&paths);
    let link_json = sim::rates_json(&rates);
    let picture = match (vp9, planes) {
        (true, true) => return Err("--vp9 and --planes are two codecs for one stream".into()),
        (true, false) => Picture::Vp9,
        (false, true) => Picture::Planes,
        (false, false) => Picture::H264,
    };
    if picture == Picture::Vp9 && libx264 {
        return Err("--vp9 and --libx264 name two encoders".into());
    }
    // VP9 is libvpx's on any machine, with nothing to look for.
    let h264 = if picture == Picture::Vp9 {
        None
    } else {
        Some(h264::Encoder::find(!libx264, None).map_err(|e| format!("{e:#}"))?)
    };
    // Opened once nothing is left to refuse, so a refused run truncates no file.
    let create = |path: Option<String>| -> Result<_, Error> {
        Ok(match path {
            Some(path) => Some(std::io::BufWriter::new(File::create(path)?)),
            None => None,
        })
    };
    let (mut timeline, mut stream) = (create(timeline)?, create(stream)?);
    let mut source = Source::new(paths);
    let mut gateway = Gateway::new(
        rates,
        Duration::from_secs_f64(rtt / 1e3),
        Duration::from_secs_f64(hop / 1e3),
    );
    let paint = Duration::from_secs_f64(paint / 1e3);
    let mut jitter = sim::jitter(jitter);

    // A 30 Hz capture, the daemon's default.
    let base = Instant::now();
    let mut walk = QualityWalk::new(rfb::QUALITY, Duration::from_micros(33_333), true);
    let mut encoder: Option<VideoEncoder> = None;
    let mut now = Duration::ZERO;
    // The desktop as it stands and what changed since the client's last frame.
    let mut desk: Option<Desk> = None;
    let mut dirty = false;
    let mut damage: Option<Vec<Rect>> = Some(Vec::new());
    let mut asked_key = false;
    let mut frame_sent: Option<Duration> = None;
    let mut out = Vec::new();
    let mut pace_was = walk.pace();
    let mut qualities = Vec::new();
    let mut deliveries = Vec::new();
    // When each change of the desktop the client has not seen yet was made,
    // and how long each one took to be painted.
    let (mut unshown, mut shown) = (Vec::new(), Vec::new());
    let (mut frames, mut motion_frames, mut keyframes, mut bytes, mut moves, mut downs) =
        (0u32, 0u32, 0u32, 0usize, 0u32, 0u32);
    // The last frame was a settle frame: the desktop is quiet, and the walk
    // was told so at the first.
    let mut quiet = false;
    let (mut settles, mut settle_bytes) = (0u32, 0usize);
    let mut cpu = Duration::ZERO;
    let mut page = Page::new(picture)?;
    let mut psnrs = Vec::new();
    let mut end = 0.0;

    loop {
        // Everything the desktop did up to now.
        while source.next_at()?.is_some_and(|at| at <= now) {
            let d = source.take();
            dirty = true;
            asked_key |= d.keyframe;
            damage = match (damage, &d.changed) {
                (Some(mut all), Some(rects))
                    if desk.as_ref().is_some_and(|desk| desk.size == d.size) =>
                {
                    all.extend_from_slice(rects);
                    Some(all)
                }
                _ => None,
            };
            unshown.push(d.at);
            desk = Some(d);
        }
        let held = match frame_sent {
            Some(sent) if walk.slowed() => (sent + walk.interval()).max(now),
            _ => now,
        };
        // Nothing changed: the next thing is the desktop's next change, or a
        // settle frame where one is owed and due before it.
        let mut settling = false;
        if !dirty {
            let due = match (&encoder, frame_sent) {
                (Some(encoder), Some(sent)) if encoder.settle_owed() => Some(if quiet {
                    held
                } else {
                    held.max(sent + SETTLE_AFTER)
                }),
                _ => None,
            };
            match (source.next_at()?, due) {
                (Some(next), Some(due)) if due < next => {
                    now = due;
                    settling = true;
                }
                (Some(next), _) => {
                    now = next;
                    continue;
                }
                (None, Some(due)) => {
                    now = due;
                    settling = true;
                }
                (None, None) => break,
            }
        } else if held > now {
            now = held;
            continue;
        }

        let d = desk.as_ref().unwrap();
        let (w, h) = d.size;
        if encoder.as_ref().is_none_or(|e| e.size() != d.size) {
            let mut coder: Box<dyn rfb::VideoCoder> = match &h264 {
                Some(h264) => {
                    let coder = h264.coder().map_err(|e| format!("{e:#}"))?;
                    if picture == Picture::Planes {
                        Box::new(h264::ThreePlanes(coder))
                    } else {
                        Box::new(coder)
                    }
                }
                None => Box::new(vp9::Coder::new(None)),
            };
            encoder = Some(VideoEncoder::new(&mut *coder, w, h)?);
            asked_key = true;
            damage = None;
        }
        let encoder = encoder.as_mut().unwrap();
        let keyframe = asked_key;
        let quality = if settling {
            rfb::QUALITY_MAX
        } else {
            walk.quality()
        };
        out.clear();
        let (started, cpu_from) = (Instant::now(), sim::process_cpu());
        let produced = if settling {
            encoder.settle(&mut out)?
        } else {
            encoder.read(
                &d.pixels,
                usize::from(w) * 4,
                if keyframe { None } else { damage.as_deref() },
            )?;
            // The encoder making no frame of a picture is the session's to
            // skip, as it skips it.
            encoder.encode(keyframe, quality, &mut out)?
        };
        let took = started.elapsed();
        let spent = sim::cpu_since(cpu_from);
        cpu += spent;
        let encode = encode_ms.map_or(took, |ms| Duration::from_secs_f64(ms / 1e3));
        dirty = false;
        damage = Some(Vec::new());
        asked_key = false;
        if !produced {
            continue;
        }
        page.draw(
            &out[wlshare_proto::video::FRAME_HEADER_LEN..],
            (usize::from(w), usize::from(h)),
        )?;
        let close = page.psnr(&d.pixels);
        psnrs.push(close);
        end = close;
        if let Some(stream) = &mut stream {
            stream.write_all(&out)?;
        }
        let sent = now + encode;
        shots.update(sent, &page.canvas, &d.pixels, page.size)?;
        // The rectangle's body, its length word included, and the thirty
        // bytes this model counts for the framing around it.
        let size = out.len() + 30;
        let (painted, back) = gateway.frame(sent, &[(size, out.len())], paint + jitter());
        if keyframe {
            walk.keyframe(base + sent);
        }
        // The desktop stopping settles the walk, at the first settle frame.
        if settling && !quiet {
            walk.settle(base + sent);
        }
        quiet = settling;
        frame_sent = Some(sent);
        let delivery = back - sent;
        let verdict = !keyframe && !settling;
        let latency = painted.saturating_sub(d.at);
        shown.extend(
            unshown
                .drain(..)
                .map(|at: Duration| (painted - at).as_secs_f64() * 1e3),
        );
        frames += 1;
        bytes += size;
        keyframes += u32::from(keyframe);
        if settling {
            settles += 1;
            settle_bytes += size;
        }
        if verdict {
            motion_frames += 1;
            deliveries.push(delivery.as_secs_f64() * 1e3);
            qualities.push(f64::from(quality));
        }
        if let Some(t) = &mut timeline {
            let kind = match (keyframe, settling) {
                (true, _) => "key",
                (false, true) => "settle",
                (false, false) => "frame",
            };
            writeln!(
                t,
                "{{\"t_ms\":{:.1},\"kind\":\"{kind}\",\"quality\":{quality},\"interval_ms\":{:.0},\"bytes\":{size},\"encode_ms\":{:.1},\"cpu_ms\":{:.1},\"delivery_ms\":{:.1},\"latency_ms\":{:.1},\"psnr_db\":{close:.2}}}",
                sent.as_secs_f64() * 1e3,
                walk.interval().as_secs_f64() * 1e3,
                encode.as_secs_f64() * 1e3,
                spent.as_secs_f64() * 1e3,
                delivery.as_secs_f64() * 1e3,
                latency.as_secs_f64() * 1e3,
            )?;
        }
        // The fence comes back; the next frame waits for it.
        now = back;
        if let Some(pace) = walk.fenced(delivery, verdict, base + now)
            && pace != pace_was
        {
            moves += 1;
            downs +=
                u32::from(pace.quality < pace_was.quality || pace.interval > pace_was.interval);
            pace_was = pace;
        }
    }
    if let Some(desk) = &desk {
        shots.end(&page.canvas, &desk.pixels, page.size)?;
    }
    // Through the last frame's paint, which its own fence can come back before.
    let span = now.max(gateway.painted).as_secs_f64();
    println!(
        "{{\"capture\":{},\"picture\":\"video\",\"encoder\":{},\"link\":{link_json},\"rtt_ms\":{rtt},\"ceiling\":{},\"frames\":{frames},\"motion_frames\":{motion_frames},\"keyframes\":{keyframes},\"settles\":{settles},\"settle_bytes\":{settle_bytes},\"fps\":{},\"motion_q_mean\":{},\"motion_q_p10\":{},\"shown_mean_ms\":{},\"shown_p50_ms\":{},\"shown_p95_ms\":{},\"shown_max_ms\":{},\"delivery_p50_ms\":{},\"delivery_p95_ms\":{},\"mbps\":{},\"moves\":{moves},\"downs\":{downs},\"psnr_mean_db\":{:.2},\"psnr_p10_db\":{:.2},\"psnr_end_db\":{end:.2},\"encoder_cpu_pct\":{:.1}}}",
        json(&name),
        json(&match (&h264, picture) {
            (None, _) => "libvpx VP9 4:4:4".to_owned(),
            (Some(h264), Picture::Planes) => format!("{} in three planes", h264.name()),
            (Some(h264), _) => h264.name().to_owned(),
        }),
        rfb::QUALITY,
        f64::from(frames) / span,
        qualities.iter().sum::<f64>() / qualities.len().max(1) as f64,
        pct(&qualities, 0.1),
        shown.iter().sum::<f64>() / shown.len().max(1) as f64,
        pct(&shown, 0.5),
        pct(&shown, 0.95),
        pct(&shown, 1.0),
        pct(&deliveries, 0.5),
        pct(&deliveries, 0.95),
        bytes as f64 * 8.0 / span / 1e6,
        psnrs.iter().sum::<f64>() / psnrs.len().max(1) as f64,
        pct(&psnrs, 0.1),
        cpu.as_secs_f64() / span * 100.0,
    );
    Ok(())
}
