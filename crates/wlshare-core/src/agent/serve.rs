//! The agent's end of the link ([`crate::agent::link`]): connections accepted, each
//! one stream, coded by the encoder its machine has. Experimental.
//!
//! Each connection has a thread of its own, the picture as the daemon last
//! sent it, and an encoder over it, which the agent's binary opens as the
//! daemon asks: H.264 on the hardware it found or by libx264, and HEVC at
//! 4:4:4 by a Mac's VideoToolbox, where the agent says it codes that
//! ([`Codes`]). A
//! connection that fails its handshake is closed without a word, and one
//! whose stream fails is told why and closed, which fails the daemon's
//! stream and its session. One the daemon closes having asked for no stream,
//! as it does where the agent codes none of the codec it wanted, is let go.
//!
//! An agent is for the one machine that delegates its encoding to it, over a
//! link with nothing else on it worth the name: the virtual machine beside it on
//! its host, or a wired machine on its LAN. So it is told where that daemon
//! is ([`Net`]), with no default, and a connection from anywhere else is
//! closed as it is accepted, before a thread or a byte. An agent whose
//! allowlist is wider than its daemon is one set up wrong, and what follows
//! is what such an agent still holds to, not what makes it right.
//!
//! An agent is one daemon's at a time: the daemon with a stream open, by
//! its address, and nobody else is let in until its last stream closes.
//!
//! What a connection from an allowed address gets before it proves the key
//! is little and counted apart: a thread, a socket, and the handshake's time
//! to prove it in, as a whole ([`HANDSHAKE_WITHIN`]). One that proves
//! another key, or none, is closed without a word, having got the agent's
//! hello and its proof and nothing of its encoder. Only a connection that
//! has proved the key is a stream, with a buffer for its picture, an
//! encoder, and a place among the streams ([`STREAMS`]).

use std::collections::VecDeque;
use std::io::ErrorKind::{ConnectionAborted, ConnectionReset};
use std::io::{BufReader, Read, Write};
use std::net::{IpAddr, Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use anyhow::Context as _;
use log::{info, warn};

use crate::agent::allow::Net;
use crate::agent::link;
use crate::agent::link::{
    CODED_HEAD, Codec, Codes, FRAME_WITHIN, Frame, HANDSHAKE_WITHIN, MARK, MAX_SIDE, Mac as _,
    NO_FRAME, OPENED, Request, Role, SEEN, Span, Timed, coded_head, failed, hello, keepalive,
    nonce, placed, proof, proved, read_hello, read_open_request, read_places,
};
use crate::agent::pack::Unpacker;
use crate::agent::shared::Places;
use crate::h264::{Backend, Format, Planes};

/// The most streams an agent codes at once for the daemon it has, each a
/// thread, a socket and an encoder on the GPU: a session's video is one
/// stream and its tiles' regions a few, so this is several sessions'. A
/// daemon that asks for one more is told there is none.
pub const STREAMS: usize = 32;

/// The most connections that have not yet proved the key, each a thread and
/// a socket, which is all that an allowed address can make an agent hold
/// without the key. They are no streams and take no stream's place, and one
/// more closes the oldest of them: a daemon's handshake is over in
/// milliseconds, so whatever has waited longest is the likeliest to be
/// nothing, and a port held open by a stranger still lets a daemon in. A
/// stranger that opens this many more inside a daemon's handshake closes
/// that too, and is at an address the allowlist was not to hold.
const UNPROVED: usize = 32;

/// How long the agent waits before it accepts again after an error that is
/// not one connection's: the machine's, out of descriptors or of memory,
/// which stands for a while and is not to be spun on or fill the log.
const ACCEPT_AGAIN: Duration = Duration::from_secs(1);

/// How long a stream waits for the places of streams the daemon has let go
/// and whose threads are ending, as its old one is when it opens a resized
/// one ([`crate::agent::shared::Places::take`]): such a thread is done once
/// it reads its connection's end, well inside this.
const ENDING: Duration = Duration::from_secs(1);

/// How much of a picture is read from the connection at a time.
const READ_AHEAD: usize = 256 * 1024;

/// How much is read at a time of a frame whose picture is in shared memory:
/// its header and its rectangles'.
const HEADS_AHEAD: usize = 8 * 1024;

/// What opens an encoder in a codec, coded as the daemon asks, over a coded
/// picture, of even sides for H.264, for one stream of the daemon it was made
/// for.
pub type Streams =
    dyn Fn(Codec, link::Coding, (usize, usize)) -> anyhow::Result<Box<dyn Backend>> + Send + Sync;

/// What makes a daemon its [`Streams`], when it becomes the agent's user:
/// whatever its streams share, which for the hardware is a VA display on the
/// device, opened once for the daemon and not for each stream, and closed
/// with its last.
pub type Open = dyn Fn() -> anyhow::Result<Arc<Streams>> + Send + Sync;

/// What an agent keeps to: so many streams, so many connections yet to
/// prove the key, and so long for one to prove it.
#[derive(Clone, Copy)]
struct Limits {
    streams: usize,
    unproved: usize,
    handshake: Duration,
}

/// The daemon an agent is coding for: where it is, what opens its streams,
/// and how many it has open.
struct User {
    address: IpAddr,
    streams: Arc<Streams>,
    coding: usize,
}

/// Who an agent lets in and what it holds for them, against its [`Limits`].
///
/// **From where it allows.** A connection from an address in none of the
/// agent's networks is closed as it is accepted, whoever has the agent or
/// nobody, and an agent with no network lets nobody in.
///
/// **One daemon at a time.** The daemon with a stream open is the agent's
/// user, known by its address, until its last stream closes. While it is, a
/// connection from any other address is closed as it is accepted, before a
/// thread or a handshake, so nobody elsewhere on the network comes between
/// the user and its streams, with the key or without; and its streams share
/// what was opened for it. An agent nobody is using lets any address it
/// allows try the key, and the first to prove it and ask for a stream is the
/// user.
struct Door {
    limits: Limits,
    allowed: Vec<Net>,
    /// The memory the agent shares with its daemon, a picture a stream.
    places: Option<Arc<Places>>,
    open: Arc<Open>,
    /// The codecs it codes beyond H.264, which it says after its proof.
    codes: Codes,
    /// The connections yet to prove the key, the oldest first, each by its
    /// number and a handle of its socket to close it by.
    unproved: Mutex<VecDeque<(u64, TcpStream)>>,
    user: Mutex<Option<User>>,
}

/// A connection's place among the unproved, given back when it is dropped:
/// the key proved, the handshake failed, or the thread never started.
struct Unproved {
    door: Arc<Door>,
    number: u64,
}

/// One of the user's streams, counted until it is dropped; the user's last
/// leaves the agent nobody's.
struct Coding(Arc<Door>);

impl Door {
    fn user(&self) -> MutexGuard<'_, Option<User>> {
        self.user.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether a daemon may connect from `address`: one of the agent's
    /// networks holds it.
    fn allows(&self, address: IpAddr) -> bool {
        self.allowed.iter().any(|net| net.contains(address))
    }

    /// The daemon elsewhere than `address` that the agent is coding for,
    /// where there is one: nothing from `address` is let in while it is.
    fn anothers(&self, address: IpAddr) -> Option<IpAddr> {
        self.user()
            .as_ref()
            .map(|user| user.address)
            .filter(|user| *user != address)
    }

    /// A place among the unproved for connection `number`, the oldest there
    /// closed for it where they are as many as may be.
    fn unproved(self: &Arc<Self>, number: u64, stream: &TcpStream) -> std::io::Result<Unproved> {
        let handle = stream.try_clone()?;
        let mut unproved = self.unproved.lock().unwrap_or_else(PoisonError::into_inner);
        if unproved.len() >= self.limits.unproved
            && let Some((_, oldest)) = unproved.pop_front()
        {
            warn!(
                "{}: closed with its handshake unfinished, for another's to begin",
                peer(&oldest)
            );
            // Under its thread, whose read ends with it.
            let _ = oldest.shutdown(Shutdown::Both);
        }
        unproved.push_back((number, handle));
        Ok(Unproved {
            door: self.clone(),
            number,
        })
    }

    /// A stream for the daemon at `address`, which has proved the key: one
    /// more of the user's, or the first of a daemon that becomes it, with
    /// what opens its streams. An error, for the daemon to be told, where
    /// the agent is another's or the user has as many as it may.
    fn coding(self: &Arc<Self>, address: IpAddr) -> anyhow::Result<(Coding, Arc<Streams>)> {
        let mut user = self.user();
        let streams = match &mut *user {
            Some(user) => {
                anyhow::ensure!(
                    user.address == address,
                    "the agent is coding for the daemon at {}, and for one daemon at a time",
                    user.address
                );
                anyhow::ensure!(
                    user.coding < self.limits.streams,
                    "the agent is coding {} streams, which is as many as it takes",
                    user.coding
                );
                user.coding += 1;
                user.streams.clone()
            }
            None => {
                let streams = (self.open)()?;
                info!("{address}: the agent is its daemon's");
                *user = Some(User {
                    address,
                    streams: streams.clone(),
                    coding: 1,
                });
                streams
            }
        };
        Ok((Coding(self.clone()), streams))
    }
}

impl Drop for Unproved {
    fn drop(&mut self) {
        self.door
            .unproved
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(number, _)| *number != self.number);
    }
}

impl Drop for Coding {
    fn drop(&mut self) {
        let mut user = self.0.user();
        let Some(theirs) = user.as_mut() else {
            return;
        };
        theirs.coding -= 1;
        if theirs.coding == 0 {
            info!(
                "{}: its last stream closed, and the agent is nobody's",
                theirs.address
            );
            *user = None;
        }
    }
}

/// What a daemon that shares memory with an agent sharing none is told to
/// do: on Linux, start the agent with the memory, or stop sharing it; on a
/// Mac, where the agent takes its pictures over the network alone, stop
/// sharing it.
const SHARE_IT: &str = if cfg!(target_os = "linux") {
    "start the agent with --shared-memory, or take shared_memory out of the daemon's \
     [enc_agent] table"
} else {
    "this agent takes its pictures over the network alone: take shared_memory out of the \
     daemon's [enc_agent] table"
};

/// Who a connection is from, for the log.
fn peer(stream: &TcpStream) -> String {
    stream
        .peer_addr()
        .map_or_else(|_| "a daemon".to_owned(), |a| a.to_string())
}

/// Accept connections on `listener` for as long as it stands, from the
/// addresses `allowed` holds and no others, each a stream for whoever holds
/// `key`, coded on a thread of its own by an encoder of what `open` makes
/// its daemon: one daemon's at a time, and [`STREAMS`] of its at once.
/// With `places`, memory shared with the daemon, each stream that the
/// daemon shares it for has its picture there while there is room.
pub fn serve(
    listener: TcpListener,
    key: Arc<[u8]>,
    allowed: Vec<Net>,
    places: Option<Arc<Places>>,
    open: Arc<Open>,
    codes: Codes,
) {
    accept(
        listener,
        key,
        allowed,
        places,
        open,
        codes,
        Limits {
            streams: STREAMS,
            unproved: UNPROVED,
            handshake: HANDSHAKE_WITHIN,
        },
    );
}

/// [`serve`], within `limits`.
#[allow(clippy::too_many_arguments)]
fn accept(
    listener: TcpListener,
    key: Arc<[u8]>,
    allowed: Vec<Net>,
    places: Option<Arc<Places>>,
    open: Arc<Open>,
    codes: Codes,
    limits: Limits,
) {
    let door = Arc::new(Door {
        limits,
        allowed,
        places,
        open,
        codes,
        unproved: Mutex::default(),
        user: Mutex::default(),
    });
    for (number, stream) in listener.incoming().enumerate() {
        let stream = match stream {
            Ok(stream) => stream,
            Err(e) => {
                warn!("accepting a connection: {e}");
                // A connection gone before it was accepted is its own
                // error, and the next is there to take.
                if !matches!(e.kind(), ConnectionAborted | ConnectionReset) {
                    std::thread::sleep(ACCEPT_AGAIN);
                }
                continue;
            }
        };
        // From nowhere that can be told is from nobody that can be let in.
        let Ok(from) = stream.peer_addr() else {
            continue;
        };
        let (peer, address) = (from.to_string(), from.ip().to_canonical());
        if !door.allows(address) {
            warn!("{peer}: closed unanswered, being from nowhere this agent allows");
            continue;
        }
        if let Some(user) = door.anothers(address) {
            warn!("{peer}: closed unanswered, the agent being the daemon at {user}'s");
            continue;
        }
        // Its place before its thread, so that the threads are as many as
        // the places and those just closed.
        let unproved = match door.unproved(number as u64, &stream) {
            Ok(unproved) => unproved,
            Err(e) => {
                warn!("{peer}: no handle of its socket: {e}");
                continue;
            }
        };
        let key = key.clone();
        let spawned = std::thread::Builder::new()
            .name("enc-agent".to_owned())
            .spawn(
                move || match connection(&stream, &key, &peer, address, unproved) {
                    Ok(Some(served)) => info!("{peer}: its stream ended after {served}"),
                    Ok(None) => info!("{peer}: closed having asked for no stream"),
                    Err(e) => warn!("{peer}: {e:#}"),
                },
            );
        if let Err(e) = spawned {
            warn!("no thread for a connection: {e}");
        }
    }
}

/// What a stream came to, for the log: the frames coded, the bytes of
/// picture they were sent as over the connection (none in shared memory)
/// and the bytes those crossed as, packed or copied, the bytes of stream they were
/// coded into, and how long the encoder took over them.
#[derive(Default)]
struct Served {
    frames: u64,
    pictures: u64,
    /// What the bytes of picture crossed as, packed or copied.
    crossed: u64,
    stream: u64,
    coding: Duration,
}

impl std::fmt::Display for Served {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let frames = self.frames.max(1) as f64;
        write!(
            f,
            "{} frames: {:.1} MB of pictures in",
            self.frames,
            self.pictures as f64 / 1e6
        )?;
        if self.pictures > 0 {
            write!(f, ", sent as {:.1} MB,", self.crossed as f64 / 1e6)?;
        }
        write!(
            f,
            " and {:.1} MB of stream out, {:.1} ms a frame in the encoder",
            self.stream as f64 / 1e6,
            self.coding.as_secs_f64() * 1e3 / frames
        )
    }
}

/// One connection: the handshake, the stream it asks for, and its frames
/// until the daemon closes it. What the stream came to, or `None` for a
/// daemon that asked for none.
fn connection(
    stream: &TcpStream,
    key: &[u8],
    peer: &str,
    address: IpAddr,
    unproved: Unproved,
) -> anyhow::Result<Option<Served>> {
    let door = unproved.door.clone();
    stream.set_nodelay(true)?;
    stream.set_write_timeout(Some(FRAME_WITHIN))?;
    keepalive(stream)?;
    // The key is proved within the handshake's time as a whole, and until
    // it is the connection has no buffer to read a picture into.
    let mut from = Timed::new(stream);
    from.within(door.limits.handshake);
    let mut to = stream;

    let ours = nonce();
    to.write_all(&hello(&ours)).context("sending the hello")?;
    let theirs = read_hello(&mut from)?;
    to.write_all(&proved(
        &proof(key, Role::Agent, &theirs, &ours)?
            .finalize()
            .into_bytes()
            .into(),
        door.codes,
    ))
    .context("sending the proof of the key")?;
    let Some((
        its,
        Request {
            codec,
            coding: asked,
            size: (width, height),
            shared,
        },
    )) = read_open_request(&mut from)?
    else {
        return Ok(None);
    };
    let format = codec.format();
    proof(key, Role::Daemon, &theirs, &ours)?
        .verify_slice(&its)
        .map_err(|_| anyhow::anyhow!("its key is not this agent's"))?;

    // A daemon's: its place among the unproved is another's to take, and it
    // is the agent's user, or one more stream of the user's, or told why
    // not. The encoder before the planes, so a picture no encoder takes is
    // refused before it is made room for; and the stream counted for as
    // long as its encoder is.
    drop(unproved);
    let made = (|| {
        anyhow::ensure!(
            door.codes.codes(codec),
            "this agent codes no {codec}, as it said"
        );
        let even = format == Format::I444 || (width % 2 == 0 && height % 2 == 0);
        anyhow::ensure!(
            width > 0 && height > 0 && even && width <= MAX_SIDE && height <= MAX_SIDE,
            "a {width}x{height} picture is not one an agent codes in {codec}"
        );
        let places = match (shared, &door.places) {
            (0, _) => None,
            (_, None) => anyhow::bail!(
                "the daemon shares memory with this agent and the agent none with it: {}",
                SHARE_IT
            ),
            (shared, Some(places)) => {
                let ours = places.region().len();
                anyhow::ensure!(
                    shared == ours as u64,
                    "the daemon shares {shared} bytes of memory and this agent {ours}: \
                     the two are not the same memory"
                );
                Some(places)
            }
        };
        let (coding, streams) = door.coding(address)?;
        let backend = streams(codec, asked, (width, height))?;
        Ok((coding, backend, places))
    })();
    let (_coding, mut backend, places) = match made {
        Ok(opened) => opened,
        Err(e) => {
            to.write_all(&failed(&format!("{e:#}")))?;
            return Err(e.context(format!("opening a {width}x{height} stream in {codec}")));
        }
    };
    to.write_all(&OPENED)?;
    // Where the daemon shares memory, a place clear of the daemon's own,
    // which its streams may still be writing, or the stream refused where
    // there is none: a stream's pictures are in the memory the two share,
    // never over the connection in its place. The daemon's places are read
    // once its key is proved, as many as the agent's own memory has pages.
    let place = match places {
        None => None,
        Some(places) => {
            let theirs = read_places(&mut from, places.region().len() as u64)?;
            let Some(place) = places.take(format, (width, height), &theirs, ENDING) else {
                let why = format!(
                    "no room for a {width}x{height} picture in the {} of shared memory, \
                     the other streams' pictures holding the rest: give the memory more room",
                    places.region().size()
                );
                to.write_all(&failed(&why))?;
                anyhow::bail!(why);
            };
            to.write_all(&placed(place.at()))?;
            Some(place)
        }
    };
    let (mut planes, shares) = match place {
        Some(place) => {
            // The daemon's mark, where the picture starts: the two ends map
            // the same memory, or are told they do not.
            let mut mark = [0; MARK];
            from.read_exact(&mut mark).context("reading its mark")?;
            if !place.holds(&mark) {
                let why = "the daemon's mark is not where its picture is in this agent's \
                           shared memory: the two ends map other memory";
                to.write_all(&failed(why))?;
                anyhow::bail!(why);
            }
            to.write_all(&SEEN)?;
            info!(
                "{peer}: a {width}x{height} stream in {codec}, its picture in shared memory at {}",
                place.at()
            );
            (place.planes(), true)
        }
        None => {
            info!("{peer}: a {width}x{height} stream in {codec}");
            (Planes::new(format, width as u16, height as u16), false)
        }
    };

    // In shared memory only the headers cross the connection.
    let mut from = BufReader::with_capacity(if shares { HEADS_AHEAD } else { READ_AHEAD }, from);
    let mut served = Served::default();
    let mut unpacker = Unpacker::default();
    let mut reply = Vec::new();
    loop {
        // Between frames the daemon is owed nothing and may say nothing for
        // as long as its desktop stands still; a frame begun is read whole
        // within its time.
        from.get_mut().at_leisure();
        let mut tag = [0];
        match from.read(&mut tag) {
            Ok(0) => return Ok(Some(served)),
            Ok(_) => {}
            Err(e) => return Err(e).context("waiting for a frame"),
        }
        from.get_mut().within(FRAME_WITHIN);
        reply.clear();
        // The answer's head, its length to come once the frame is coded
        // after it.
        reply.extend_from_slice(&coded_head(0));
        let coded: anyhow::Result<bool> = (|| {
            let frame = Frame::read(tag[0], &mut from, codec)?;
            for _ in 0..frame.spans {
                let span = Span::read(&mut from, (width, height), format)?;
                // In shared memory the rows are where the daemon wrote them.
                if !shares {
                    let read = unpacker.read_rows(&span, &mut from, &mut planes)?;
                    let samples: usize =
                        span.plane_rows(format).iter().map(|rows| rows.len()).sum();
                    served.pictures += (samples * span.w) as u64;
                    served.crossed += read as u64;
                }
                planes.touch((span.x, span.y), (span.x + span.w, span.y + span.h));
            }
            planes.refine = frame.refine;
            let began = std::time::Instant::now();
            let made = backend.frame(&mut planes, frame.keyframe, frame.quantizer, &mut reply)?;
            served.coding += began.elapsed();
            if made {
                planes.coded_frame();
            }
            Ok(made)
        })();
        match coded {
            Ok(true) => {
                let length = (reply.len() - CODED_HEAD) as u32;
                reply[..CODED_HEAD].copy_from_slice(&coded_head(length));
                to.write_all(&reply).context("sending a frame")?;
                served.frames += 1;
                served.stream += u64::from(length);
            }
            Ok(false) => to.write_all(&NO_FRAME).context("answering a frame")?,
            Err(e) => {
                // Told why, if it is still there to be told.
                let _ = to.write_all(&failed(&format!("{e:#}")));
                return Err(e.context(format!(
                    "frame {} of a {width}x{height} stream in {codec}",
                    served.frames
                )));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::client::{Agent, Stream};
    use crate::agent::link::{FAILED, FRAME, MARK, MIN_KEY, OK, PROOF, SEEN};
    use crate::agent::shared::tests::Scratch;
    use crate::agent::shared::{Region, picture_bytes};
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// The key the tests' agents and their daemons share.
    const KEY: [u8; MIN_KEY] = [0x5a; MIN_KEY];

    /// Where the tests' daemons are: every address of loopback's.
    fn loopback() -> Vec<Net> {
        vec!["127.0.0.0/8".parse().unwrap()]
    }

    /// What [`Echo`] makes of a picture: the coded picture's rows, luma and
    /// then chroma, and what it was asked of them.
    fn echo(planes: &Planes, keyframe: bool, qp: u8, out: &mut Vec<u8>) {
        let (w, h) = planes.coded;
        let whole = Span { x: 0, y: 0, w, h };
        for (plane, rows) in planes
            .split()
            .into_iter()
            .zip(whole.plane_rows(planes.format))
        {
            for row in rows {
                out.extend_from_slice(&plane[row * planes.stride..][..w]);
            }
        }
        out.extend_from_slice(&[u8::from(keyframe), u8::from(planes.refine), qp]);
    }

    /// An encoder whose frame is its picture, so that what an agent holds of
    /// one can be read; and one that fails every frame.
    struct Echo;
    struct Broken;

    impl Backend for Echo {
        fn frame(
            &mut self,
            planes: &mut Planes,
            keyframe: bool,
            qp: u8,
            out: &mut Vec<u8>,
        ) -> anyhow::Result<bool> {
            echo(planes, keyframe, qp, out);
            Ok(true)
        }
    }

    impl Backend for Broken {
        fn frame(
            &mut self,
            _: &mut Planes,
            _: bool,
            _: u8,
            _: &mut Vec<u8>,
        ) -> anyhow::Result<bool> {
            anyhow::bail!("the encoder is unplugged")
        }
    }

    /// An agent on loopback for as long as the tests run, and where it
    /// listens: [`Echo`] for every picture but one 32 across, which gets
    /// [`Broken`], and one 48 across, which no encoder opens for.
    fn agent() -> String {
        agent_sharing(None)
    }

    /// [`agent`], sharing the memory `places` are in.
    fn agent_sharing(places: Option<Arc<Places>>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            serve(
                listener,
                KEY.into(),
                loopback(),
                places,
                Arc::new(|| {
                    Ok(Arc::new(|_, _, (width, _): (usize, usize)| match width {
                        32 => Ok(Box::new(Broken) as Box<dyn Backend>),
                        48 => anyhow::bail!("no encoder takes a picture 48 across"),
                        _ => Ok(Box::new(Echo) as Box<dyn Backend>),
                    }) as Arc<Streams>)
                }),
                Codes { hevc: true },
            )
        });
        address
    }

    /// The agent's copy of a picture is the daemon's, sample for sample,
    /// through frames that change it here and there, frames that change
    /// nothing, and what each is asked: a keyframe, a refinement, a
    /// quantizer. A picture of odd sides, coded a pixel larger, its rows
    /// sent one by one; one as wide as its planes' stride, whose whole
    /// rows are sent as one run of each plane; and a screen's, whose first
    /// picture is sent zero-copy where the account may pin it, and copied
    /// from then on, loopback having copied it ([`crate::agent::zerocopy`]).
    /// Its rows cross packed. And each again in memory the two ends share,
    /// the stream's planes being its picture there; and each in HEVC at
    /// 4:4:4, its picture three planes coded at the desktop's own size and
    /// its rectangles of any numbers.
    #[test]
    fn the_agents_picture_is_the_daemons() {
        for codec in [Codec::H264, Codec::Hevc] {
            for shared in [false, true] {
                the_agents_picture_is_the_daemons_at(codec, 149, 89, shared);
                let across = Planes::new(codec.format(), 128, 70);
                assert_eq!(across.stride, across.coded.0);
                the_agents_picture_is_the_daemons_at(codec, 128, 70, shared);
                the_agents_picture_is_the_daemons_at(codec, 1920, 1080, shared);
            }
        }
    }

    /// The two ends of memory shared in a file of `bytes`, each its own
    /// mapping of it, as each machine has: the daemon's region and the
    /// agent's places.
    fn shared(name: &str, bytes: usize) -> (Scratch, Arc<Region>, Arc<Places>) {
        let file = Scratch::new(name, bytes as u64);
        let daemon = Region::open(&file.0).unwrap();
        let agent = Places::new(Region::open(&file.0).unwrap());
        (file, daemon, agent)
    }

    fn the_agents_picture_is_the_daemons_at(codec: Codec, width: u16, height: u16, sharing: bool) {
        let format = codec.format();
        let size = Planes::coded_size(format, width, height);
        let (_file, agent) = if sharing {
            let (file, region, places) = shared("picture", picture_bytes(format, size));
            let agent = Agent::new(agent_sharing(Some(places)), KEY.to_vec()).sharing(region);
            (Some(file), agent)
        } else {
            (None, Agent::new(agent(), KEY.to_vec()))
        };
        let mut stream = Stream::open(&agent, codec, size).unwrap();
        assert_eq!(stream.shares(), sharing);
        let mut planes = stream.planes(width, height);
        assert_eq!(planes.format, format);
        let (w, h) = planes.coded;
        // A rectangle's numbers are even at 4:2:0 and any at 4:4:4.
        let step = match format {
            Format::Nv12 => 2,
            Format::I444 => 1,
        };
        let mut state = 0x2545_F491u32;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as usize
        };
        for sample in planes.y.iter_mut().chain(&mut planes.uv) {
            *sample = next() as u8;
        }
        for n in 0..60 {
            // Nothing every fourth frame, and up to three rectangles the
            // rest, one in five of them the picture's whole width.
            for _ in 0..(n % 4) {
                let (x, y) = (next() % (w / step) * step, next() % (h / step) * step);
                let (rw, rh) = (step + next() % 30 * step, step + next() % 20 * step);
                let (x, rw) = if next() % 5 == 0 { (0, w) } else { (x, rw) };
                let (right, bottom) = ((x + rw).min(w), (y + rh).min(h));
                // Noise, a ramp or one colour: what packs to more than it
                // is, to less, and to next to nothing.
                let kind = next() % 3;
                let mut sample_at = |at: usize| match kind {
                    0 => next() as u8,
                    1 => (at * 3) as u8,
                    _ => 90,
                };
                let span = Span {
                    x,
                    y,
                    w: right - x,
                    h: bottom - y,
                };
                let stride = planes.stride;
                for (plane, rows) in planes.split_mut().into_iter().zip(span.plane_rows(format)) {
                    for row in rows {
                        for (at, sample) in plane[row * stride + x..][..right - x]
                            .iter_mut()
                            .enumerate()
                        {
                            *sample = sample_at(at + row);
                        }
                    }
                }
                planes.touch((x, y), (right, bottom));
            }
            planes.refine = n % 7 == 3;
            let (keyframe, qp) = (n % 11 == 5, (16 + n % 30) as u8);
            let (mut got, mut expected) = (Vec::new(), Vec::new());
            assert!(stream.frame(&mut planes, keyframe, qp, &mut got).unwrap());
            echo(&planes, keyframe, qp, &mut expected);
            assert!(got == expected, "frame {n}: the agent's picture is another");
            // Only a picture large enough goes zero-copy, and only it is
            // copied by loopback all the same; where its calls may be
            // refused, they may be copied from the first. On a Mac nothing
            // goes zero-copy.
            if sharing {
            } else if cfg!(target_os = "macos") {
                assert!(!stream.zero_copy(), "frame {n}");
            } else if w * h < 1 << 20 {
                assert!(stream.zero_copy(), "frame {n}");
            } else if crate::agent::zerocopy::unlimited() {
                assert!(!stream.zero_copy(), "frame {n}");
            }
            planes.coded_frame();
        }
    }

    /// A frame the agent never reads fails in its time, and the planes it
    /// was sent from are the caller's again at once, as they were, and
    /// where they are: it is the stream's buffer of packed rows the kernel
    /// holds pages of, which is kept until it lets go, as it does here only
    /// once the agent's end goes.
    #[test]
    fn a_frame_never_read_fails_in_its_time_and_keeps_its_planes() {
        let listener =
            socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None).unwrap();
        listener.set_recv_buffer_size(64 << 10).unwrap();
        listener
            .bind(
                &"127.0.0.1:0"
                    .parse::<std::net::SocketAddr>()
                    .unwrap()
                    .into(),
            )
            .unwrap();
        listener.listen(1).unwrap();
        let listener: TcpListener = listener.into();
        let address = listener.local_addr().unwrap();
        let (over, ended) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || {
            let (link, _) = listener.accept().unwrap();
            let (mut to, mut from) = (&link, &link);
            let ours = nonce();
            to.write_all(&hello(&ours)).unwrap();
            let theirs = read_hello(&mut from).unwrap();
            let proof = proof(&KEY, Role::Agent, &theirs, &ours).unwrap();
            to.write_all(&proved(
                &proof.finalize().into_bytes().into(),
                Codes::default(),
            ))
            .unwrap();
            read_open_request(&mut from).unwrap();
            to.write_all(&OPENED).unwrap();
            // Nothing more is read until the test says, and then the
            // connection goes with what it never read.
            let _ = ended.recv();
        });
        let agent = Agent::new(address.to_string(), KEY.to_vec());
        let mut planes = Planes::new(Format::Nv12, 1920, 1080);
        // Samples no neighbour predicts, so that packed they are megabytes
        // too, which no socket's buffers take whole.
        for (n, sample) in planes.y.iter_mut().chain(&mut planes.uv).enumerate() {
            *sample = (n.wrapping_mul(0x9E37_79B9) >> 13) as u8;
        }
        let before = (planes.y.clone(), planes.uv.clone());
        let at = planes.y.as_ptr();
        let mut stream = Stream::open(&agent, Codec::H264, planes.coded).unwrap();
        stream.frames_within(Duration::from_millis(300));
        let (freed, was_freed) = std::sync::mpsc::channel();
        stream.hold_cleanup(freed);
        // The frame on a thread of its own, so that one that waits on its
        // pages fails the test rather than hanging it.
        let (returned, has_returned) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let why = stream.frame(&mut planes, true, 28, &mut Vec::new()).err();
            returned.send((why, planes, stream)).unwrap();
        });
        let (why, planes, _stream) = has_returned
            .recv_timeout(Duration::from_secs(2))
            .expect("the frame waited for the kernel to let go of its pages");
        let why = format!("{:#}", why.expect("a frame never read is no frame"));
        assert!(why.contains("not done within"), "{why}");
        assert!(
            planes.y == before.0 && planes.uv == before.1,
            "the planes are not as they were"
        );
        assert_eq!(
            planes.y.as_ptr(),
            at,
            "the planes were handed over, and were never sent"
        );
        // The packed rows kept for the kernel, where the frame went
        // zero-copy.
        if crate::agent::zerocopy::unlimited() {
            // Kept for as long as the kernel holds them, past the frame.
            assert!(was_freed.recv_timeout(Duration::from_millis(200)).is_err());
            drop(over);
            was_freed
                .recv_timeout(Duration::from_secs(2))
                .expect("the buffers were never freed");
        }
    }

    /// A frame in shared memory the agent never answers fails in its time,
    /// and leaves the daemon planes of its own, black, so that what it
    /// converts after is not written where the agent may still read, or
    /// where it may have placed another stream; and planes not the stream's
    /// picture are refused.
    #[test]
    fn a_failed_frame_in_shared_memory_leaves_the_picture() {
        let size = (64, 32);
        let (file, region, _) = shared("failed", picture_bytes(Format::Nv12, size));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (over, ended) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || {
            let (link, _) = listener.accept().unwrap();
            let (mut to, mut from) = (&link, &link);
            let ours = nonce();
            to.write_all(&hello(&ours)).unwrap();
            let theirs = read_hello(&mut from).unwrap();
            let proof = proof(&KEY, Role::Agent, &theirs, &ours).unwrap();
            to.write_all(&proved(
                &proof.finalize().into_bytes().into(),
                Codes::default(),
            ))
            .unwrap();
            let (_, Request { shared, .. }) = read_open_request(&mut from).unwrap().unwrap();
            to.write_all(&OPENED).unwrap();
            read_places(&mut from, shared).unwrap();
            to.write_all(&placed(0)).unwrap();
            from.read_exact(&mut [0; MARK]).unwrap();
            to.write_all(&SEEN).unwrap();
            let _ = ended.recv();
        });
        let agent = Agent::new(address.to_string(), KEY.to_vec()).sharing(region);
        let mut stream = Stream::open(&agent, Codec::H264, size).unwrap();
        assert!(stream.shares());
        let why = format!(
            "{:#}",
            stream
                .frame(
                    &mut Planes::new(Format::Nv12, 64, 32),
                    true,
                    28,
                    &mut Vec::new()
                )
                .err()
                .unwrap()
        );
        assert!(why.contains("not its picture"), "{why}");
        let mut planes = stream.planes(64, 32);
        planes.y.fill(200);
        stream.frames_within(Duration::from_millis(300));
        let why = format!(
            "{:#}",
            stream
                .frame(&mut planes, true, 28, &mut Vec::new())
                .err()
                .unwrap()
        );
        assert!(why.contains("not done within"), "{why}");
        let there = std::fs::read(&file.0).unwrap();
        assert!(planes.y.iter().all(|s| *s == 16) && planes.uv.iter().all(|s| *s == 128));
        planes.y.fill(7);
        planes.uv.fill(7);
        assert_eq!(
            std::fs::read(&file.0).unwrap(),
            there,
            "written to the picture"
        );
        assert!(there.contains(&200), "the picture was not the planes");
        drop(over);
    }

    /// A place a stream of the daemon's still converts into is given no
    /// other stream, though the agent let it go: here the agent restarted,
    /// every place free to the new one, and the daemon named its own.
    #[test]
    fn a_place_the_daemon_still_holds_is_given_no_other_stream() {
        let size = (64, 64);
        let (file, region, places) = shared("restarted", picture_bytes(Format::Nv12, size) * 2);
        let before = Agent::new(agent_sharing(Some(places)), KEY.to_vec()).sharing(region.clone());
        let mut old = Stream::open(&before, Codec::H264, size).unwrap();
        let mut old_planes = old.planes(64, 64);
        let again = Places::new(Region::open(&file.0).unwrap());
        let after = Agent::new(agent_sharing(Some(again)), KEY.to_vec()).sharing(region.clone());
        let mut new = Stream::open(&after, Codec::H264, size).unwrap();
        assert!(new.shares());
        let held = region.held();
        assert_eq!(held.len(), 2, "{held:?}");
        assert!(
            held[0].end <= held[1].start || held[1].end <= held[0].start,
            "{held:?}"
        );
        let new_planes = new.planes(64, 64);
        old_planes.y.fill(9);
        assert!(
            new_planes.y.iter().all(|sample| *sample == 16),
            "the old stream wrote into the new one's picture"
        );
        // No room for a third while the two are held, and room once the old
        // stream and its planes go.
        assert!(Stream::open(&after, Codec::H264, size).is_err());
        drop((old_planes, old));
        assert_eq!(region.held().len(), 1);
        assert!(Stream::open(&after, Codec::H264, size).unwrap().shares());
    }

    /// The daemon's streams are placed one at a time and not opened one at
    /// a time: an encoder slow to open holds up no other stream's handshake,
    /// two of them each taking most of the time a handshake has.
    #[test]
    fn a_slow_encoder_holds_up_no_other_streams_placing() {
        let size = (64, 64);
        let (_file, region, places) = shared("slow", picture_bytes(Format::Nv12, size) * 2);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let slow: Arc<Open> = Arc::new(|| {
            Ok(Arc::new(|_, _, _| {
                std::thread::sleep(HANDSHAKE_WITHIN * 3 / 5);
                Ok(Box::new(Echo) as Box<dyn Backend>)
            }) as Arc<Streams>)
        });
        std::thread::spawn(move || {
            serve(
                listener,
                KEY.into(),
                loopback(),
                Some(places),
                slow,
                Codes::default(),
            )
        });
        let agent = Agent::new(address, KEY.to_vec()).sharing(region.clone());
        let opening: Vec<_> = (0..2)
            .map(|_| {
                let agent = agent.clone();
                std::thread::spawn(move || Stream::open(&agent, Codec::H264, size))
            })
            .collect();
        for stream in opening {
            let stream = stream.join().unwrap().unwrap();
            assert!(stream.shares());
        }
    }

    /// A daemon whose key is not the agent's is told so before it sends a
    /// picture, the agent serving on; and one whose agent is not there is
    /// told where it looked.
    #[test]
    fn an_agent_of_another_key_or_none_fails_the_stream() {
        let address = agent();
        let stranger = Agent::new(address.clone(), vec![0x3c; MIN_KEY]);
        let why = format!(
            "{:#}",
            Stream::open(&stranger, Codec::H264, (64, 64))
                .err()
                .unwrap()
        );
        assert!(why.contains(&address) && why.contains("key"), "{why}");
        Stream::open(&Agent::new(address, KEY.to_vec()), Codec::H264, (64, 64)).unwrap();

        // A port nobody listens on, held for as long as the test looks: one
        // bound and let go could be another test's agent's by then.
        let held =
            socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None).unwrap();
        held.bind(&std::net::SocketAddr::from(([127, 0, 0, 1], 0)).into())
            .unwrap();
        let gone = held.local_addr().unwrap().as_socket().unwrap().to_string();
        let nobody = Agent::new(gone.clone(), KEY.to_vec());
        let why = format!(
            "{:#}",
            Stream::open(&nobody, Codec::H264, (64, 64)).err().unwrap()
        );
        assert!(why.contains(&gone), "{why}");
    }

    /// A daemon looks its agent's name up again after a stream that could
    /// not be opened where the name was last found, and not before: an
    /// agent that has moved fails one stream and has the next.
    #[test]
    fn an_agent_that_moved_is_looked_up_again() {
        use std::net::SocketAddr;
        // Where the agent was: nobody listening, for as long as the test
        // looks.
        let held =
            socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None).unwrap();
        held.bind(&SocketAddr::from(([127, 0, 0, 1], 0)).into())
            .unwrap();
        let was = held.local_addr().unwrap().as_socket().unwrap();
        let moved = Agent::last_found_at(agent(), was, KEY.to_vec());
        let why = format!(
            "{:#}",
            Stream::open(&moved, Codec::H264, (64, 64)).err().unwrap()
        );
        assert!(why.contains("connecting"), "{why}");
        Stream::open(&moved, Codec::H264, (64, 64)).unwrap();
    }

    /// An encoder that will not open, or fails a frame, fails the daemon's
    /// stream in the encoder's own words.
    #[test]
    fn the_agents_encoder_failing_fails_the_stream_with_its_reason() {
        let agent = Agent::new(agent(), KEY.to_vec());
        let why = format!(
            "{:#}",
            Stream::open(&agent, Codec::H264, (48, 32)).err().unwrap()
        );
        assert!(
            why.contains("no encoder takes a picture 48 across"),
            "{why}"
        );

        let mut stream = Stream::open(&agent, Codec::H264, (32, 32)).unwrap();
        let mut out = vec![1, 2, 3];
        let why = stream
            .frame(&mut Planes::new(Format::Nv12, 32, 32), false, 28, &mut out)
            .unwrap_err();
        assert!(
            format!("{why:#}").contains("the encoder is unplugged"),
            "{why:#}"
        );
        assert_eq!(out, [1, 2, 3], "nothing of a failed frame is kept");
        // And no frame is sent on the stream after it.
        let why = stream
            .frame(&mut Planes::new(Format::Nv12, 32, 32), false, 28, &mut out)
            .unwrap_err();
        assert!(
            format!("{why:#}").contains("failed a frame before"),
            "{why:#}"
        );
    }

    /// What makes a daemon its streams in these tests, coding by [`Echo`],
    /// and how many daemons it has made them for.
    fn echoes() -> (Arc<Open>, Arc<AtomicUsize>) {
        let made = Arc::new(AtomicUsize::new(0));
        let open: Arc<Open> = Arc::new({
            let made = made.clone();
            move || {
                made.fetch_add(1, Ordering::SeqCst);
                Ok(Arc::new(|_, _, _| Ok(Box::new(Echo) as Box<dyn Backend>)) as Arc<Streams>)
            }
        });
        (open, made)
    }

    /// An agent within `limits`, coding by [`Echo`], and where it listens.
    fn agent_within(limits: Limits) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            accept(
                listener,
                KEY.into(),
                loopback(),
                None,
                echoes().0,
                Codes::default(),
                limits,
            )
        });
        address
    }

    /// A stream of `agent`'s once the agent lets its daemon have one: what
    /// closed before it is the agent's thread's to notice, in its own time.
    fn in_time(agent: &Agent) -> Stream {
        let began = std::time::Instant::now();
        loop {
            match Stream::open(agent, Codec::H264, (64, 64)) {
                Ok(stream) => return stream,
                Err(e) => assert!(began.elapsed() < Duration::from_secs(10), "{e:#}"),
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// A connection to the agent on loopback's `port`, made from loopback's
    /// address `host`: a daemon at 127.0.0.1 and another at 127.0.0.2.
    fn from_host(host: u8, port: u16) -> TcpStream {
        use std::net::SocketAddr;
        let socket =
            socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None).unwrap();
        socket
            .bind(&SocketAddr::from(([127, 0, 0, host], 0)).into())
            .unwrap();
        socket
            .connect(&SocketAddr::from(([127, 0, 0, 1], port)).into())
            .unwrap();
        socket.into()
    }

    /// A daemon's handshake on `link`, by hand, asking for a stream over a
    /// `width`×`height` picture: the agent's status, or the error of a
    /// connection the agent closed on it.
    fn by_hand(link: &TcpStream, width: u16, height: u16) -> std::io::Result<u8> {
        by_hand_in(link, 0, width, height)
    }

    /// [`by_hand`], asking for the codec `codec` names.
    fn by_hand_in(mut link: &TcpStream, codec: u8, width: u16, height: u16) -> std::io::Result<u8> {
        let ours = nonce();
        link.write_all(&hello(&ours))?;
        let theirs = read_hello(&mut link).map_err(std::io::Error::other)?;
        // Its proof, and a byte of the codecs it codes beyond H.264.
        let mut proved = [0; PROOF + 1];
        link.read_exact(&mut proved)?;
        proof(&KEY, Role::Agent, &ours, &theirs)
            .unwrap()
            .verify_slice(&proved[..PROOF])
            .expect("the agent's proof");
        assert_eq!(proved[PROOF] & !link::CODES_HEVC, 0, "codes of no codec");
        link.write_all(
            &proof(&KEY, Role::Daemon, &ours, &theirs)
                .unwrap()
                .finalize()
                .into_bytes(),
        )?;
        // The hardware preferred, no memory shared, and so nothing more
        // after the status.
        link.write_all(
            &[
                &[codec, link::HARDWARE][..],
                &width.to_be_bytes(),
                &height.to_be_bytes(),
                &[0; 8],
            ]
            .concat(),
        )?;
        let mut status = [0];
        link.read_exact(&mut status)?;
        Ok(status[0])
    }

    /// An agent is one daemon's at a time. With a stream of one open, a
    /// connection from another address is closed unanswered, whoever it is
    /// and whatever key it has; the daemon's own further streams are opened
    /// by what was made for its first. Its last stream closed, the agent is
    /// the next daemon's, and the first is the one kept out.
    #[test]
    #[cfg_attr(
        target_os = "macos",
        ignore = "a second daemon's address is loopback's 127.0.0.2, which a Mac has not"
    )]
    fn an_agent_is_one_daemons_at_a_time() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (open, made) = echoes();
        let limits = Limits {
            streams: 8,
            unproved: 8,
            handshake: HANDSHAKE_WITHIN,
        };
        std::thread::spawn(move || {
            accept(
                listener,
                KEY.into(),
                loopback(),
                None,
                open,
                Codes::default(),
                limits,
            )
        });
        let one = Agent::new(format!("127.0.0.1:{port}"), KEY.to_vec());

        let streams = [in_time(&one), in_time(&one), in_time(&one)];
        assert_eq!(made.load(Ordering::SeqCst), 1, "made once for the daemon");
        for _ in 0..3 {
            let (said, took) = until_closed(&from_host(2, port));
            assert!(said.is_empty(), "not so much as a hello");
            assert!(took < Duration::from_secs(2), "{took:?}");
        }

        drop(streams);
        // The agent is nobody's once its threads have read the closes, and
        // then the daemon elsewhere is let in and is its user.
        let began = std::time::Instant::now();
        let _theirs = loop {
            let link = from_host(2, port);
            if let Ok(status) = by_hand(&link, 64, 64) {
                assert_eq!(status, OK);
                break link;
            }
            assert!(began.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(made.load(Ordering::SeqCst), 2, "and once for the next");
        assert!(Stream::open(&one, Codec::H264, (64, 64)).is_err());
    }

    /// An agent lets a daemon in from where it allows and from nowhere
    /// else: a connection from another address is closed unanswered, with
    /// nobody using the agent and with the key in hand, and takes no
    /// handshake's place; and the daemon where the agent allows has its
    /// streams.
    #[test]
    #[cfg_attr(
        target_os = "macos",
        ignore = "a second daemon's address is loopback's 127.0.0.2, which a Mac has not"
    )]
    fn an_agent_lets_in_whom_it_allows_and_nobody_else() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (open, made) = echoes();
        let limits = Limits {
            streams: 8,
            unproved: 2,
            handshake: Duration::from_secs(60),
        };
        let allowed = vec![
            "127.0.0.2/32".parse().unwrap(),
            "127.0.3.0/24".parse().unwrap(),
        ];
        std::thread::spawn(move || {
            accept(
                listener,
                KEY.into(),
                allowed,
                None,
                open,
                Codes::default(),
                limits,
            )
        });

        // A daemon the agent allows, at the hello and no further, which a
        // handshake begun elsewhere would close were it given a place.
        let waiting = from_host(2, port);
        read_hello(&mut &waiting).unwrap();
        for _ in 0..4 {
            let (said, took) = until_closed(&TcpStream::connect(("127.0.0.1", port)).unwrap());
            assert!(said.is_empty(), "not so much as a hello");
            assert!(took < Duration::from_secs(2), "{took:?}");
        }
        assert_eq!(by_hand(&from_host(2, port), 64, 64).unwrap(), OK);
        assert_eq!(made.load(Ordering::SeqCst), 1);
        waiting
            .set_read_timeout(Some(Duration::from_millis(100)))
            .unwrap();
        let waited = (&waiting).read(&mut [0]).unwrap_err();
        assert_eq!(waited.kind(), std::io::ErrorKind::WouldBlock, "still open");

        let door = |allowed: &[&str]| Door {
            limits,
            allowed: allowed.iter().map(|net| net.parse().unwrap()).collect(),
            places: None,
            open: echoes().0,
            codes: Codes::default(),
            unproved: Mutex::default(),
            user: Mutex::default(),
        };
        let two = door(&["127.0.0.2/32", "127.0.3.0/24", "fd00:1::/64"]);
        for (address, allowed) in [
            ("127.0.0.2", true),
            ("127.0.3.200", true),
            ("fd00:1::9", true),
            ("127.0.0.1", false),
            ("127.0.4.1", false),
            ("fd00:2::9", false),
        ] {
            assert_eq!(two.allows(address.parse().unwrap()), allowed, "{address}");
        }
        assert!(!door(&[]).allows("127.0.0.1".parse().unwrap()));
    }

    /// Two daemons that prove the key to an agent nobody is using are let
    /// in together, and the second to ask for a stream is told whose the
    /// agent is; as is the user, of one stream more than it may have.
    #[test]
    fn a_daemon_is_told_why_it_has_no_stream() {
        let door = Arc::new(Door {
            limits: Limits {
                streams: 2,
                unproved: 8,
                handshake: HANDSHAKE_WITHIN,
            },
            allowed: Vec::new(),
            places: None,
            open: echoes().0,
            codes: Codes::default(),
            unproved: Mutex::default(),
            user: Mutex::default(),
        });
        let [one, another] = [1, 2].map(|host| IpAddr::from([10, 0, 0, host]));
        let why =
            |opened: anyhow::Result<(Coding, Arc<Streams>)>| opened.err().unwrap().to_string();
        let first = door.coding(one).unwrap();
        assert!(why(door.coding(another)).contains("10.0.0.1"));
        assert_eq!(door.anothers(another), Some(one));
        assert_eq!(door.anothers(one), None);
        let second = door.coding(one).unwrap();
        assert!(why(door.coding(one)).contains("2 streams"));
        drop(first);
        assert!(why(door.coding(another)).contains("10.0.0.1"));
        drop(second);
        assert_eq!(door.anothers(another), None);
        let _theirs = door.coding(another).unwrap();
        assert!(why(door.coding(one)).contains("10.0.0.2"));
    }

    /// What is read of a connection until the agent closes it, and how long
    /// that took: a test that waits on an agent that never does fails.
    fn until_closed(mut link: &TcpStream) -> (Vec<u8>, Duration) {
        let began = std::time::Instant::now();
        link.set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let mut said = Vec::new();
        // A connection closed under its bytes is reset, which is closed too.
        match link.read_to_end(&mut said) {
            Err(e) if e.kind() != std::io::ErrorKind::ConnectionReset => panic!("{e}"),
            _ => (said, began.elapsed()),
        }
    }

    /// An agent codes so many streams at once and tells the daemon that
    /// asks for one more that there is none; a stream closed gives its
    /// place to the next.
    #[test]
    fn an_agent_codes_so_many_streams_at_once() {
        let address = agent_within(Limits {
            streams: 2,
            unproved: 8,
            handshake: HANDSHAKE_WITHIN,
        });
        let agent = Agent::new(address, KEY.to_vec());
        let (first, _second) = (in_time(&agent), in_time(&agent));
        let why = format!(
            "{:#}",
            Stream::open(&agent, Codec::H264, (64, 64)).err().unwrap()
        );
        assert!(why.contains("coding 2 streams"), "{why}");
        drop(first);
        let _third = in_time(&agent);
    }

    /// Connections that say nothing take no stream's place and keep no
    /// daemon out: with as many as an agent keeps of them, one more closes
    /// the oldest, and a daemon's stream opens through all of them.
    #[test]
    fn strangers_at_the_port_keep_no_daemon_out() {
        let address = agent_within(Limits {
            streams: 2,
            unproved: 3,
            handshake: Duration::from_secs(60),
        });
        let silent: Vec<TcpStream> = (0..5)
            .map(|_| {
                let link = TcpStream::connect(&address).unwrap();
                // Its hello read, so the agent has it among the unproved.
                read_hello(&mut &link).unwrap();
                link
            })
            .collect();
        // The first two were closed for the fourth and the fifth.
        for link in &silent[..2] {
            assert!(until_closed(link).0.is_empty());
        }
        let agent = Agent::new(address, KEY.to_vec());
        let _streams = [
            Stream::open(&agent, Codec::H264, (64, 64)).unwrap(),
            Stream::open(&agent, Codec::H264, (64, 64)).unwrap(),
        ];
        // The first stream's handshake took the third's place and gave it
        // back, which left the second's a place of its own: the last two
        // stand as they were, with nothing closed that did not have to be.
        assert!(until_closed(&silent[2]).0.is_empty());
        for mut link in &silent[3..] {
            link.set_read_timeout(Some(Duration::from_millis(100)))
                .unwrap();
            let waited = link.read(&mut [0]).unwrap_err();
            assert_eq!(waited.kind(), std::io::ErrorKind::WouldBlock, "still open");
        }
    }

    /// An agent that says it codes no HEVC refuses a daemon that asks for a
    /// stream of it all the same, with a word, and opens no encoder for it;
    /// and lets one that asks for nothing go, having opened none either.
    #[test]
    fn an_agent_codes_no_codec_it_said_it_does_not() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let (open, made) = echoes();
        std::thread::spawn(move || {
            serve(
                listener,
                KEY.into(),
                loopback(),
                None,
                open,
                Codes::default(),
            )
        });
        let mut link = TcpStream::connect(&address).unwrap();
        assert_eq!(by_hand_in(&link, 1, 64, 64).unwrap(), link::FAILED);
        let mut rest = Vec::new();
        link.read_to_end(&mut rest).unwrap();
        let why = String::from_utf8(rest.split_off(2)).unwrap();
        assert!(why.contains("codes no HEVC at 4:4:4"), "{why}");
        assert_eq!(made.load(Ordering::SeqCst), 0, "an encoder was opened");

        // A daemon that reads the codes and asks for nothing.
        let mut link = TcpStream::connect(&address).unwrap();
        let ours = nonce();
        link.write_all(&hello(&ours)).unwrap();
        read_hello(&mut link).unwrap();
        let (_, codes) = link::read_proved(&mut link).unwrap();
        assert_eq!(codes, Codes { hevc: false });
        link.shutdown(Shutdown::Write).unwrap();
        let (said, _) = until_closed(&link);
        assert!(said.is_empty(), "{} bytes", said.len());
        assert_eq!(made.load(Ordering::SeqCst), 0, "an encoder was opened");
    }

    /// A connection that has not proved the key within the handshake's time
    /// is closed, however it spaces what it sends.
    #[test]
    fn a_handshake_is_done_in_its_time_or_not_at_all() {
        let address = agent_within(Limits {
            streams: 2,
            unproved: 8,
            handshake: Duration::from_millis(300),
        });
        let link = TcpStream::connect(&address).unwrap();
        read_hello(&mut &link).unwrap();
        // A hello a byte at a time, each well inside any timeout of a read.
        let dripped = hello(&nonce());
        let dripping = std::thread::spawn({
            let mut link = link.try_clone().unwrap();
            move || {
                for byte in dripped {
                    if link.write_all(&[byte]).is_err() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        });
        // The agent's proof, which it sends on reading a hello, never comes.
        let (said, took) = until_closed(&link);
        assert!(said.is_empty(), "{} bytes", said.len());
        assert!(took < Duration::from_secs(2), "{took:?}");
        link.shutdown(Shutdown::Both).ok();
        dripping.join().unwrap();
    }

    /// What a daemon with the key may ask is still held to the picture: a
    /// picture of no size, odd sides for H.264 or past the longest side is
    /// refused with a word, and a rectangle outside the picture, or odd for
    /// H.264, fails the stream with one; a request in no codec is closed
    /// without one. At 4:4:4 odd sides and odd rectangles are a picture's.
    #[test]
    fn an_agent_refuses_what_is_no_part_of_the_picture() {
        let address = agent();
        let open_in = |codec: u8, width: u16, height: u16| {
            let link = TcpStream::connect(&address).unwrap();
            let status = by_hand_in(&link, codec, width, height).unwrap();
            (link, status)
        };
        let open = |width: u16, height: u16| open_in(0, width, height);
        let why = |link: &mut TcpStream| {
            let mut rest = Vec::new();
            link.read_to_end(&mut rest).unwrap();
            assert_eq!(
                usize::from(u16::from_be_bytes([rest[0], rest[1]])),
                rest.len() - 2
            );
            String::from_utf8(rest.split_off(2)).unwrap()
        };

        for (width, height) in [(0, 64), (64, 63), (8194, 64)] {
            let (mut link, status) = open(width, height);
            assert_eq!(status, FAILED, "{width}x{height}");
            assert!(why(&mut link).contains("picture"));
        }

        // A rectangle two rows below the picture's last, and an odd one,
        // which at 4:4:4 is one, and its rows are read.
        let frame = |rect: [u16; 4], rows: &[u8]| {
            let mut frame = vec![FRAME, 0, 28, 0, 0, 0, 1];
            for n in rect {
                frame.extend_from_slice(&n.to_be_bytes());
            }
            frame.extend_from_slice(rows);
            frame
        };
        for (rect, said) in [
            ([0, 34, 64, 16], "no part of a 64x48 picture"),
            ([1, 0, 2, 2], "no part of a 64x48 picture"),
        ] {
            let (mut link, status) = open(64, 48);
            assert_eq!(status, OK);
            link.write_all(&frame(rect, &[])).unwrap();
            let mut status = [0];
            link.read_exact(&mut status).unwrap();
            assert_eq!(status[0], FAILED);
            let why = why(&mut link);
            assert!(why.contains(said), "{why}");
        }

        let (mut link, status) = open_in(1, 63, 47);
        assert_eq!(status, OK);
        // Three rows of a sample each, luma, U and V, each copied.
        link.write_all(&frame([1, 0, 1, 1], &[2, 90, 2, 100, 2, 110]))
            .unwrap();
        let mut status = [0];
        link.read_exact(&mut status).unwrap();
        assert_eq!(status[0], OK);
        let link = TcpStream::connect(&address).unwrap();
        assert!(by_hand_in(&link, 2, 64, 48).is_err(), "no codec, no word");
    }

    /// A stream the shared memory has no room for, its places held, is
    /// refused, told why, and its pictures never cross the connection in
    /// place of the memory; and the place a stream held is another's once it
    /// ends, the next stream opened right after waiting for its thread.
    #[test]
    fn a_stream_with_no_room_is_refused() {
        let size = (64, 64);
        let (_file, region, places) = shared("room", picture_bytes(Format::Nv12, size));
        let agent = Agent::new(agent_sharing(Some(places)), KEY.to_vec()).sharing(region);
        let first = Stream::open(&agent, Codec::H264, size).unwrap();
        assert!(first.shares());
        let began = std::time::Instant::now();
        let why = format!(
            "{:#}",
            Stream::open(&agent, Codec::H264, size).err().unwrap()
        );
        assert!(why.contains("no room for a 64x64 picture"), "{why}");
        assert!(why.contains("give the memory more room"), "{why}");
        assert!(
            began.elapsed() < ENDING,
            "a stream the daemon still holds was waited for"
        );
        drop(first);
        assert!(Stream::open(&agent, Codec::H264, size).unwrap().shares());
    }

    /// A desktop resized back and forth, in memory with room for either of
    /// its pictures and not both: each stream opened as the one before it
    /// is dropped, a frame coded on each.
    #[test]
    fn a_resized_stream_takes_the_place_its_old_one_let_go() {
        let (large, small) = ((1920, 1080), (1280, 720));
        let bytes = picture_bytes(Format::Nv12, large);
        assert!(bytes < picture_bytes(Format::Nv12, large) + picture_bytes(Format::Nv12, small));
        let (_file, region, places) = shared("resize", bytes);
        let agent = Agent::new(agent_sharing(Some(places)), KEY.to_vec()).sharing(region);
        for size in [large, small, large, small] {
            let mut stream = Stream::open(&agent, Codec::H264, size).unwrap();
            assert!(stream.shares());
            let mut planes = stream.planes(size.0 as u16, size.1 as u16);
            assert!(
                stream
                    .frame(&mut planes, true, 30, &mut Vec::new())
                    .unwrap()
            );
        }
    }

    /// Ends that do not share the same memory are told so as the stream
    /// opens: a daemon sharing memory with an agent that shares none, two
    /// of other lengths, and two of one length that are other memory.
    #[test]
    fn ends_sharing_other_memory_are_told_so() {
        let size = (64, 64);
        let bytes = picture_bytes(Format::Nv12, size);
        let (_daemons, region, _) = shared("daemons", bytes);
        let why = |agent: Agent| {
            format!(
                "{:#}",
                Stream::open(&agent, Codec::H264, size).err().unwrap()
            )
        };
        let none = Agent::new(agent(), KEY.to_vec()).sharing(region.clone());
        assert!(why(none).contains(SHARE_IT));
        let (_longer, _, longer) = shared("longer", 2 * bytes);
        let other = Agent::new(agent_sharing(Some(longer)), KEY.to_vec()).sharing(region.clone());
        assert!(why(other).contains("not the same memory"));
        let (_agents, _, agents) = shared("agents", bytes);
        let other = Agent::new(agent_sharing(Some(agents.clone())), KEY.to_vec()).sharing(region);
        assert!(why(other).contains("other memory"));
        // And a daemon that shares none with an agent that does sends its
        // pictures over the connection, packed.
        let plain = Agent::new(agent_sharing(Some(agents)), KEY.to_vec());
        assert!(!Stream::open(&plain, Codec::H264, size).unwrap().shares());
    }
}
