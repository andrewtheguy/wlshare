//! The daemon's end of the link to an encoding agent ([`crate::agent::link`]): where
//! the agent is, and a stream on it as the encoder a picture is handed to.
//!
//! A stream is a connection: opened, each end's key proved to the other, and
//! asked for an encoder over the picture's size; then every frame is what
//! changed of the picture, sent from where it lies, and the access unit, read
//! back. A stream dropped closes its connection, which ends the agent's
//! encoder. Where the daemon shares memory with the agent
//! ([`crate::agent::shared`]), the agent places each stream's picture in it
//! as it opens the stream, or refuses the stream where the memory has no
//! room, the stream's planes are that picture, and what changed is
//! converted there and not sent. Where it shares none, what changed is sent
//! packed ([`crate::agent::pack`]), or copied as it is where the daemon is
//! set to ([`Agent::copying`]), from a buffer of the stream's own.
//!
//! A session waits on its stream, so every wait here has an end: a
//! connection is made within three seconds an address, a handshake done within
//! [`HANDSHAKE_WITHIN`] and a frame within [`FRAME_WITHIN`], each as a whole,
//! and an agent gone while its stream stood idle has failed the connection
//! by the keepalive before the next frame is sent. The agent's name is
//! looked up once and not for every stream, and is the first address it
//! has, as a WireGuard endpoint's is: on the link this is for a name has
//! one, and where it has more the agent is better named by its address.

use std::io::{IoSlice, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::Context as _;

use crate::agent::link::{
    Codec, Coding, FRAME_HEAD, FRAME_WITHIN, Frame, HANDSHAKE_WITHIN, MAX_SIDE, Mac as _, PROOF,
    Request, Role, SPAN_HEAD, Span, Timed, hello, keepalive, nonce, open_request, places, proof,
    read_coded, read_hello, read_opened, read_placed, read_proved, read_seen,
};
use crate::agent::pack::Packed;
use crate::agent::shared::{Picture, Region};
use crate::agent::zerocopy::ZeroCopy;
use crate::h264::x264::Samples;
use crate::h264::{Backend, Format, Planes, most_coded};

/// How long a connection to the agent may take to open.
const CONNECT: Duration = Duration::from_secs(3);

/// What a read wrote into since the last frame: the macroblocks no frame has
/// coded as they stand, as rectangles of the coded picture, a row's run of
/// them joined to the same run of the row above.
fn changed(planes: &Planes) -> Vec<Span> {
    let (width, height) = planes.coded;
    let mut spans: Vec<Span> = Vec::new();
    // The rectangles that reach down to the row at hand, by where they are
    // in `spans`: the ones a run of this row can carry on.
    let mut reaching: Vec<usize> = Vec::new();
    for (row, still) in planes.still.chunks(planes.across).enumerate() {
        let top = row * 16;
        let bottom = (top + 16).min(height);
        let mut carried = Vec::new();
        let mut at = 0;
        while at < still.len() {
            if still[at] != 0 {
                at += 1;
                continue;
            }
            let run = still[at..].iter().take_while(|s| **s == 0).count();
            let (x, w) = (at * 16, ((at + run) * 16).min(width) - at * 16);
            at += run;
            match reaching
                .iter()
                .find(|&&n| spans[n].x == x && spans[n].w == w)
            {
                Some(&n) => {
                    spans[n].h = bottom - spans[n].y;
                    carried.push(n);
                }
                None => {
                    carried.push(spans.len());
                    spans.push(Span {
                        x,
                        y: top,
                        w,
                        h: bottom - top,
                    });
                }
            }
        }
        reaching = carried;
    }
    spans
}

/// An encoding agent as the daemon is configured with it: where it listens,
/// the key it shares, and the memory it shares, if it does.
#[derive(Clone)]
pub struct Agent {
    address: String,
    key: Arc<[u8]>,
    shared: Option<Arc<Region>>,
    /// Whether the rows that cross the connection are copied as they are,
    /// none packed.
    copies: bool,
    /// Whether the agent codes H.264 by its hardware where it has some, as
    /// the daemon's `video_encoder` at `prefer-hardware` asks, or on its
    /// processor.
    hardware: bool,
    /// Whether its streams are the tiles' regions ([`crate::agent::link::REGION`]).
    regions: bool,
    /// The address the name was last found at, every clone's: none until a
    /// stream looks, and none again once a stream could not be opened there.
    found: Arc<Mutex<Option<SocketAddr>>>,
}

impl std::fmt::Debug for Agent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The key is nobody's to read in a log.
        f.debug_struct("Agent")
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}

impl Agent {
    /// The agent at `address`, a host and port, sharing `key`.
    pub fn new(address: String, key: Vec<u8>) -> Self {
        Self {
            address,
            key: key.into(),
            shared: None,
            copies: false,
            hardware: true,
            regions: false,
            found: Arc::default(),
        }
    }

    /// The agent, sent the rows that cross the connection as they are and
    /// not packed: for a link that carries them sooner than they pack.
    pub fn copying(mut self) -> Self {
        self.copies = true;
        self
    }

    /// Whether the rows that cross the connection are copied as they are.
    pub fn copies(&self) -> bool {
        self.copies
    }

    /// The agent, asked to code H.264 on its processor, by libx264, even
    /// where it has a hardware encoder: the daemon's `video_encoder` at
    /// `prefer-software`.
    pub fn software(mut self) -> Self {
        self.hardware = false;
        self
    }

    /// The agent, its streams the tiles' regions, each a rectangle of the
    /// desktop where it moves ([`crate::agent::link::REGION`]).
    pub fn regions(mut self) -> Self {
        self.regions = true;
        self
    }

    /// Whether the agent is asked to code H.264 by its hardware where it
    /// has some.
    pub fn prefers_hardware(&self) -> bool {
        self.hardware
    }

    /// The agent, sharing `region` with this daemon: its streams' pictures
    /// written there.
    pub fn sharing(mut self, region: Arc<Region>) -> Self {
        self.shared = Some(region);
        self
    }

    /// Whether `address` is one an agent can be at, a host and a port: an
    /// error says what it is short of, before anything is looked up.
    pub fn check(address: &str) -> anyhow::Result<()> {
        if let Ok(numeric) = address.parse::<SocketAddr>() {
            anyhow::ensure!(
                numeric.port() != 0,
                "{address:?} names no port: 0 is not one"
            );
            return Ok(());
        }
        let (host, port) = address
            .rsplit_once(':')
            .with_context(|| format!("{address:?} names no port: an agent is at host:port"))?;
        anyhow::ensure!(
            !host.is_empty() && !host.contains([':', '[', ']']),
            "{address:?} is no host:port: an IPv6 address goes in brackets, [address]:port"
        );
        anyhow::ensure!(
            port.parse::<u16>().is_ok_and(|port| port != 0),
            "{address:?} names no port: {port:?} is not one"
        );
        Ok(())
    }

    /// Where the agent listens, as configured.
    pub fn address(&self) -> &str {
        &self.address
    }

    /// The agent at `address`, its name last found at `found`, as an
    /// earlier lookup might have left it.
    #[cfg(test)]
    pub(crate) fn last_found_at(address: String, found: SocketAddr, key: Vec<u8>) -> Self {
        let agent = Self::new(address, key);
        *agent.found() = Some(found);
        agent
    }

    fn found(&self) -> std::sync::MutexGuard<'_, Option<SocketAddr>> {
        self.found.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The address to look for the agent at: the first its name has.
    ///
    /// The name is looked up by the first stream and by none after it, a
    /// lookup being the resolver's to take its time over, on the session
    /// that waits; until a stream cannot be opened there, when the address
    /// is forgotten ([`Self::forget`]) and the next stream looks again, an
    /// agent's address being free to change. Its other addresses are not
    /// tried.
    fn at(&self) -> anyhow::Result<SocketAddr> {
        let mut found = self.found();
        if let Some(found) = *found {
            return Ok(found);
        }
        let first = self
            .address
            .to_socket_addrs()
            .context("looking its address up")?
            .next()
            .context("its name has no address")?;
        *found = Some(first);
        Ok(first)
    }

    /// No stream could be opened where the name was found.
    fn forget(&self) {
        *self.found() = None;
    }
}

/// A connection to `address`, nothing yet said on it.
fn connect(address: &SocketAddr) -> std::io::Result<TcpStream> {
    let link = TcpStream::connect_timeout(address, CONNECT)?;
    link.set_nodelay(true)?;
    keepalive(&link)?;
    Ok(link)
}

/// Where a stream's rows go: written into its picture in shared memory, or
/// packed to cross the connection.
enum Rows {
    Shared(Picture),
    Packed(Packed),
}

/// One stream on an agent: the connection it is coded over.
pub struct Stream {
    link: TcpStream,
    /// The format of the picture its codec takes.
    format: Format,
    /// Where the stream's picture is in shared memory, or its rows packed,
    /// to cross the connection from there: the one or the other.
    rows: Rows,
    /// A frame's request less its rows: the frame's header and each
    /// rectangle's, kept for the next one's bytes.
    head: Vec<u8>,
    /// The most bytes an access unit of this picture is taken to be.
    most: usize,
    /// The pictures' pages handed to the kernel to send.
    sends: ZeroCopy,
    /// Whether a frame has failed, after which none is sent.
    failed: bool,
    /// How long a frame may take, sent and answered: [`FRAME_WITHIN`], and
    /// less in the tests.
    within: Duration,
}

impl Stream {
    /// A stream in `codec` over a coded picture of `size` on `agent`: both
    /// sides even for H.264 ([`Planes::coded_size`]).
    pub fn open(agent: &Agent, codec: Codec, size: (usize, usize)) -> anyhow::Result<Self> {
        Self::open_of(agent, codec, Samples::Luma, size)
    }

    /// [`Self::open`], of pictures whose luma holds `samples`, which the
    /// agent's libx264 is set for: a plane of H.264 at 4:4:4 in three.
    pub fn open_of(
        agent: &Agent,
        codec: Codec,
        samples: Samples,
        size: (usize, usize),
    ) -> anyhow::Result<Self> {
        Self::open_coded(agent, codec, samples, size)?.ok_or_else(|| {
            anyhow::anyhow!(
                "the encoding agent at {} codes no {codec}, as it said",
                agent.address
            )
        })
    }

    /// [`Self::open`], or `None` where the agent says it codes no `codec`
    /// ([`crate::agent::link::Codes`]), the connection closed having asked
    /// for no stream: an agent away, or failing to open the stream, is an
    /// error as it is for [`Self::open`].
    pub fn open_if_coded(
        agent: &Agent,
        codec: Codec,
        size: (usize, usize),
    ) -> anyhow::Result<Option<Self>> {
        Self::open_coded(agent, codec, Samples::Luma, size)
    }

    /// [`Self::open_if_coded`], of pictures whose luma holds `samples`.
    fn open_coded(
        agent: &Agent,
        codec: Codec,
        samples: Samples,
        size: (usize, usize),
    ) -> anyhow::Result<Option<Self>> {
        let coding = Coding {
            hardware: agent.hardware,
            samples,
            region: agent.regions,
        };
        let opened = agent
            .at()
            .and_then(|address| Self::open_at(agent, &address, codec, coding, size));
        if opened.is_err() {
            agent.forget();
        }
        opened.with_context(|| format!("the encoding agent at {}", agent.address))
    }

    /// [`Self::open_coded`], at the address the agent's name was found at.
    fn open_at(
        agent: &Agent,
        address: &SocketAddr,
        codec: Codec,
        coding: Coding,
        (width, height): (usize, usize),
    ) -> anyhow::Result<Option<Self>> {
        let format = codec.format();
        anyhow::ensure!(
            width <= MAX_SIDE && height <= MAX_SIDE,
            "a {width}x{height} picture is past the {MAX_SIDE} pixels a side an agent takes"
        );
        let link = connect(address).context("connecting")?;
        // The handshake as a whole, the agent's opening of its encoder
        // included, in the one time.
        let mut timed = Timed::new(&link);
        timed.within(HANDSHAKE_WITHIN);
        let ours = nonce();
        timed
            .write_all(&hello(&ours))
            .context("sending the hello")?;
        let theirs = read_hello(&mut timed)?;
        let (its, codes) = read_proved(&mut timed)?;
        proof(&agent.key, Role::Agent, &ours, &theirs)?
            .verify_slice(&its)
            .map_err(|_| anyhow::anyhow!("its key is not this daemon's"))?;
        if !codes.codes(codec) {
            // Closed here having asked for nothing, which the agent takes
            // for no stream.
            return Ok(None);
        }
        let proved: [u8; PROOF] = proof(&agent.key, Role::Daemon, &ours, &theirs)?
            .finalize()
            .into_bytes()
            .into();
        let shared = agent
            .shared
            .as_ref()
            .map_or(0, |region| region.len() as u64);
        let asked = Request {
            codec,
            coding,
            size: (width, height),
            shared,
        };
        timed
            .write_all(&open_request(&proved, asked))
            .context("asking for a stream")?;
        read_opened(&mut timed).context("opening a stream")?;
        let rows = match &agent.shared {
            None if agent.copies => Rows::Packed(Packed::copying()),
            None => Rows::Packed(Packed::default()),
            Some(region) => {
                // The places this daemon's streams hold, for the agent to
                // place the stream clear of, the daemon's streams placed one
                // at a time so that none is placed before another's place is
                // one of them: the agent may have let a place go that a
                // stream here still converts into, until a frame finds its
                // connection gone. Its encoder is open by now, so the wait
                // is only on others' placing.
                let placing = region.opening();
                timed
                    .write_all(&places(&region.held())?)
                    .context("naming its places in shared memory")?;
                let at = read_placed(&mut timed).context("placing its picture")?;
                let mut picture = Picture::new(region.clone(), at, format, (width, height))?;
                drop(placing);
                // Written where the picture starts, for the agent to find
                // there: two ends that map other memory find out now.
                let mark = nonce();
                picture.mark(&mark)?;
                timed.write_all(&mark).context("sending its mark")?;
                read_seen(&mut timed).context("the shared memory")?;
                Rows::Shared(picture)
            }
        };
        let sends = ZeroCopy::new(&link).context("sending zero-copy")?;
        Ok(Some(Self {
            link,
            format,
            rows,
            head: Vec::new(),
            // The agent's own buffer for one.
            most: most_coded(format, (width, height)),
            sends,
            failed: false,
            within: FRAME_WITHIN,
        }))
    }
}

impl Stream {
    /// Whether the stream's picture is in shared memory.
    pub fn shares(&self) -> bool {
        matches!(self.rows, Rows::Shared(_))
    }

    /// Whether the stream still sends its pictures zero-copy: not once the
    /// kernel has copied one anyway.
    #[cfg(test)]
    pub(crate) fn zero_copy(&self) -> bool {
        self.sends.on()
    }

    /// Frames given `within` each, sent and answered.
    #[cfg(test)]
    pub(crate) fn frames_within(&mut self, within: Duration) {
        self.within = within;
    }

    /// A failed frame's pages left with the kernel until the agent's end
    /// goes, and `freed` told once their buffers are freed
    /// ([`crate::agent::zerocopy::ZeroCopy::hold`]).
    #[cfg(test)]
    pub(crate) fn hold_cleanup(&mut self, freed: std::sync::mpsc::Sender<()>) {
        self.sends.hold(freed);
    }
}

impl Backend for Stream {
    fn planes(&mut self, width: u16, height: u16) -> Planes {
        // The picture's planes once; planes of the daemon's own after that,
        // which a frame refuses.
        match &mut self.rows {
            Rows::Shared(picture) => picture.planes(),
            Rows::Packed(_) => None,
        }
        .unwrap_or_else(|| Planes::new(self.format, width, height))
    }

    fn frame(
        &mut self,
        planes: &mut Planes,
        keyframe: bool,
        qp: u8,
        out: &mut Vec<u8>,
    ) -> anyhow::Result<bool> {
        anyhow::ensure!(
            !self.failed,
            "the encoding agent's stream failed a frame before"
        );
        anyhow::ensure!(
            planes.format == self.format,
            "planes in {:?} were handed to the encoding agent's stream in {:?}",
            planes.format,
            self.format
        );
        let spans = changed(planes);
        let head = &mut self.head;
        head.clear();
        let frame = Frame {
            keyframe,
            refine: planes.refine,
            quantizer: qp,
            spans: spans.len() as u32,
        };
        head.extend_from_slice(&frame.header());
        for span in &spans {
            head.extend_from_slice(&span.header());
        }
        // The request as it is sent: in shared memory, the rows already
        // there, converted into the planes that are its picture, and the
        // headers alone sent, the agent being done with the picture since its
        // last answer; otherwise the headers, and between them each
        // rectangle's rows packed, sent from the stream's buffer of them,
        // whose pages the kernel may hold as it sends them
        // ([`crate::agent::zerocopy`]).
        let mut request = vec![IoSlice::new(&head[..FRAME_HEAD])];
        match &mut self.rows {
            Rows::Shared(picture) => {
                anyhow::ensure!(
                    picture.holds(planes),
                    "the encoding agent's stream was handed planes of its own, not its picture in shared memory"
                );
                picture.written();
                request.push(IoSlice::new(&head[FRAME_HEAD..]));
            }
            Rows::Packed(packed) => {
                packed.clear();
                let rows: Vec<_> = spans.iter().map(|span| packed.rows(span, planes)).collect();
                for (header, rows) in head[FRAME_HEAD..].chunks(SPAN_HEAD).zip(rows) {
                    request.push(IoSlice::new(header));
                    request.push(IoSlice::new(&packed.bytes()[rows]));
                }
            }
        }
        // The picture sent and the access unit read back in the one time.
        let mut link = Timed::new(&self.link);
        link.within(self.within);
        let coded = (|| {
            self.sends
                .send(&mut link, &mut request)
                .context("sending it a picture")?;
            let coded = read_coded(&mut link)?;
            // The planes are read into again once this returns: not before
            // the kernel is done sending them.
            self.sends
                .settle(&link)
                .context("waiting for the kernel to be done with the picture")?;
            let Some(length) = coded else {
                return Ok(false);
            };
            anyhow::ensure!(
                length <= self.most,
                "its frame of {length} bytes is more than the picture's own"
            );
            let start = out.len();
            out.resize(start + length, 0);
            if let Err(e) = link.read_exact(&mut out[start..]) {
                out.truncate(start);
                return Err(e).context("reading its frame");
            }
            Ok(true)
        })();
        if coded.is_err() {
            // No frame is sent after. The kernel may still hold pages of the
            // packed rows, and of the headers, sent zero-copy and not
            // settled: those buffers are kept until the kernel is done with
            // them. Planes that are the picture in shared memory, which the
            // agent may be reading still, are the daemon's own from now on,
            // and none of the region's, which the agent is free to give
            // another stream once it is done.
            self.failed = true;
            let pending = self.sends.pending();
            let mut buffers = Vec::new();
            match &mut self.rows {
                Rows::Shared(_) => (planes.y, planes.uv) = planes.black(),
                Rows::Packed(packed) if pending => buffers.push(packed.take()),
                Rows::Packed(_) => {}
            }
            if pending {
                buffers.push(std::mem::take(&mut self.head));
            }
            self.sends.abandon(&self.link, buffers);
        }
        coded.context("the encoding agent")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Planes whose macroblocks have all been coded as they stand.
    fn coded(width: u16, height: u16) -> Planes {
        let mut planes = Planes::new(Format::Nv12, width, height);
        planes.still.fill(1);
        planes
    }

    #[test]
    fn a_new_picture_is_sent_whole_in_one_rectangle() {
        let planes = Planes::new(Format::Nv12, 100, 70);
        assert_eq!(
            changed(&planes),
            [Span {
                x: 0,
                y: 0,
                w: 100,
                h: 70
            }]
        );
        assert!(changed(&coded(100, 70)).is_empty());
    }

    /// Macroblocks touched are sent as whole macroblocks, clipped to the
    /// coded picture, and a run joins the same run above it and no other.
    #[test]
    fn what_changed_is_whole_macroblocks_joined_across_and_down() {
        let mut planes = coded(100, 70);
        // One sample in the second macroblock of the second row.
        planes.touch((20, 20), (22, 22));
        assert_eq!(
            changed(&planes),
            [Span {
                x: 16,
                y: 16,
                w: 16,
                h: 16
            }]
        );
        // A column two macroblocks wide down the right edge, and the bottom
        // row's first macroblock: the picture's last column and row are
        // partial macroblocks.
        let mut planes = coded(100, 70);
        planes.touch((70, 0), (100, 70));
        planes.touch((0, 66), (2, 70));
        assert_eq!(
            changed(&planes),
            [
                Span {
                    x: 64,
                    y: 0,
                    w: 36,
                    h: 70
                },
                Span {
                    x: 0,
                    y: 64,
                    w: 16,
                    h: 6
                }
            ]
        );
        // A run under one of another width starts a rectangle of its own,
        // and a rectangle a row did not carry on is not picked up again.
        let mut planes = coded(100, 70);
        planes.touch((0, 0), (32, 16));
        planes.touch((0, 16), (16, 32));
        planes.touch((0, 48), (32, 64));
        assert_eq!(
            changed(&planes),
            [
                Span {
                    x: 0,
                    y: 0,
                    w: 32,
                    h: 16
                },
                Span {
                    x: 0,
                    y: 16,
                    w: 16,
                    h: 16
                },
                Span {
                    x: 0,
                    y: 48,
                    w: 32,
                    h: 16
                }
            ]
        );
    }

    /// An agent is at a host and a port, and an address that is not is told
    /// what it is short of.
    #[test]
    fn an_agents_address_is_a_host_and_a_port() {
        for good in [
            "192.168.1.20:5990",
            "gpu.lan:5990",
            "[fe80::1]:5990",
            "gpu:1",
        ] {
            Agent::check(good).unwrap_or_else(|e| panic!("{good}: {e:#}"));
        }
        for bad in [
            "gpu.lan",
            "gpu.lan:",
            ":5990",
            "gpu.lan:0",
            "192.168.1.20:0",
            "[fe80::1]:0",
            "gpu.lan:port",
            "gpu.lan:70000",
            "fe80::1:5990",
            "[fe80::1]",
            "",
        ] {
            let why = Agent::check(bad).expect_err(bad).to_string();
            assert!(why.contains("port"), "{bad}: {why}");
        }
    }

    /// Every sample of what changed is in exactly one rectangle, however the
    /// macroblocks fall.
    #[test]
    fn the_rectangles_cover_what_changed_once() {
        let (w, h) = (150u16, 90u16);
        let mut state = 0x2545_F491u32;
        for _ in 0..200 {
            let mut planes = coded(w, h);
            for still in &mut planes.still {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                *still = u8::from(state.is_multiple_of(3));
            }
            let mut covered = vec![0u8; planes.still.len()];
            for span in changed(&planes) {
                assert!(span.x % 16 == 0 && span.y % 16 == 0, "{span:?}");
                assert!(span.x + span.w <= 150 && span.y + span.h <= 90, "{span:?}");
                for row in span.y / 16..(span.y + span.h).div_ceil(16) {
                    for column in span.x / 16..(span.x + span.w).div_ceil(16) {
                        covered[row * planes.across + column] += 1;
                    }
                }
            }
            for (covered, still) in covered.iter().zip(&planes.still) {
                assert_eq!(*covered, u8::from(*still == 0));
            }
        }
    }
}
