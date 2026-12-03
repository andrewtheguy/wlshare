//! The link between a daemon and an encoding agent: its bytes, which both ends
//! ([`crate::agent::client`], [`crate::agent::serve`]) build and parse here, and the
//! pre-shared key in front of them. Experimental.
//!
//! A daemon set to an agent has every stream of its video coded there and
//! none on its own machine: the daemon converts the picture as it does for
//! its own encoders, NV12 for H.264, sends the agent what changed of it, and
//! is sent the access unit back. The agent holds a copy of the picture and an
//! encoder over it, chosen as the daemon would have chosen its own: H.264 by
//! the agent's hardware ([`crate::h264::vaapi`]) where it has some and the
//! daemon prefers it, else by libx264 ([`crate::h264::x264`]), at the
//! settings the daemon's own would have, so the stream is the one the daemon
//! would have coded, quantizer by quantizer. A stream in HEVC at 4:4:4 is the
//! same with three whole planes at 4:4:4 for its picture, coded by a Mac's
//! hardware through VideoToolbox ([`crate::videotoolbox`]), which only an
//! agent on a Mac has and says it has ([`Codes`]); the daemon asks for one
//! for a client that takes it, and codes the picture at 4:4:4 as H.264 in
//! three planes where its agent has none.
//!
//! **TCP, a connection a stream.** A picture is megabytes and every byte of it
//! matters: a hole in a picture is coded as garbage, and a lost access unit
//! breaks every frame predicted from it. Over UDP that is fragmentation,
//! reassembly, retransmission and pacing to write, which is TCP written again;
//! what UDP would buy, a late packet not holding up the next, is nothing on
//! the one link this is for, a LAN that loses none. So each stream is one TCP
//! connection with Nagle's algorithm off, a frame one request and one reply.
//! A link slow or lossy enough to want more is the wrong place for raw
//! pictures at all.
//!
//! **The key.** Both ends hold one pre-shared key, a file's bytes. Each sends
//! a random, and proves the key to the other by an HMAC-SHA256 over both
//! randoms and its own role, the agent first, so neither end's proof can be
//! replayed to a later connection or reflected back at its sender. That is
//! all the key does: nothing after it is encrypted or authenticated, so the
//! pictures cross the link in the clear, and whoever can alter the
//! connection's packets can alter the pictures. It keeps a stranger on the
//! LAN from using the encoder or posing as it; a link that is not a trusted
//! LAN goes inside a tunnel (WireGuard, SSH).
//!
//! **The bytes**, big-endian. Each end opens with its hello, `WLEA`, the
//! link's version and 32 random bytes, and reads the other's; a version that
//! is not this one ends the connection, since both ends are wlshare and are
//! to be the same release. The agent sends its proof, 32 bytes, and a byte of
//! the codecs it codes beyond H.264, which every agent codes ([`Codes`]:
//! [`CODES_HEVC`]); the daemon its own proof, the codec, a byte ([`Codec`]: 0 for H.264, 1 for HEVC at 4:4:4), a
//! byte of flags for how it is coded ([`HARDWARE`],
//! [`COLOUR_DIFFERENCES`], [`REGION`]), the coded picture's width and height, each
//! `u16`, and the length of the
//! memory it shares with the agent, a `u64`, none for 0
//! ([`crate::agent::shared`]); the agent answers with a status byte, [`OK`]
//! or [`FAILED`] and why (a `u16` length and that many bytes of UTF-8), its
//! encoder open after [`OK`]. Where the daemon shares memory, it then sends
//! the places its streams hold in it ([`places`]), and the agent [`OK`] and
//! a `u64`, where in that memory the stream's picture is, clear of them, or
//! [`FAILED`] and why where the memory has no room for it: a stream's
//! pictures are in the memory where the two ends share it and cross the
//! connection where they share none, never one for the other. The daemon
//! then writes [`MARK`] random bytes where the picture starts and sends the
//! same bytes, and the agent answers [`OK`] if its memory has them there, or
//! [`FAILED`]: the two ends map other memory. A daemon whose agent codes
//! none of the codec it would ask for closes the connection having sent no
//! request, which the agent takes for no stream asked: that is how the
//! daemon learns it, as it opens the stream it would have.
//!
//! Then a frame at a time. The daemon: [`FRAME`], a flags byte ([`KEYFRAME`],
//! [`REFINE`]), the quantizer, the codec's own, a `u32` count of rectangles,
//! and each rectangle as its `x`, `y`, width and height, each `u16`, even at
//! 4:2:0, and, where the picture is not in shared memory, its luma rows and
//! then its chroma rows: at 4:2:0 half as many, of U and V by turns, and at
//! 4:4:4 the U plane's and then the V plane's, as many. Each row is packed
//! or, where the daemon is set to copy them, copied as it is, a byte before
//! it ([`crate::agent::pack`]); in shared memory the rows are in the
//! picture already. The agent: [`OK`], a `u32` length and the access unit;
//! [`NONE`] where its encoder made no frame; or [`FAILED`] and why, after
//! which the connection is closed. The daemon closes the connection to end
//! the stream.
//!
//! **What is sent.** The macroblocks a read wrote into since the last frame
//! ([`crate::h264::Planes::still`]), as rectangles of whole macroblocks merged across and
//! down: a stream's first frame is the whole picture, a typed letter a few
//! kilobytes, and a frame that only refines no pixels at all. A video filling
//! the screen is the whole picture every frame, 3 MB at 1920×1080: 93 MB a
//! second at 30 frames, three quarters of a gigabit link, and twice that at
//! 4:4:4. Over the
//! connection the rows are packed ([`crate::agent::pack`]), the video
//! measured in about half of that and one of noise over the whole range in
//! no less, the samples the same, unless the daemon is set to copy them as
//! they are for a link that carries them sooner than they pack. Where the two ends share memory
//! ([`crate::agent::shared`]), as a virtual machine and its host can, the
//! rows are written there and the rectangles alone are sent.
//!
//! **No fallback.** An agent that is away, refuses the key, has no room for
//! the picture in the memory the two share or fails a frame fails the stream
//! as any coder's failure does, and the session with it: a daemon set to an
//! agent codes nothing itself.
//!
//! **How long.** A handshake is done within [`HANDSHAKE_WITHIN`] and a frame
//! within [`FRAME_WITHIN`], first byte to last, however the other end spaces
//! its bytes ([`Timed`]); and an end that is no longer there is found out
//! within [`KEEPALIVE`], whether the connection stands idle or holds bytes
//! never acknowledged ([`keepalive`]).

use std::io::{IoSlice, Read, Write};
use std::net::TcpStream;
use std::ops::Range;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::Context as _;
use hmac::{Hmac, KeyInit as _};
use rand::Rng as _;
use sha2::Sha256;

use crate::h264::Format;
use crate::h264::x264::Samples;

pub use hmac::Mac;

/// What every hello starts with.
const MAGIC: [u8; 4] = *b"WLEA";

/// The link's version, which both ends must share: any change to its bytes
/// is another.
pub const VERSION: u16 = 12;

/// A hello's random.
pub const NONCE: usize = 32;

/// A proof: HMAC-SHA256's output, checked and made through [`Mac`].
pub const PROOF: usize = 32;

/// The random the daemon writes where a stream's picture starts in shared
/// memory, for the agent to look for there.
pub const MARK: usize = 32;

/// A hello: the magic, the version and the random.
pub const HELLO: usize = MAGIC.len() + 2 + NONCE;

/// The fewest bytes a key file holds, once trimmed: what 16 random bytes in
/// hexadecimal are.
pub const MIN_KEY: usize = 32;

/// The longest side of a picture an agent takes, past any H.264 level's.
pub const MAX_SIDE: usize = 8192;

/// What a stream is coded in, which the daemon names as it asks for one,
/// and with it the picture's format: the codecs an agent codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    /// H.264, its picture NV12 ([`Format::Nv12`]).
    H264,
    /// HEVC, its picture at 4:4:4 ([`Format::I444`]): Main 4:4:4 in
    /// hevc-wasm's shape, by a Mac's VideoToolbox, and on Linux by a mock in
    /// the place of a hardware encoder not written there ([`crate::hevc`]).
    Hevc,
}

impl Codec {
    /// The format of the picture the codec's encoder takes.
    pub fn format(self) -> Format {
        match self {
            Self::H264 => Format::Nv12,
            Self::Hevc => Format::I444,
        }
    }

    /// The coarsest of the codec's quantizers: 51, H.264's and HEVC's
    /// both.
    pub fn coarsest(self) -> u8 {
        match self {
            Self::H264 => 51,
            Self::Hevc => crate::hevc::COARSEST,
        }
    }

    /// Its byte in the daemon's request.
    fn byte(self) -> u8 {
        match self {
            Self::H264 => 0,
            Self::Hevc => 1,
        }
    }

    /// The codec a request's byte names: an error for one that names none.
    fn of(byte: u8) -> anyhow::Result<Self> {
        match byte {
            0 => Ok(Self::H264),
            1 => Ok(Self::Hevc),
            other => anyhow::bail!("{other} names no codec"),
        }
    }
}

impl std::fmt::Display for Codec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::H264 => "H.264",
            Self::Hevc => "HEVC at 4:4:4",
        })
    }
}

/// The agent's codes' bit for HEVC at 4:4:4 ([`Codes::hevc`]).
pub const CODES_HEVC: u8 = 1;

/// The codecs an agent codes beyond H.264, which every agent codes: what it
/// says after its proof, before the daemon asks for a stream.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Codes {
    /// HEVC at 4:4:4 in hevc-wasm's shape: an agent on a Mac whose
    /// VideoToolbox codes it ([`crate::videotoolbox::find`]).
    pub hevc: bool,
}

impl Codes {
    /// Whether the agent codes `codec`.
    pub fn codes(self, codec: Codec) -> bool {
        match codec {
            Codec::H264 => true,
            Codec::Hevc => self.hevc,
        }
    }

    /// Its byte after the agent's proof.
    fn byte(self) -> u8 {
        if self.hevc { CODES_HEVC } else { 0 }
    }

    /// The codes a byte says: an error for a bit that names no codec.
    fn of(byte: u8) -> anyhow::Result<Self> {
        anyhow::ensure!(byte & !CODES_HEVC == 0, "codes {byte:#04x} name no codecs");
        Ok(Self {
            hevc: byte & CODES_HEVC != 0,
        })
    }
}

impl std::fmt::Display for Codes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.hevc {
            "H.264 and HEVC at 4:4:4"
        } else {
            "H.264"
        })
    }
}

/// What the agent sends after the hellos: its proof and its [`Codes`].
pub const PROVED: usize = PROOF + 1;

/// The agent's proof and the codecs it codes.
pub fn proved(proof: &[u8; PROOF], codes: Codes) -> [u8; PROVED] {
    let mut proved = [0; PROVED];
    proved[..PROOF].copy_from_slice(proof);
    proved[PROOF] = codes.byte();
    proved
}

/// Read the agent's proof, for the daemon to check, and the codecs it
/// codes: an error for a byte of codes that names none.
pub fn read_proved(from: &mut impl Read) -> anyhow::Result<([u8; PROOF], Codes)> {
    let mut proved = [0; PROVED];
    from.read_exact(&mut proved)
        .context("reading its proof of the key")?;
    let codes = Codes::of(proved[PROOF])?;
    Ok((proved[..PROOF].try_into().expect("a proof"), codes))
}

/// A request's flag: the stream is coded by the agent's hardware encoder of
/// the codec where it has one, as the daemon's `video_encoder` at
/// `prefer-hardware` asks; without it, on the agent's processor. H.264's
/// alone: HEVC is a Mac's hardware's whatever it says, there being no
/// encoder of it on a processor.
pub const HARDWARE: u8 = 1;
/// A request's flag: the stream's luma is a plane of colour differences, a
/// plane of H.264 at 4:4:4 in three, which libx264 searches to a fraction of
/// a pixel ([`Samples::ColourDifference`]). H.264's alone.
pub const COLOUR_DIFFERENCES: u8 = 2;
/// A request's flag: the stream is one of the tiles' regions, a rectangle of
/// the desktop where it moves, and not the desktop's video. A Mac's agent
/// codes a region by libx264 whatever [`HARDWARE`] says, since VideoToolbox
/// refuses pictures of some shapes a region can be (3840x64); a Linux one as
/// any other stream. H.264's alone.
pub const REGION: u8 = 4;

/// How long a handshake may take, its first byte to its last: at the agent
/// until the key is proved, and at the daemon until the agent has opened its
/// encoder and said so.
pub const HANDSHAKE_WITHIN: Duration = Duration::from_secs(5);

/// How long a frame may take: at the daemon the picture sent, coded and the
/// access unit read back, which is how long a session stands still on an
/// agent that has stopped answering; at the agent, a request read from its
/// first byte to its last. A 3840×2160 picture is a second of a 100 Mbit
/// link, and a link slower than that is not one for raw pictures.
pub const FRAME_WITHIN: Duration = Duration::from_secs(5);

/// How long an end that has gone without a word is waited on before its
/// connection is closed: a stream is idle for as long as the desktop is
/// still, so only the keepalive tells. Half of it before the first probe,
/// and the rest three probes unanswered, the count said and not left
/// to the system's, which on Linux is nine. And as long for what was sent
/// to be acknowledged, since a connection with a frame in flight is not
/// idle and is not probed: there it is the retransmissions that tell, which
/// left to the system go on for a quarter of an hour.
pub const KEEPALIVE: Duration = Duration::from_secs(30);

/// The keepalive probes that go unanswered before an end is taken for gone.
const PROBES: u32 = 3;

/// The daemon's one message after the handshake: a frame to code.
pub const FRAME: u8 = 1;

/// A frame's flag: an IDR is asked for.
pub const KEYFRAME: u8 = 1;
/// A frame's flag: the encoder is to look at every macroblock again
/// ([`crate::h264::Planes::refine`]).
pub const REFINE: u8 = 2;

/// The agent's status: done, and for a frame, the access unit follows.
pub const OK: u8 = 0;
/// The agent's status: it could not, and why follows.
pub const FAILED: u8 = 1;
/// The agent's status for a frame: its encoder made none.
pub const NONE: u8 = 2;

/// Which end a proof is.
#[derive(Clone, Copy)]
pub enum Role {
    Daemon,
    Agent,
}

/// `TCP_RXT_CONNDROPTIME` (macOS's `netinet/tcp.h`), which the `libc` crate
/// does not have.
#[cfg(target_os = "macos")]
const TCP_RXT_CONNDROPTIME: libc::c_int = 0x80;

/// Have an end that is no longer there found out within [`KEEPALIVE`],
/// whether the connection stands idle or holds bytes it never acknowledged.
pub fn keepalive(stream: &TcpStream) -> std::io::Result<()> {
    let socket = socket2::SockRef::from(stream);
    socket.set_tcp_keepalive(
        &socket2::TcpKeepalive::new()
            .with_time(KEEPALIVE / 2)
            .with_interval(KEEPALIVE / 2 / PROBES)
            .with_retries(PROBES),
    )?;
    // Bytes sent and never acknowledged: retransmitted for so long, the
    // connection then dropped. Linux's `TCP_USER_TIMEOUT`; and on a Mac
    // agent its `TCP_RXT_CONNDROPTIME`, in seconds, which is a threshold and
    // no deadline: macOS looks at it as its retransmission timer fires, and
    // drops the connection at the first firing past it, which may be some
    // seconds later. A frame in flight is held to its own limit whatever
    // this does ([`FRAME_WITHIN`], by [`Timed`]).
    #[cfg(target_os = "linux")]
    return socket.set_tcp_user_timeout(Some(KEEPALIVE));
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd as _;
        let seconds = KEEPALIVE.as_secs() as libc::c_int;
        // SAFETY: the option's value is the `c_int` it is given the size of,
        // on a socket the stream holds open.
        let set = unsafe {
            libc::setsockopt(
                stream.as_raw_fd(),
                libc::IPPROTO_TCP,
                TCP_RXT_CONNDROPTIME,
                (&raw const seconds).cast(),
                size_of::<libc::c_int>() as libc::socklen_t,
            )
        };
        if set != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }
}

/// A connection read and written until a moment and no later, however the
/// other end spaces its bytes: each read and each write is given what is
/// left of the time, where a socket's own timeout is one call's and starts
/// again with every byte that arrives.
pub struct Timed<'a> {
    stream: &'a TcpStream,
    /// When what is read and written now is to be done, and the time it
    /// was given; `None` waits for as long as the other end takes.
    until: Option<(Instant, Duration)>,
}

impl<'a> Timed<'a> {
    /// The connection, waited on for as long as it takes until
    /// [`Self::within`] says otherwise.
    pub fn new(stream: &'a TcpStream) -> Self {
        Self {
            stream,
            until: None,
        }
    }

    /// What is read and written from now is done within `limit`.
    pub fn within(&mut self, limit: Duration) {
        self.until = Some((Instant::now() + limit, limit));
    }

    /// What is read and written from now takes as long as it takes.
    pub fn at_leisure(&mut self) {
        self.until = None;
    }

    /// The connection itself.
    pub fn stream(&self) -> &'a TcpStream {
        self.stream
    }

    /// [`Write::write_vectored`] by `sendmsg` with `flags`, of as many of
    /// `bufs` as one call takes.
    pub fn send_vectored(&mut self, bufs: &[IoSlice<'_>], flags: i32) -> std::io::Result<usize> {
        self.stream.set_write_timeout(self.left()?)?;
        socket2::SockRef::from(self.stream)
            .send_vectored_with_flags(&bufs[..bufs.len().min(MAX_IOV)], flags)
            .map_err(|e| self.said(e))
    }

    /// The time left, `None` where there is no limit; an error with none.
    pub fn left(&self) -> std::io::Result<Option<Duration>> {
        let Some((until, limit)) = self.until else {
            return Ok(None);
        };
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(late(limit));
        }
        Ok(Some(left))
    }

    /// A call's error, said as the limit it ran into where it is the
    /// socket's timeout: the system's word for that is "resource temporarily
    /// unavailable", which tells nobody what happened.
    fn said(&self, error: std::io::Error) -> std::io::Error {
        use std::io::ErrorKind::{TimedOut, WouldBlock};
        match self.until {
            Some((_, limit)) if matches!(error.kind(), TimedOut | WouldBlock) => late(limit),
            _ => error,
        }
    }
}

/// The most slices one `sendmsg` takes, the system's `UIO_MAXIOV`.
const MAX_IOV: usize = 1024;

/// The error of what was not done within `limit`.
fn late(limit: Duration) -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::TimedOut,
        format!("not done within {limit:?}"),
    )
}

impl Read for Timed<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.stream.set_read_timeout(self.left()?)?;
        let mut stream = self.stream;
        stream.read(buf).map_err(|e| self.said(e))
    }
}

impl Write for Timed<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.stream.set_write_timeout(self.left()?)?;
        let mut stream = self.stream;
        stream.write(buf).map_err(|e| self.said(e))
    }

    fn write_vectored(&mut self, bufs: &[IoSlice<'_>]) -> std::io::Result<usize> {
        self.stream.set_write_timeout(self.left()?)?;
        let mut stream = self.stream;
        stream.write_vectored(bufs).map_err(|e| self.said(e))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Write every byte of `slices`, in order, from where they lie: a picture's
/// rows go to the connection without being gathered into one buffer first.
pub fn write_all_vectored(
    to: &mut impl Write,
    mut slices: &mut [IoSlice<'_>],
) -> std::io::Result<()> {
    loop {
        // Past the slices with nothing in them, which no write would take.
        IoSlice::advance_slices(&mut slices, 0);
        if slices.is_empty() {
            return Ok(());
        }
        match to.write_vectored(slices) {
            Ok(0) => return Err(std::io::ErrorKind::WriteZero.into()),
            Ok(written) => IoSlice::advance_slices(&mut slices, written),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

/// The hello an end opens with, around its random.
pub fn hello(nonce: &[u8; NONCE]) -> [u8; HELLO] {
    let mut hello = [0; HELLO];
    hello[..4].copy_from_slice(&MAGIC);
    hello[4..6].copy_from_slice(&VERSION.to_be_bytes());
    hello[6..].copy_from_slice(nonce);
    hello
}

/// Read the other end's hello and return its random: an error for anything
/// that is not this link at this version.
pub fn read_hello(from: &mut impl Read) -> anyhow::Result<[u8; NONCE]> {
    let mut hello = [0; HELLO];
    from.read_exact(&mut hello).context("reading its hello")?;
    anyhow::ensure!(hello[..4] == MAGIC, "it is not an encoding agent's link");
    let version = u16::from_be_bytes([hello[4], hello[5]]);
    anyhow::ensure!(
        version == VERSION,
        "it speaks version {version} of the link and this end version {VERSION}: run the same wlshare at both ends"
    );
    Ok(hello[6..].try_into().expect("a hello's random"))
}

/// The proof of `key` that `role` gives over a connection's two randoms.
pub fn proof(
    key: &[u8],
    role: Role,
    daemon: &[u8; NONCE],
    agent: &[u8; NONCE],
) -> anyhow::Result<Hmac<Sha256>> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key)
        .map_err(|_| anyhow::anyhow!("the key is no HMAC key"))?;
    mac.update(match role {
        Role::Daemon => &b"wlshare encoding agent link: the daemon's proof"[..],
        Role::Agent => b"wlshare encoding agent link: the agent's proof",
    });
    mac.update(daemon);
    mac.update(agent);
    Ok(mac)
}

/// A new random for a hello.
pub fn nonce() -> [u8; NONCE] {
    let mut nonce = [0; NONCE];
    rand::rng().fill_bytes(&mut nonce);
    nonce
}

/// The pre-shared key a file holds: its bytes without the whitespace around
/// them, [`MIN_KEY`] at least.
pub fn read_key(path: &Path) -> anyhow::Result<Vec<u8>> {
    let key = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let key = key.trim_ascii();
    anyhow::ensure!(
        key.len() >= MIN_KEY,
        "{} holds a key of {} bytes, and one is at least {MIN_KEY}",
        path.display(),
        key.len()
    );
    Ok(key.to_vec())
}

/// The daemon's request for a stream, which ends its handshake: its proof
/// of the key, the codec, its flags, the coded picture's width and height,
/// and the length of the memory it shares with the agent.
pub const OPEN_REQUEST: usize = PROOF + 2 + 4 + 8;

/// What the daemon asks for in its request: a stream in `codec` over a
/// coded picture of `size`, coded as `coding` says, sharing `shared` bytes of
/// memory with the agent, none for 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub codec: Codec,
    pub coding: Coding,
    pub size: (usize, usize),
    pub shared: u64,
}

/// How a stream is coded beyond its codec, as the daemon would code it on
/// its own machine: by the hardware where there is some, and what its
/// pictures' luma holds, which libx264 is set for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Coding {
    /// By the agent's hardware encoder of the codec where it has one
    /// ([`HARDWARE`]).
    pub hardware: bool,
    /// What the pictures' luma holds ([`COLOUR_DIFFERENCES`]).
    pub samples: Samples,
    /// The stream is one of the tiles' regions ([`REGION`]).
    pub region: bool,
}

impl Coding {
    /// The flags' byte.
    fn byte(self) -> u8 {
        (if self.hardware { HARDWARE } else { 0 })
            | match self.samples {
                Samples::Luma => 0,
                Samples::ColourDifference => COLOUR_DIFFERENCES,
            }
            | if self.region { REGION } else { 0 }
    }

    /// The coding a request's flags name, for a stream in `codec`: an error
    /// for a flag that is none, or none of the codec's.
    fn of(byte: u8, codec: Codec) -> anyhow::Result<Self> {
        anyhow::ensure!(
            byte & !(HARDWARE | COLOUR_DIFFERENCES | REGION) == 0,
            "flags {byte:#04x} name no coding"
        );
        anyhow::ensure!(
            codec == Codec::H264 || byte & COLOUR_DIFFERENCES == 0,
            "a stream in {codec} is no plane of colour differences"
        );
        anyhow::ensure!(
            codec == Codec::H264 || byte & REGION == 0,
            "a stream in {codec} is no region of the tiles"
        );
        Ok(Self {
            hardware: byte & HARDWARE != 0,
            samples: if byte & COLOUR_DIFFERENCES != 0 {
                Samples::ColourDifference
            } else {
                Samples::Luma
            },
            region: byte & REGION != 0,
        })
    }
}

/// The daemon's request for the stream `asked` says, with its proof.
pub fn open_request(proof: &[u8; PROOF], asked: Request) -> [u8; OPEN_REQUEST] {
    let (width, height) = asked.size;
    let mut request = [0; OPEN_REQUEST];
    request[..PROOF].copy_from_slice(proof);
    request[PROOF] = asked.codec.byte();
    request[PROOF + 1] = asked.coding.byte();
    request[PROOF + 2..PROOF + 4].copy_from_slice(&(width as u16).to_be_bytes());
    request[PROOF + 4..PROOF + 6].copy_from_slice(&(height as u16).to_be_bytes());
    request[PROOF + 6..].copy_from_slice(&asked.shared.to_be_bytes());
    request
}

/// Read the daemon's request for a stream: its proof, for the agent to
/// check, and what it asks for; or `None` where the daemon closed the
/// connection before a byte of it, asking for no stream, as it does where
/// the agent codes none of the codec it would have asked for. An error for
/// a request cut short, a codec it does not name, or flags that are none of
/// the codec's.
pub fn read_open_request(from: &mut impl Read) -> anyhow::Result<Option<([u8; PROOF], Request)>> {
    let mut request = [0; OPEN_REQUEST];
    loop {
        match from.read(&mut request[..1]) {
            Ok(0) => return Ok(None),
            Ok(_) => break,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e).context("reading what stream it asks for"),
        }
    }
    from.read_exact(&mut request[1..])
        .context("reading what stream it asks for")?;
    let proof: [u8; PROOF] = request[..PROOF].try_into().expect("a proof");
    let rest = &request[PROOF..];
    let codec = Codec::of(rest[0])?;
    let coding = Coding::of(rest[1], codec)?;
    let [width, height] =
        [2, 4].map(|at| usize::from(u16::from_be_bytes([rest[at], rest[at + 1]])));
    let shared = u64::from_be_bytes(rest[6..].try_into().expect("a u64"));
    Ok(Some((
        proof,
        Request {
            codec,
            coding,
            size: (width, height),
            shared,
        },
    )))
}

/// The places the daemon's streams hold in the memory it shares, which it
/// may write into still ([`crate::agent::shared::Region::held`]): a `u16`
/// count, and each place where it starts and its length, each a `u64`.
/// An error for more places than a count names.
pub fn places(held: &[std::ops::Range<u64>]) -> anyhow::Result<Vec<u8>> {
    let count = u16::try_from(held.len()).map_err(|_| {
        anyhow::anyhow!(
            "its streams hold {} places in shared memory, past the {} the link names",
            held.len(),
            u16::MAX
        )
    })?;
    let mut places = Vec::with_capacity(2 + held.len() * 16);
    places.extend_from_slice(&count.to_be_bytes());
    for place in held {
        places.extend_from_slice(&place.start.to_be_bytes());
        places.extend_from_slice(&(place.end - place.start).to_be_bytes());
    }
    Ok(places)
}

/// Read the places the daemon's streams hold in `shared` bytes of memory,
/// the agent's own length of it: an error for a place past it or of no
/// bytes, or more places than it has pages.
pub fn read_places(from: &mut impl Read, shared: u64) -> anyhow::Result<Vec<std::ops::Range<u64>>> {
    let mut count = [0; 2];
    from.read_exact(&mut count)
        .context("reading how many places it holds")?;
    let count = u16::from_be_bytes(count);
    anyhow::ensure!(
        u64::from(count) * crate::agent::shared::ALIGN as u64 <= shared,
        "it holds {count} places in {shared} bytes of shared memory"
    );
    let mut held = Vec::with_capacity(usize::from(count));
    for _ in 0..count {
        let mut place = [0; 16];
        from.read_exact(&mut place)
            .context("reading the places it holds")?;
        let [start, length] =
            [0, 8].map(|at| u64::from_be_bytes(place[at..at + 8].try_into().expect("a u64")));
        let end = start
            .checked_add(length)
            .filter(|end| *end <= shared && length > 0);
        let end = end.with_context(|| {
            format!("it holds a place of {length} bytes at {start}, past its {shared} bytes")
        })?;
        held.push(start..end);
    }
    Ok(held)
}

/// A status byte's failure, as the agent writes it: [`FAILED`] and why.
pub fn failed(why: &str) -> Vec<u8> {
    let why = &why.as_bytes()[..why.len().min(usize::from(u16::MAX))];
    let mut message = vec![FAILED];
    message.extend_from_slice(&(why.len() as u16).to_be_bytes());
    message.extend_from_slice(why);
    message
}

/// The agent's answer to a stream's request it has opened an encoder for.
pub const OPENED: [u8; 1] = [OK];

/// The agent's answer to the daemon's places, where it has room: where in
/// shared memory the stream's picture is. Where it has none it answers
/// [`failed`].
pub fn placed(at: u64) -> [u8; 9] {
    let mut placed = [OK; 9];
    placed[1..].copy_from_slice(&at.to_be_bytes());
    placed
}

/// The agent's answer to the daemon's mark, found where the stream's picture
/// is.
pub const SEEN: [u8; 1] = [OK];

/// The agent's answer to a frame its encoder made none of.
pub const NO_FRAME: [u8; 1] = [NONE];

/// Read the agent's answer to a stream's request: its reason as the error
/// where it opened no encoder, and an error for [`NONE`], which answers a
/// frame and no request.
pub fn read_opened(from: &mut impl Read) -> anyhow::Result<()> {
    anyhow::ensure!(
        read_status(from)?,
        "it answered {NONE}, a frame's status and none of a stream's opening"
    );
    Ok(())
}

/// Read the agent's answer to the daemon's places: where in shared memory
/// the stream's picture is, and its reason as the error where it has no
/// room for it.
pub fn read_placed(from: &mut impl Read) -> anyhow::Result<u64> {
    anyhow::ensure!(
        read_status(from)?,
        "it answered {NONE}, a frame's status and none of a place's"
    );
    let mut at = [0; 8];
    from.read_exact(&mut at)
        .context("reading where its picture is")?;
    Ok(u64::from_be_bytes(at))
}

/// Read the agent's answer to the daemon's mark: its reason as the error
/// where it did not find it.
pub fn read_seen(from: &mut impl Read) -> anyhow::Result<()> {
    anyhow::ensure!(
        read_status(from)?,
        "it answered {NONE}, a frame's status and none of a mark's"
    );
    Ok(())
}

/// Read the agent's status byte: `true` for [`OK`], `false` for [`NONE`], and
/// for [`FAILED`] the reason it gives, as the error.
fn read_status(from: &mut impl Read) -> anyhow::Result<bool> {
    let mut status = [0];
    from.read_exact(&mut status)
        .context("waiting for its answer")?;
    match status[0] {
        OK => Ok(true),
        NONE => Ok(false),
        FAILED => {
            let mut length = [0; 2];
            from.read_exact(&mut length)?;
            let mut why = vec![0; usize::from(u16::from_be_bytes(length))];
            from.read_exact(&mut why)?;
            anyhow::bail!("{}", String::from_utf8_lossy(&why))
        }
        other => anyhow::bail!("it answered {other}, which is no status"),
    }
}

/// The head of a frame as the daemon sends it: its tag, flags, quantizer
/// and count of rectangles.
pub const FRAME_HEAD: usize = 7;

/// What the daemon asks of a frame, ahead of the frame's rectangles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    /// A keyframe is asked for.
    pub keyframe: bool,
    /// The encoder is to look at every macroblock again.
    pub refine: bool,
    /// The quantizer, the stream's codec's: 0 to 51, H.264's and HEVC's.
    pub quantizer: u8,
    /// How many rectangles follow.
    pub spans: u32,
}

impl Frame {
    /// The frame's head.
    pub fn header(&self) -> [u8; FRAME_HEAD] {
        let flags = if self.keyframe { KEYFRAME } else { 0 } | if self.refine { REFINE } else { 0 };
        let [a, b, c, d] = self.spans.to_be_bytes();
        [FRAME, flags, self.quantizer, a, b, c, d]
    }

    /// A frame's head read, its `tag` having been already, for a stream in
    /// `codec`: an error for a message that is no frame, or a quantizer
    /// that is none of the codec's.
    pub fn read(tag: u8, from: &mut impl Read, codec: Codec) -> anyhow::Result<Self> {
        anyhow::ensure!(tag == FRAME, "message {tag} is not a frame");
        let mut header = [0; FRAME_HEAD - 1];
        from.read_exact(&mut header).context("reading a frame")?;
        let [flags, quantizer, spans @ ..] = header;
        anyhow::ensure!(
            quantizer <= codec.coarsest(),
            "{quantizer} is no {codec} quantizer"
        );
        Ok(Self {
            keyframe: flags & KEYFRAME != 0,
            refine: flags & REFINE != 0,
            quantizer,
            spans: u32::from_be_bytes(spans),
        })
    }
}

/// The head of the agent's answer to a frame it coded: [`OK`] and the access
/// unit's length.
pub const CODED_HEAD: usize = 5;

/// The head of the agent's answer to a frame it coded into `length` bytes,
/// which follow it.
pub fn coded_head(length: u32) -> [u8; CODED_HEAD] {
    let [a, b, c, d] = length.to_be_bytes();
    [OK, a, b, c, d]
}

/// Read the head of the agent's answer to a frame: the length of the access
/// unit that follows, `None` where its encoder made no frame, and its reason
/// as the error where it failed.
pub fn read_coded(from: &mut impl Read) -> anyhow::Result<Option<usize>> {
    if !read_status(from)? {
        return Ok(None);
    }
    let mut length = [0; 4];
    from.read_exact(&mut length)
        .context("reading its frame's length")?;
    Ok(Some(u32::from_be_bytes(length) as usize))
}

/// A rectangle's header: its four numbers.
pub const SPAN_HEAD: usize = 8;

/// A rectangle of the coded picture, in luma samples, every number even at
/// 4:2:0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

impl Span {
    /// The rectangle's header.
    pub fn header(&self) -> [u8; SPAN_HEAD] {
        let [x, y, w, h] = [self.x, self.y, self.w, self.h].map(|n| (n as u16).to_be_bytes());
        [x[0], x[1], y[0], y[1], w[0], w[1], h[0], h[1]]
    }

    /// A rectangle read from its header, held to a `width`×`height` picture
    /// in `format`: with pixels, inside it, and at 4:2:0 even.
    pub fn read(
        from: &mut impl Read,
        (width, height): (usize, usize),
        format: Format,
    ) -> anyhow::Result<Self> {
        let mut header = [0; SPAN_HEAD];
        from.read_exact(&mut header)
            .context("reading a rectangle")?;
        let [x, y, w, h] =
            [0, 2, 4, 6].map(|at| usize::from(u16::from_be_bytes([header[at], header[at + 1]])));
        let even = format == Format::I444 || [x, y, w, h].iter().all(|n| n % 2 == 0);
        anyhow::ensure!(
            even && w > 0 && h > 0 && x + w <= width && y + h <= height,
            "a {w}x{h} rectangle at {x},{y} is no part of a {width}x{height} picture"
        );
        Ok(Self { x, y, w, h })
    }

    /// The rows of each plane the rectangle is, in the order they cross the
    /// link after its header, the planes' of [`crate::h264::Planes::split`]:
    /// the luma's, then at 4:2:0 the chroma's, half as many, and at 4:4:4
    /// the U plane's and the V plane's, as many.
    pub(crate) fn plane_rows(&self, format: Format) -> Vec<Range<usize>> {
        let rows = self.y..self.y + self.h;
        match format {
            Format::Nv12 => vec![rows, self.y / 2..(self.y + self.h) / 2],
            Format::I444 => vec![rows.clone(), rows.clone(), rows],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rectangle_outside_its_picture_is_refused() {
        let read = |span: Span| Span::read(&mut &span.header()[..], (100, 70), Format::Nv12);
        let inside = Span {
            x: 64,
            y: 64,
            w: 36,
            h: 6,
        };
        assert_eq!(read(inside).unwrap(), inside);
        for outside in [
            Span { w: 38, ..inside },
            Span { h: 8, ..inside },
            Span { w: 0, ..inside },
            Span { x: 65, ..inside },
            Span { h: 5, ..inside },
        ] {
            assert!(read(outside).is_err(), "{outside:?}");
        }
        // At 4:4:4 a rectangle of odd numbers is one, inside a picture of odd
        // sides; past it, or with no pixels, it is none.
        let read = |span: Span| Span::read(&mut &span.header()[..], (101, 71), Format::I444);
        let odd = Span {
            x: 65,
            y: 64,
            w: 36,
            h: 7,
        };
        assert_eq!(read(odd).unwrap(), odd);
        for outside in [
            Span { w: 37, ..odd },
            Span { h: 8, ..odd },
            Span { w: 0, ..odd },
        ] {
            assert!(read(outside).is_err(), "{outside:?}");
        }
    }

    /// Each message is read back as what it was written from, and is the
    /// bytes the link's second version puts on the wire.
    #[test]
    fn a_message_is_read_as_it_was_written() {
        let proof = [0xA5; PROOF];
        let asked = Request {
            codec: Codec::H264,
            coding: Coding {
                hardware: true,
                samples: Samples::Luma,
                region: false,
            },
            size: (1920, 1080),
            shared: 64 << 20,
        };
        let request = open_request(&proof, asked);
        assert_eq!(request[..PROOF], proof);
        assert_eq!(
            request[PROOF..],
            [0, 1, 0x07, 0x80, 0x04, 0x38, 0, 0, 0, 0, 0x04, 0, 0, 0]
        );
        assert_eq!(
            read_open_request(&mut &request[..]).unwrap().unwrap(),
            (proof, asked)
        );
        assert!(read_open_request(&mut &request[..OPEN_REQUEST - 1]).is_err());
        // A daemon that closes before a byte of it asks for no stream.
        assert!(read_open_request(&mut &[][..]).unwrap().is_none());

        // The agent's proof, and the codecs it codes beyond H.264.
        for (codes, byte) in [(Codes { hevc: false }, 0), (Codes { hevc: true }, 1)] {
            let sent = proved(&proof, codes);
            assert_eq!(sent[..PROOF], proof);
            assert_eq!(sent[PROOF..], [byte]);
            assert_eq!(read_proved(&mut &sent[..]).unwrap(), (proof, codes));
            assert!(codes.codes(Codec::H264));
            assert_eq!(codes.codes(Codec::Hevc), codes.hevc);
        }
        let mut other = proved(&proof, Codes::default());
        other[PROOF] = 2;
        assert!(
            read_proved(&mut &other[..])
                .unwrap_err()
                .to_string()
                .contains("name no codecs")
        );
        assert!(read_proved(&mut &other[..PROOF]).is_err());
        let plane = Request {
            codec: Codec::H264,
            coding: Coding {
                hardware: false,
                samples: Samples::ColourDifference,
                region: false,
            },
            size: (1920, 1080),
            shared: 0,
        };
        let request = open_request(&proof, plane);
        assert_eq!(request[PROOF..PROOF + 2], [0, 2]);
        assert_eq!(
            read_open_request(&mut &request[..]).unwrap().unwrap(),
            (proof, plane)
        );
        let region = Request {
            codec: Codec::H264,
            coding: Coding {
                hardware: true,
                samples: Samples::Luma,
                region: true,
            },
            size: (3840, 64),
            shared: 0,
        };
        let request = open_request(&proof, region);
        assert_eq!(request[PROOF..PROOF + 2], [0, 5]);
        assert_eq!(
            read_open_request(&mut &request[..]).unwrap().unwrap(),
            (proof, region)
        );
        let software = Coding {
            hardware: false,
            samples: Samples::Luma,
            region: false,
        };
        let hevc = Request {
            codec: Codec::Hevc,
            coding: software,
            size: (1921, 1081),
            shared: 0,
        };
        let request = open_request(&proof, hevc);
        assert_eq!(
            request[PROOF..],
            [1, 0, 0x07, 0x81, 0x04, 0x39, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(
            read_open_request(&mut &request[..]).unwrap().unwrap(),
            (proof, hevc)
        );
        let why = |at: usize, byte: u8| {
            let mut other = request;
            other[PROOF + at] = byte;
            read_open_request(&mut &other[..]).unwrap_err().to_string()
        };
        assert!(why(0, 2).contains("2 names no codec"));
        assert!(why(1, 8).contains("name no coding"));
        assert!(why(1, COLOUR_DIFFERENCES).contains("HEVC at 4:4:4 is no plane"));
        assert!(why(1, REGION).contains("HEVC at 4:4:4 is no region"));

        // The places its streams hold, each where it starts and its length.
        let held = [0x1000..0x5000, 0x10_0000..0x10_2000];
        let sent = places(&held).unwrap();
        assert_eq!(
            sent,
            [
                0, 2, 0, 0, 0, 0, 0, 0, 0x10, 0, 0, 0, 0, 0, 0, 0, 0x40, 0, 0, 0, 0, 0, 0, 0x10, 0,
                0, 0, 0, 0, 0, 0, 0, 0x20, 0
            ]
        );
        let read = |sent: &[u8], shared| read_places(&mut &sent[..], shared);
        assert_eq!(read(&sent, 1 << 21).unwrap(), held);
        assert_eq!(read(&places(&[]).unwrap(), 1 << 21).unwrap(), []);
        assert!(read(&sent[..sent.len() - 1], 1 << 21).is_err());
        // None past the memory, or of no bytes.
        for place in [(1u64 << 21) - 0x1000..(1 << 21) + 0x1000, 0x1000..0x1000] {
            let sent = places(std::slice::from_ref(&place)).unwrap();
            assert!(read(&sent, 1 << 21).is_err(), "{place:?}");
        }
        // Nor more than the memory has pages, each place in it.
        let why = read(&places(&[0..0x800, 0x800..0x1000]).unwrap(), 0x1000)
            .unwrap_err()
            .to_string();
        assert!(why.contains("2 places in 4096 bytes"), "{why}");
        // And no more places than the count names.
        let many: Vec<_> = std::iter::repeat_n(0..0x1000u64, 1 << 16).collect();
        assert!(places(&many[..(1 << 16) - 1]).is_ok());
        let why = places(&many).unwrap_err().to_string();
        assert!(why.contains("65536 places"), "{why}");

        let frame = Frame {
            keyframe: true,
            refine: false,
            quantizer: 28,
            spans: 0x0102_0304,
        };
        assert_eq!(frame.header(), [FRAME, KEYFRAME, 28, 1, 2, 3, 4]);
        let refining = Frame {
            keyframe: false,
            refine: true,
            quantizer: 51,
            spans: 0,
        };
        assert_eq!(refining.header(), [FRAME, REFINE, 51, 0, 0, 0, 0]);
        let both = Frame {
            keyframe: true,
            refine: true,
            quantizer: 0,
            spans: 1,
        };
        assert_eq!(both.header(), [FRAME, KEYFRAME | REFINE, 0, 0, 0, 0, 1]);
        for frame in [frame, refining, both] {
            let header = frame.header();
            for codec in [Codec::H264, Codec::Hevc] {
                assert_eq!(
                    Frame::read(header[0], &mut &header[1..], codec).unwrap(),
                    frame
                );
            }
        }
        let why = |tag, rest: &[u8], codec| {
            Frame::read(tag, &mut &rest[..], codec)
                .unwrap_err()
                .to_string()
        };
        assert!(why(9, &[0, 28, 0, 0, 0, 0], Codec::H264).contains("not a frame"));
        // A quantizer past 51 is neither codec's.
        assert!(why(FRAME, &[0, 52, 0, 0, 0, 0], Codec::H264).contains("no H.264 quantizer"));
        let hevc = Frame::read(FRAME, &mut &[0, 51, 0, 0, 0, 0][..], Codec::Hevc).unwrap();
        assert_eq!(hevc.quantizer, 51);
        assert!(
            why(FRAME, &[0, 52, 0, 0, 0, 0], Codec::Hevc).contains("no HEVC at 4:4:4 quantizer")
        );
        assert!(Frame::read(FRAME, &mut &[0, 28, 0][..], Codec::H264).is_err());

        assert_eq!(coded_head(0x0A0B_0C0D), [OK, 0x0A, 0x0B, 0x0C, 0x0D]);
        let coded = |answer: &[u8]| read_coded(&mut &answer[..]);
        assert_eq!(coded(&coded_head(70_000)).unwrap(), Some(70_000));
        assert_eq!(coded(&[NONE]).unwrap(), None);
        assert_eq!(failed("the GPU is busy")[..3], [FAILED, 0, 15]);
        let why = coded(&failed("the GPU is busy")).unwrap_err().to_string();
        assert_eq!(why, "the GPU is busy");
        assert!(coded(&[7]).unwrap_err().to_string().contains("no status"));
        assert!(coded(&[OK, 0, 0]).is_err());

        assert_eq!((OPENED, SEEN, NO_FRAME), ([OK], [OK], [NONE]));
        assert_eq!(placed(0x1000), [OK, 0, 0, 0, 0, 0, 0, 0x10, 0]);
        let at = |answer: &[u8]| read_placed(&mut &answer[..]);
        assert_eq!(at(&placed(0x1000)).unwrap(), 0x1000);
        assert_eq!(at(&placed(0)).unwrap(), 0);
        let why = at(&failed("no room")).unwrap_err().to_string();
        assert_eq!(why, "no room");
        assert!(
            at(&NO_FRAME)
                .unwrap_err()
                .to_string()
                .contains("a frame's status")
        );
        assert!(at(&[OK, 0, 0]).is_err());
        let read = |answer: &[u8]| read_opened(&mut &answer[..]);
        read(&OPENED).unwrap();
        let why = read(&failed("no encoder")).unwrap_err().to_string();
        assert_eq!(why, "no encoder");
        let why = read(&NO_FRAME).unwrap_err().to_string();
        assert!(why.contains("a frame's status"), "{why}");
        read_seen(&mut &SEEN[..]).unwrap();
        let why = read_seen(&mut &failed("not this memory")[..]).unwrap_err();
        assert_eq!(why.to_string(), "not this memory");
    }

    /// A proof is its key's, its role's and its connection's: none passes
    /// for another.
    #[test]
    fn a_proof_is_of_one_key_one_role_and_one_connection() {
        let key = [7u8; MIN_KEY];
        let (daemon, agent) = ([1u8; NONCE], [2u8; NONCE]);
        let made = proof(&key, Role::Agent, &daemon, &agent)
            .unwrap()
            .finalize()
            .into_bytes();
        let passes = |key: &[u8], role, daemon: &[u8; NONCE], agent: &[u8; NONCE]| {
            proof(key, role, daemon, agent)
                .unwrap()
                .verify_slice(&made)
                .is_ok()
        };
        assert!(passes(&key, Role::Agent, &daemon, &agent));
        assert!(!passes(&[8u8; MIN_KEY], Role::Agent, &daemon, &agent));
        assert!(!passes(&key, Role::Daemon, &daemon, &agent));
        assert!(!passes(&key, Role::Agent, &agent, &daemon));
        assert!(!passes(&key, Role::Agent, &[3u8; NONCE], &agent));
    }

    /// A loopback connection's two ends.
    fn pair() -> (TcpStream, TcpStream) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let near = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        (near, listener.accept().unwrap().0)
    }

    /// An end gone without a word is found out within [`KEEPALIVE`], as the
    /// socket itself says it is set: the wait before the first probe and
    /// every probe after it, and the wait for what was sent to be
    /// acknowledged.
    #[test]
    fn an_end_gone_is_found_out_within_the_keepalive() {
        let (stream, _far) = pair();
        keepalive(&stream).unwrap();
        let socket = socket2::SockRef::from(&stream);
        assert!(socket.keepalive().unwrap());
        assert_eq!(
            socket.tcp_keepalive_time().unwrap()
                + socket.tcp_keepalive_interval().unwrap()
                    * socket.tcp_keepalive_retries().unwrap(),
            KEEPALIVE
        );
        #[cfg(target_os = "linux")]
        assert_eq!(socket.tcp_user_timeout().unwrap(), Some(KEEPALIVE));
        #[cfg(target_os = "macos")]
        {
            use std::os::fd::AsRawFd as _;
            let (mut seconds, mut length) = (0 as libc::c_int, size_of::<libc::c_int>() as _);
            // SAFETY: the option is read into the `c_int` it is given the
            // size of, on a socket the stream holds open.
            let got = unsafe {
                libc::getsockopt(
                    stream.as_raw_fd(),
                    libc::IPPROTO_TCP,
                    TCP_RXT_CONNDROPTIME,
                    (&raw mut seconds).cast(),
                    &raw mut length,
                )
            };
            assert_eq!(got, 0, "{}", std::io::Error::last_os_error());
            assert_eq!(u64::try_from(seconds).unwrap(), KEEPALIVE.as_secs());
        }
    }

    /// What is to be done within a time is not done later for arriving a
    /// byte at a time, each inside the socket's own timeout; the error says
    /// the time, and with no limit the bytes are waited for.
    #[test]
    fn a_limit_is_on_the_whole_and_not_on_each_byte() {
        let (near, mut far) = pair();
        let dripping = std::thread::spawn(move || {
            for byte in 0..20u8 {
                if far.write_all(&[byte]).is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let mut timed = Timed::new(&near);
        let mut some = [0; 4];
        timed.read_exact(&mut some).unwrap();
        assert_eq!(some, [0, 1, 2, 3]);

        timed.within(Duration::from_millis(300));
        let began = Instant::now();
        let why = timed.read_exact(&mut [0; 64]).unwrap_err();
        assert_eq!(why.kind(), std::io::ErrorKind::TimedOut);
        assert!(why.to_string().contains("300ms"), "{why}");
        assert!(
            began.elapsed() < Duration::from_millis(900),
            "{:?}",
            began.elapsed()
        );
        drop(near);
        dripping.join().unwrap();
    }

    /// Slices are written whole and in order, through writes that take part
    /// of one and writes that take several.
    #[test]
    fn slices_are_written_whole_and_in_order() {
        /// Takes at most so many bytes a write.
        struct Sips(Vec<u8>, usize);
        impl Write for Sips {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                let taken = buf.len().min(self.1);
                self.0.extend_from_slice(&buf[..taken]);
                Ok(taken)
            }
            fn write_vectored(&mut self, bufs: &[IoSlice<'_>]) -> std::io::Result<usize> {
                let mut left = self.1;
                for buf in bufs {
                    let taken = buf.len().min(left);
                    self.0.extend_from_slice(&buf[..taken]);
                    left -= taken;
                }
                Ok(self.1 - left)
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let parts: [&[u8]; 7] = [
            b"",
            b"a pic",
            b"",
            b"ture's rows",
            b", ",
            b"one after another",
            b"",
        ];
        for sip in [1, 3, 7, 100] {
            let mut slices: Vec<IoSlice<'_>> = parts.iter().map(|p| IoSlice::new(p)).collect();
            let mut to = Sips(Vec::new(), sip);
            write_all_vectored(&mut to, &mut slices).unwrap();
            assert_eq!(to.0, parts.concat(), "{sip} bytes a write");
        }
    }

    #[test]
    fn a_hello_of_another_version_or_another_protocol_is_refused() {
        let ours = hello(&[9; NONCE]);
        assert_eq!(read_hello(&mut &ours[..]).unwrap(), [9; NONCE]);
        let mut newer = ours;
        newer[4..6].copy_from_slice(&(VERSION + 1).to_be_bytes());
        let why = read_hello(&mut &newer[..]).unwrap_err().to_string();
        assert!(why.contains("the same wlshare"), "{why}");
        let mut other = ours;
        other[..4].copy_from_slice(b"RFB ");
        assert!(read_hello(&mut &other[..]).is_err());
    }
}
