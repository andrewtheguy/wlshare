//! The model `walk-sim` and `tiles-walk-sim` share: the captures
//! played one after the other, the browser's link, and the zDesk gateway
//! between the session and the browser. Each includes it as a module of its
//! own, so a picture and its walk are played over the same link.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::rfb::Rect;
use crate::wlcap::Reader;

pub type Error = Box<dyn std::error::Error>;

/// The processor time the process has taken, on all of its threads.
pub fn process_cpu() -> Duration {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `ts` is a valid `timespec` for the call to write.
    let rc = unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut ts) };
    assert_eq!(rc, 0, "the process's processor clock");
    Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32)
}

/// How long the encoder's threads are left before the processor clock is
/// read.
const REST: Duration = Duration::from_millis(3);

/// The processor time the process has taken since [`process_cpu`] read
/// `from`, on all of its threads.
///
/// Read as libx264 returns, the clock is short of what its other threads
/// took, by more than half of a short frame's at two threads on lab1, and
/// what was missed is counted in whatever the process does next; left 2 ms
/// it has all of it. So it is read after [`REST`], which takes no processor
/// time itself, and an encode's wall time is to be read before this is asked.
pub fn cpu_since(from: Duration) -> Duration {
    std::thread::sleep(REST);
    process_cpu().saturating_sub(from)
}

pub struct Desk {
    pub at: Duration,
    pub size: (u16, u16),
    /// The scale its capture's output was drawn at ([`crate::wlcap::named_scale`]),
    /// which the tiles' regions follow; `walk-sim`'s one stream does not.
    #[allow(dead_code)]
    pub scale: f64,
    pub keyframe: bool,
    pub changed: Option<Vec<Rect>>,
    pub pixels: Vec<u8>,
}

/// The captures, one after the other, each's times after the one before.
pub struct Source {
    paths: Vec<String>,
    reader: Option<Reader<BufReader<Box<dyn Read>>>>,
    offset: Duration,
    last: Duration,
    /// The scale of the capture being read.
    scale: f64,
    peeked: Option<Desk>,
}

impl Source {
    pub fn new(paths: Vec<String>) -> Self {
        Self {
            paths,
            reader: None,
            offset: Duration::ZERO,
            last: Duration::ZERO,
            scale: 1.0,
            peeked: None,
        }
    }

    fn open(path: &str) -> Result<Reader<BufReader<Box<dyn Read>>>, Error> {
        let input: Box<dyn Read> = if path.ends_with(".zst") {
            let mut child = Command::new("zstd")
                .arg("-dc")
                .arg(path)
                .stdout(Stdio::piped())
                .spawn()?;
            Box::new(child.stdout.take().unwrap())
        } else {
            Box::new(File::open(path)?)
        };
        Ok(Reader::new(BufReader::with_capacity(1 << 20, input))?)
    }

    fn peek(&mut self) -> Result<Option<&Desk>, Error> {
        while self.peeked.is_none() {
            if self.reader.is_none() {
                if self.paths.is_empty() {
                    return Ok(None);
                }
                let path = self.paths.remove(0);
                self.scale = crate::wlcap::named_scale(&path);
                self.reader = Some(Self::open(&path)?);
                // A frame interval after the last capture's end.
                self.offset = self.last + Duration::from_millis(33);
            }
            let reader = self.reader.as_mut().unwrap();
            match reader.next()? {
                Some(f) => {
                    let at = self.offset + f.at;
                    self.last = at;
                    // A capture after the first starts on its own picture: the
                    // whole of it changed, though no keyframe is asked.
                    let first = f.index == 0;
                    self.peeked = Some(Desk {
                        at,
                        size: f.size,
                        scale: self.scale,
                        keyframe: f.keyframe && !(first && self.offset > Duration::ZERO),
                        changed: if first {
                            None
                        } else {
                            f.changed.map(<[Rect]>::to_vec)
                        },
                        pixels: f.pixels.to_vec(),
                    });
                }
                None => self.reader = None,
            }
        }
        Ok(self.peeked.as_ref())
    }

    pub fn next_at(&mut self) -> Result<Option<Duration>, Error> {
        Ok(self.peek()?.map(|d| d.at))
    }

    pub fn take(&mut self) -> Desk {
        self.peeked.take().unwrap()
    }
}

/// A link of a rate that changes at given times, in bytes a second.
pub struct Link {
    rates: Vec<(Duration, f64)>,
    one_way: Duration,
    /// When the link is next idle.
    free: Duration,
}

impl Link {
    fn rate_at(&self, t: Duration) -> (f64, Option<Duration>) {
        let i = self
            .rates
            .iter()
            .rposition(|(from, _)| *from <= t)
            .unwrap_or(0);
        (
            self.rates[i].1,
            self.rates.get(i + 1).map(|(from, _)| *from),
        )
    }

    /// When `bytes` written at `at` have all left the bottleneck.
    fn send(&mut self, at: Duration, bytes: usize) -> Duration {
        let mut t = at.max(self.free);
        let mut left = bytes as f64;
        loop {
            let (rate, until) = self.rate_at(t);
            let need = Duration::from_secs_f64(left / rate);
            match until {
                Some(until) if t + need > until => {
                    left -= rate * (until - t).as_secs_f64();
                    t = until;
                }
                _ => {
                    t += need;
                    break;
                }
            }
        }
        self.free = t;
        t
    }
}

/// What the gateway queues for the browser before it reads no more of the
/// session: zDesk's `QUEUE_BUDGET`. Each record takes its body's bytes of it,
/// the whole budget at most, so one larger goes through alone, and gives them
/// back once it is written.
const BUDGET: usize = 512 * 1024;

/// The zDesk gateway between the session and the browser, as it passes a
/// picture wlshare codes (zDesk's `VideoSink::fence_hold`), `WLSV`'s or the
/// tiles': each record of an update is handed to the browser's link once its
/// share of the gateway's budget is free, the records ahead of it on the link
/// holding theirs until they are written; and its fence, read once the last
/// record is handed, is echoed at once when nothing handed before it is still
/// unpainted, and otherwise once the oldest such has been owed past the link's
/// ping round trip, held 500 ms at most. The path from the session to the
/// gateway is the round trip alone, or given a rate, a link of its own behind
/// the session's socket: each record reaches the gateway once its last byte
/// has crossed, and the session's write ends once what has still to cross
/// fits in the socket's buffer. The gateway is taken as reading all the
/// while: that it reads no further while a record waits for its share is not
/// modelled, so neither is a write held behind that wait.
pub struct Gateway {
    link: Link,
    /// The round trip between the session and the gateway.
    hop: Duration,
    /// The path from the session to the gateway, where it has a rate, and the
    /// bytes the session's socket holds in front of it.
    uplink: Option<(Link, usize)>,
    /// The records on the link holding a share of the budget: when each is
    /// written, and its share.
    queued: VecDeque<(Duration, usize)>,
    /// Updates handed over and not yet painted: when each was, and when its
    /// paint is acknowledged.
    owed: VecDeque<(Duration, Duration)>,
    /// When the last echo went, which the next cannot overtake.
    echoed: Duration,
    /// When the browser has painted the last update, which it paints one at
    /// a time, in order.
    pub painted: Duration,
}

impl Gateway {
    /// A gateway to a browser on a link of `rates`, each from when it starts,
    /// of a round trip `rtt`, `hop` from the session, over a path of `uplink`'s
    /// rate in bytes a second behind a socket of its bytes, or of no rate.
    pub fn new(
        rates: Vec<(Duration, f64)>,
        rtt: Duration,
        hop: Duration,
        uplink: Option<(f64, usize)>,
    ) -> Self {
        let link = Link {
            rates,
            one_way: rtt / 2,
            free: Duration::ZERO,
        };
        Self {
            link,
            hop,
            uplink: uplink.map(|(rate, socket)| {
                (
                    Link {
                        rates: vec![(Duration::ZERO, rate)],
                        one_way: hop / 2,
                        free: Duration::ZERO,
                    },
                    socket,
                )
            }),
            queued: VecDeque::new(),
            owed: VecDeque::new(),
            echoed: Duration::ZERO,
            painted: Duration::ZERO,
        }
    }

    /// An update the session wrote at `sent`, its `records` in order, each its
    /// bytes on the link and those of them the budget is taken for: when the
    /// browser has painted it, when its fence's echo is back at the session,
    /// and when the session's write of it ended.
    pub fn frame(
        &mut self,
        sent: Duration,
        records: &[(usize, usize)],
        paint: Duration,
    ) -> (Duration, Duration, Duration) {
        // When each record reaches the gateway, and when the write ends.
        let (mut arrive, mut written) = (Vec::with_capacity(records.len()), sent);
        match &mut self.uplink {
            Some((path, socket)) => {
                let total: usize = records.iter().map(|&(bytes, _)| bytes).sum();
                let mut owed = total.saturating_sub(*socket);
                for &(bytes, _) in records {
                    let first = bytes.min(owed);
                    let mut end = path.send(sent, first);
                    if owed > 0 {
                        owed -= first;
                        if owed == 0 {
                            written = end;
                        }
                    }
                    if bytes > first {
                        end = path.send(sent, bytes - first);
                    }
                    arrive.push(end + path.one_way);
                }
            }
            None => arrive.resize(records.len(), sent + self.hop / 2),
        }
        let (mut handed, mut end) = (sent + self.hop / 2, Duration::ZERO);
        for (&(bytes, budgeted), &arrived) in records.iter().zip(&arrive) {
            handed = handed.max(arrived);
            let share = budgeted.min(BUDGET);
            loop {
                while self
                    .queued
                    .front()
                    .is_some_and(|(written, _)| *written <= handed)
                {
                    self.queued.pop_front();
                }
                if self.queued.iter().map(|(_, share)| share).sum::<usize>() + share <= BUDGET {
                    break;
                }
                handed = self.queued[0].0;
            }
            end = self.link.send(handed, bytes);
            if share > 0 {
                self.queued.push_back((end, share));
            }
        }
        let painted = (end + self.link.one_way).max(self.painted) + paint;
        self.painted = painted;
        while self.owed.front().is_some_and(|(_, acked)| *acked <= handed) {
            self.owed.pop_front();
        }
        let hold = self.owed.front().map_or(Duration::ZERO, |(at, _)| {
            (handed - *at).saturating_sub(self.link.one_way * 2)
        });
        self.owed.push_back((handed, painted + self.link.one_way));
        self.echoed = (handed + hold.min(Duration::from_millis(500))).max(self.echoed);
        (painted, self.echoed + self.hop / 2, written)
    }
}

/// `--link`'s value: each rate in Mbit/s and the second it starts at, as
/// bytes a second from when it starts.
pub fn link_steps(value: &str) -> Result<Vec<(Duration, f64)>, Error> {
    let rates = value
        .split(',')
        .map(|step| {
            let (rate, from) = step.split_once('@').unwrap_or((step, "0"));
            let (rate, from) = (rate.parse::<f64>()?, from.parse::<f64>()?);
            if !(rate.is_finite() && rate > 0.0 && from.is_finite() && from >= 0.0) {
                return Err(format!(
                    "--link step {step}: a rate above zero and a time of zero or more"
                )
                .into());
            }
            Ok((Duration::from_secs_f64(from), rate * 1e6 / 8.0))
        })
        .collect::<Result<Vec<_>, Error>>()?;
    if rates.windows(2).any(|pair| pair[1].0 < pair[0].0) {
        return Err("--link steps go in order of their times".into());
    }
    Ok(rates)
}

/// The link's steps as JSON: each rate in Mbit/s and the second it starts at.
pub fn rates_json(rates: &[(Duration, f64)]) -> String {
    let steps: Vec<String> = rates
        .iter()
        .map(|(from, rate)| {
            format!(
                "{{\"mbps\":{},\"from_s\":{}}}",
                rate * 8.0 / 1e6,
                from.as_secs_f64()
            )
        })
        .collect();
    format!("[{}]", steps.join(","))
}

/// A run's name: its captures' file names, less `.wlcap.zst`, joined by `+`.
pub fn run_name(paths: &[String]) -> String {
    paths
        .iter()
        .map(|p| {
            p.rsplit('/')
                .next()
                .unwrap()
                .trim_end_matches(".wlcap.zst")
                .to_string()
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// Up to `jitter` ms more of the browser's paint, at random, the same run
/// after run.
pub fn jitter(jitter: f64) -> impl FnMut() -> Duration {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        Duration::from_secs_f64((seed >> 11) as f64 / (1u64 << 53) as f64 * jitter / 1e3)
    }
}

/// The pictures `--shot` asks for: the page as an update left it, a PNG, and
/// beside it the desktop that update was coded from, `-desk` before the
/// extension, so what a picture loses can be looked at.
#[derive(Default)]
pub struct Shots {
    /// Each shot's time in the session, soonest first, and its file.
    at: VecDeque<(Duration, String)>,
    /// The file of the page as the session's last update left it.
    end: Option<String>,
}

impl Shots {
    /// A `--shot` flag's value: `MS:FILE`, the first update sent at `MS` or
    /// after, or `end:FILE`, the session's last.
    pub fn add(&mut self, value: &str) -> Result<(), Error> {
        let (when, file) = value
            .split_once(':')
            .ok_or_else(|| format!("--shot {value}: MS:FILE or end:FILE"))?;
        if when == "end" {
            self.end = Some(file.into());
        } else {
            let at = Duration::from_secs_f64(millis("--shot", when.into())? / 1e3);
            self.at.push_back((at, file.into()));
            self.at.make_contiguous().sort();
        }
        Ok(())
    }

    /// An update sent at `sent` left the page at `canvas`, coded from `desk`:
    /// both `B, G, R, X` of `size`. Every shot that was due is written.
    pub fn update(
        &mut self,
        sent: Duration,
        canvas: &[u8],
        desk: &[u8],
        size: (usize, usize),
    ) -> Result<(), Error> {
        while self.at.front().is_some_and(|(at, _)| *at <= sent) {
            let (_, file) = self.at.pop_front().unwrap();
            shot(&file, canvas, desk, size)?;
        }
        Ok(())
    }

    /// The session is over, the page at `canvas` and the desktop at `desk`.
    pub fn end(&mut self, canvas: &[u8], desk: &[u8], size: (usize, usize)) -> Result<(), Error> {
        match self.end.take() {
            Some(file) => shot(&file, canvas, desk, size),
            None => Ok(()),
        }
    }
}

fn shot(file: &str, canvas: &[u8], desk: &[u8], size: (usize, usize)) -> Result<(), Error> {
    let beside = match file.rsplit_once('.') {
        Some((stem, extension)) => format!("{stem}-desk.{extension}"),
        None => format!("{file}-desk"),
    };
    for (file, pixels) in [(file, canvas), (beside.as_str(), desk)] {
        let mut encoder = png::Encoder::new(
            BufWriter::new(File::create(file)?),
            size.0 as u32,
            size.1 as u32,
        );
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let rgb: Vec<u8> = pixels[..size.0 * size.1 * 4]
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[2], p[1], p[0]])
            .collect();
        encoder.write_header()?.write_image_data(&rgb)?;
    }
    Ok(())
}

pub fn pct(v: &[f64], p: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let mut v = v.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() - 1) as f64 * p).round() as usize]
}

/// A flag's time in milliseconds, which is zero or more.
pub fn millis(flag: &str, value: String) -> Result<f64, Error> {
    let ms: f64 = value.parse()?;
    if !(ms.is_finite() && ms >= 0.0) {
        return Err(format!("{flag} {value}: a time of zero or more").into());
    }
    Ok(ms)
}

/// `--uplink`'s value, the path's rate in Mbit/s: a kilobit a second at the
/// least, so a frame crosses in a time a [`Duration`] holds, and a terabit at
/// most.
pub fn uplink(flag: &str, value: String) -> Result<f64, Error> {
    let mbps: f64 = value.parse()?;
    if !(1e-3..=1e6).contains(&mbps) {
        return Err(format!("{flag} {value}: Mbit/s from 0.001 to 1000000").into());
    }
    Ok(mbps)
}

/// `--socket`'s value, whole kilobytes, one or more, whose bytes a `usize`
/// holds.
pub fn socket(flag: &str, value: String) -> Result<usize, Error> {
    match value.parse::<usize>() {
        Ok(kb) if kb > 0 && kb.checked_mul(1024).is_some() => Ok(kb),
        _ => Err(format!("{flag} {value}: whole kilobytes, one or more").into()),
    }
}

/// The gateway's path from `--uplink` and `--socket`: the rate in bytes a
/// second and the socket's bytes, or none for a path of no rate.
pub fn path(uplink: Option<f64>, socket_kb: usize) -> Option<(f64, usize)> {
    uplink.map(|mbps| (mbps * 1e6 / 8.0, socket_kb * 1024))
}

/// `--uplink` and `--socket` as JSON fields: the rate in Mbit/s and the
/// socket's kilobytes, both `null` for a path of no rate.
pub fn path_json(uplink: Option<f64>, socket_kb: usize) -> String {
    match uplink {
        Some(mbps) => format!("\"uplink_mbps\":{mbps},\"socket_kb\":{socket_kb}"),
        None => "\"uplink_mbps\":null,\"socket_kb\":null".to_owned(),
    }
}

/// A string as JSON.
pub fn json(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
