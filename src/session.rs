//! One client connection: the handshake, then the message loop.
//!
//! A session is one tokio task that reads client messages, watches the
//! framebuffer, and listens for events, and does one thing at a time so the
//! bytes it writes are always whole messages in the order they were decided.
//!
//! ## One at a time
//!
//! The desktop is one client's. Finishing the handshake takes it, and the
//! session that held it ends — it watches who the compositor says is where
//! ([`Seats`]) rather than an [`Event`], so a session too far behind
//! to read the broadcast cannot go on holding a desktop it no longer has. The
//! watch races the message loop as a whole rather than being looked at between
//! passes of it, so a client that has stopped reading its socket is cut off in
//! the middle of the write it is blocking on. Client ids only ever go up, and
//! that is what makes the test a comparison rather than an acknowledgement: an
//! holder above this session's own is a connection that joined after it,
//! whether or not this one ever saw itself there. Nothing a superseded session
//! sent in the meantime is acted on: the compositor hears input, resize,
//! density, output selection and clipboard from the client on a desk alone.
//!
//! The one connection that takes nothing is the client's own second, which
//! asks in its ClientInit to be shown another output beside it and is a session
//! like any other on the second desk, for as long as the compositor keeps it
//! there.
//!
//! ## Sending pixels
//!
//! A client gets pixels when it has asked for them — with a
//! `FramebufferUpdateRequest`, or once for all by enabling continuous updates —
//! and there is something to send: damage since the generation it last saw, or
//! everything after a non-incremental request or a resize. With Fence
//! negotiated, one pixel round is in flight at a time: its pixel update ends
//! with a fence the client echoes, and the next round waits for the echo. Cursor,
//! audio and geometry announcements sent with a request precede any pixels for
//! it and have no fences of their own.
//! A slow link is therefore never flooded and the compositor's frames coalesce
//! in the framebuffer meanwhile. Without Fence, TCP's own backpressure paces it.
//!
//! A client that lists the video encoding gets every pixel update as one
//! rectangle over the whole framebuffer, the next frame of one stream
//! ([`crate::rfb::video`]): H.264 by the encoder the daemon found at startup
//! ([`crate::h264`]), the host's hardware or libx264, or, for a client that
//! lists `WLS4` beside it, the picture at 4:4:4, each of its three planes a
//! stream of that encoder's ([`crate::h264::ThreePlanes`]); every one of
//! them on the encoding agent where the daemon is set to one. A client that
//! lists `WLH4` beside `WLS4` takes HEVC at 4:4:4 too, which the daemon
//! sends in place of the three planes where its agent codes it, one on a
//! Mac ([`crate::h264::FullChroma`]): each frame says its codec. The
//! encoder is made again at every new size, its first frame a keyframe; a
//! non-incremental request or the encoding's being listed anew, or for
//! another picture, also asks for one. A frame between them is handed the damage since the client's last
//! one, and the encoder converts that alone: a small change costs a small
//! conversion. The encode runs on this task's worker, told it is blocking,
//! and the fence keeps it to one frame in flight as it does a standard pixel
//! update. Nothing beside the encoding says what the stream is to be: the walk
//! ([`QualityWalk`]) moves each frame's quality from wlshare's dial
//! ([`crate::rfb::QUALITY`]) down, and the frame rate after it, on the running
//! stream with no keyframe: each frame's fence,
//! answered once the client has the frame — zDesk answers once the browser
//! has taken it, so the walk reads the whole path to the screen — is how long
//! that frame took, heard beside how long writing it blocked, once it was
//! sealed; a client without Fence is measured by that alone. A list that drops
//! the encoding is answered with the whole framebuffer in the standard
//! encoding it selected — ZRLE when listed, Raw otherwise — since the picture
//! the client has is a lossy one.
//!
//! A client that lists the tiles encoding instead gets each pixel update as
//! lossless WebP tiles where the desktop changed and a frame of a stream of its own
//! for each region that moves ([`crate::rfb::tiles`]): H.264 by the encoder
//! the daemon found at startup ([`crate::h264`]), the host's hardware or
//! libx264, on a coder the session opens for each held tiles picture it
//! makes, a lossless one having no stream; a coder that cannot be opened, or fails a stream, ends the session. The damage since the
//! client's last update is copied out of the framebuffer under the lock into
//! the encoder's own picture, and coded on the worker once it is let go, as a
//! video frame is; a damage that changes nothing the client holds sends nothing.
//! The streams are coded at wlshare's dial whatever the link does, and every
//! still is lossless; the walk of the link paces the updates as it paces the
//! video's frames, each update's fence its verdict as a video frame's is, a
//! picture sent whole counting as a keyframe and one of the tick alone as no
//! verdict, a settle once the desktop has stopped. What the encoder still
//! owes once the desktop stops — a stream to end, a tile a stream carried to
//! send as a WebP — is looked for on its tick ([`TilesEncoder::tick_at`]), each an update that
//! waits for a request and the fence as any other. A new size starts it over,
//! and so does a non-incremental request, which ends every stream; a list that
//! drops it is answered with the whole framebuffer in the encoding it selected.
//!
//! A size change goes out first, as its own update, and the whole framebuffer
//! follows in the next. A client that negotiated neither ExtendedDesktopSize nor
//! DesktopSize cannot be told and is disconnected at its next update instead of
//! being sent pixels at a size it does not know.
//!
//! The compositor pointer is never in those pixels. Every client must list the
//! standard Cursor pseudo-encoding before asking for an update, and is sent the
//! compositor's cursor image in its own update whenever it changes — with its
//! alpha when the client also listed Cursor With Alpha, cut to a mask otherwise,
//! and as an empty rectangle while there is no pointer on the shared output. The
//! client positions it without framebuffer latency.
//!
//! ## Sending sound
//!
//! A client that listed the audio pseudo-encoding is told so by an empty
//! rectangle in an update of its own, which waits for a request like any other
//! announcement. Its enable opens a PipeWire capture in the format it set
//! ([`crate::audio`]), answered with *begin*; its disable, or its leaving,
//! closes the capture, answered with *end*. The sound is FLAC, or Opus for a
//! client whose list says so, at the rate it names; neither is configured
//! here. The capture's frames ride the
//! same connection as the pixels, and go first: every pass of the loop drains
//! what the capture has queued before it considers a framebuffer update, so
//! sound waits for at most the update already being written, never for the
//! next one.
//!
//! ## Lending a camera
//!
//! A client that listed the camera pseudo-encoding is answered with the
//! extension's announcement at once, as the density and outputs extensions are.
//! Its plug makes a PipeWire video source ([`crate::camera`]), its unplug or its
//! leaving removes it, and a second plug replaces the first. The desktop's
//! decisions about that source — an application opened it, the last one closed
//! it, a keyframe is needed — are written to the client as they happen, and its
//! samples go to the camera's thread without waiting on anything the session
//! writes.
//!
//! ## Lending a microphone
//!
//! The camera's twin. A client that listed the microphone pseudo-encoding is
//! answered with the extension's announcement at once; its plug makes a PipeWire
//! audio source ([`crate::microphone`]), its unplug or its leaving removes it. An
//! application starting to record is written to the client as a start naming the
//! format the source takes, the last one stopping as a stop, and the client's
//! samples go to the source's buffer without waiting on anything.
//!
//! ## Sharing the clipboard
//!
//! Extended Clipboard is the only clipboard spoken ([`crate::rfb::clipboard`]);
//! a latin-1 cut text is dropped, and a client that did not list the extension
//! has no clipboard. Every SetEncodings that lists it is answered with this
//! server's caps, which take text, every action, and no unsolicited text. A
//! change on the desktop is notified to the client and provided when the client
//! asks — or provided at once, to a client whose caps take no notify but take
//! the text unasked. A client's notify is answered with a request, and what it
//! provides becomes the desktop's clipboard. The text a request is answered
//! with is [`Shared::clipboard`] as it is then, whoever put it there.
//!
//! ## The transport
//!
//! The handshake decides what the socket carries afterwards: RFB bytes as they
//! are, or — after RSA-AES — RFB bytes inside AES-EAX frames. The session sees
//! a [`Reader`] and a [`Writer`] either way; the writer takes whole messages,
//! which is what a frame is cut from.

use std::collections::VecDeque;
use std::fs::File;
use std::io::BufWriter;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Context as _;
use log::{debug, info, warn};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWriteExt as _, ReadBuf};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::{broadcast, oneshot, watch};
use wlshare_proto::audio::{AudioFormat, Codec, audio_begin, audio_end, audio_rect};
use wlshare_proto::camera::{
    CameraFormat, camera_available, camera_keyframe, camera_start, camera_stop,
};
use wlshare_proto::density::{from_fixed, output_scale};
use wlshare_proto::microphone::{microphone_available, microphone_start, microphone_stop};
use wlshare_proto::outputs::output_list;
use wlshare_proto::{
    ENCODING_AUDIO, ENCODING_CAMERA, ENCODING_DENSITY, ENCODING_MICROPHONE, ENCODING_OUTPUTS,
    ENCODING_VIDEO, PROTOCOL_VERSION, beat, version,
};

use crate::audio::{Capture, Lease};
use crate::auth::Login;
use crate::camera::{Camera, Signal as CameraSignal};
use crate::framebuffer::{Rect, ResizeOrigin};
use crate::microphone::{Microphone, Signal as MicrophoneSignal};
use crate::rfb::clipboard::{self, Caps, ClipboardError, Message as ClipboardMessage};
use crate::rfb::cursor::{alpha_cursor_rect, cursor_rect};
use crate::rfb::msg::{self, ClientMsg, Screen};
use crate::rfb::pixel::PixelFormat;
use crate::rfb::rsa_aes::{self, FrameReader, Sealer, ServerKey};
use crate::rfb::tiles::TilesEncoder;
use crate::rfb::video::VideoEncoder;
use crate::rfb::zrle::{ZrleEncoder, encode_raw_rect};
use crate::rfb::{
    ENCODING_CONTINUOUS_UPDATES, ENCODING_CURSOR, ENCODING_CURSOR_WITH_ALPHA,
    ENCODING_DESKTOP_SIZE, ENCODING_EXTENDED_DESKTOP_SIZE, ENCODING_FENCE, ENCODING_RAW,
    ENCODING_ZRLE, VideoCoder,
};
use crate::shared::{BESIDE, ClientId, Command, Event, FIRST, Seats, Shared};
use crate::walk::{Pace, QualityWalk};
use crate::wlcap;
use wlshare_proto::tiles::TilesPicture;
use wlshare_proto::video::{Codec as VideoCodec, Picture as VideoPicture};

/// What the server offers at the security step, and what it checks the client
/// against: RSA-AES with a login, or nothing at all, in which case anyone who
/// reaches the port is in. Classic VncAuth is deliberately not offered — it
/// names nobody and leaves the session in the clear.
#[derive(Default)]
pub struct Security {
    /// RSA-AES at both widths, the credentials checked by [`Login`].
    pub rsa_aes: Option<RsaAes>,
}

/// RSA-AES's half of [`Security`]: the server key, and what the credentials it
/// carries are checked against.
pub struct RsaAes {
    pub key: Arc<ServerKey>,
    pub login: Login,
}

impl Security {
    /// The security types to list: RSA-AES at its wider width first, or `None`
    /// alone when nothing is configured.
    pub fn offered(&self) -> Vec<u8> {
        match self.rsa_aes {
            Some(_) => vec![rsa_aes::SECURITY_RSA_AES_256, rsa_aes::SECURITY_RSA_AES_128],
            None => vec![msg::SECURITY_NONE],
        }
    }
}

pub struct SessionConfig {
    pub security: Security,
    pub name: String,
    /// The interval the capture is paced to, one over `max_fps`: what a
    /// slowed link's frames are spaced from ([`QualityWalk::interval`]).
    pub capture: Duration,
    /// How long a connection has to finish the handshake before it is dropped.
    pub handshake_timeout: Duration,
    /// The output the configuration names, and how long a client taking the
    /// desktop waits for it before its ServerInit.
    pub output: Option<String>,
    pub output_wait: Duration,
    /// Where each session writes what its video stream is handed, losslessly
    /// ([`crate::wlcap`]), or `None` for no capture: a flag of a daemon run by
    /// hand, for an encoder to be run again on the pictures a desktop is shown
    /// as.
    pub capture_frames: Option<PathBuf>,
    /// The H.264 encoder that codes the video stream and the tiles picture's
    /// moving regions ([`crate::h264`]), the host's hardware or libx264.
    pub h264: Arc<crate::h264::Encoder>,
    /// Whether a tiles picture's regions are marked for the client to
    /// outline ([`TilesEncoder::set_debug`]), the configuration's
    /// `motion_debug`.
    pub motion_debug: bool,
}

/// The most rectangles one update carries before they collapse into one.
const MAX_RECTS: usize = 32;

/// The socket's read side, opened frame by frame after RSA-AES.
pub enum Reader {
    Plain(OwnedReadHalf),
    Sealed(FrameReader<OwnedReadHalf>),
}

impl AsyncRead for Reader {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Self::Plain(r) => Pin::new(r).poll_read(cx, buf),
            Self::Sealed(r) => Pin::new(r).poll_read(cx, buf),
        }
    }
}

/// The socket's write side: whole messages, each sealed into frames after
/// RSA-AES.
pub struct Writer {
    inner: OwnedWriteHalf,
    sealer: Option<Sealer>,
    /// When the socket last took a whole message, or the writer was made: what
    /// a beat is due [`beat::INTERVAL`] after.
    sent: Instant,
}

impl Writer {
    fn new(inner: OwnedWriteHalf, sealer: Option<Sealer>) -> Self {
        Self {
            inner,
            sealer,
            sent: Instant::now(),
        }
    }

    /// The socket under both halves, for what neither half is asked: whether
    /// the peer is still there while nothing is being read or written.
    fn socket(&self) -> &TcpStream {
        self.inner.as_ref()
    }

    async fn send(&mut self, message: &[u8]) -> std::io::Result<()> {
        self.send_timed(message).await.map(drop)
    }

    /// [`Self::send`], and how long the socket took the message once it was
    /// sealed: the time it had no room for it, the sealing left out.
    async fn send_timed(&mut self, message: &[u8]) -> std::io::Result<Duration> {
        let sealed;
        let bytes = match &mut self.sealer {
            Some(sealer) => {
                sealed = sealer.frame(message);
                &sealed[..]
            }
            None => message,
        };
        let start = Instant::now();
        self.inner.write_all(bytes).await?;
        self.sent = Instant::now();
        Ok(self.sent - start)
    }
}

pub async fn run(
    id: ClientId,
    socket: TcpStream,
    shared: Arc<Shared>,
    config: Arc<SessionConfig>,
) -> anyhow::Result<()> {
    socket.set_nodelay(true)?;
    let peer = socket
        .peer_addr()
        .map(|a| a.ip().to_string())
        .unwrap_or_default();
    let (reader, writer) = socket.into_split();
    let (reader, mut writer, beside) = tokio::time::timeout(
        config.handshake_timeout,
        handshake(reader, writer, &config, &peer),
    )
    .await
    .map_err(|_| anyhow::anyhow!("the handshake took over {:?}", config.handshake_timeout))??;
    let mut seats = shared.seats.subscribe();
    // Before the join: what the compositor says of the desk as this client
    // takes it is news the session must not miss.
    let events = shared.events.subscribe();
    let mut arrivals = shared.events.subscribe();
    let desk = if beside {
        shared.command(Command::BesideJoined(id));
        // Its ServerInit names the output it was given, so it waits to be.
        let joined = seats
            .wait_for(|seats| seats.beside == id.0 || seats.beside_ended >= id.0)
            .await
            .context("the compositor thread is gone")?;
        anyhow::ensure!(joined.beside == id.0, "there is nothing to show beside");
        BESIDE
    } else {
        // Before its ServerInit: the desktop is held from here, and whatever
        // follows the state socket may answer that by enabling the configured
        // output, whose size is the one this client should be told first.
        shared.command(Command::ClientJoined(id));
        if let Some(wanted) = &config.output
            && !config.output_wait.is_zero()
            && !shared.displays().lists(wanted)
        {
            info!(
                "client {}: waiting up to {:?} for output {wanted}",
                id.0, config.output_wait
            );
            // The desktop is held for as long as this waits, so it waits for
            // nobody who is no longer owed it: a client that left, or one a
            // later connection took the desktop from.
            let arrived = tokio::select! {
                arrived = output_shared(&shared, wanted, config.output_wait, &mut arrivals) => arrived,
                taken = seats.wait_for(|seats| seats.holder > id.0) => {
                    let holder = taken.context("the compositor thread is gone")?.holder;
                    anyhow::bail!("client {holder} took the desktop");
                }
                () = peer_closed(writer.socket()) => anyhow::bail!("left while waiting for output {wanted}"),
            };
            match arrived {
                Arrival::Shared => {}
                Arrival::Elsewhere => info!(
                    "client {}: output {wanted} is here, and the desktop stays on the output a client chose",
                    id.0
                ),
                Arrival::Absent => warn!(
                    "client {}: output {wanted} has not appeared; the desktop is the output shared meanwhile",
                    id.0
                ),
            }
        }
        FIRST
    };
    drop(arrivals);
    let (width, height) = {
        let fb = shared.desks[desk].framebuffer.lock().unwrap();
        (fb.width, fb.height)
    };
    writer
        .send(&msg::server_init(
            width,
            height,
            &PixelFormat::NATIVE,
            &config.name,
        ))
        .await?;
    info!(
        "client {}: authenticated; desktop {width}x{height}{}",
        id.0,
        if beside { ", beside" } else { "" }
    );

    let frames = shared.desks[desk].frame_tx.subscribe();
    let mut session = Session::new(id, desk, shared, config, events, frames, (width, height));
    let result = tokio::select! {
        result = session.pump(reader, writer) => result,
        ended = superseded(&mut seats, id, beside) => Err(ended?),
    };
    // Its encoders first, which may hold an encoding agent's places in the
    // memory the two share, three for a stream in three planes: a session
    // taking this one's place opens its own while the threads below are
    // joined, and finds them free.
    session.video = None;
    session.tiles = None;
    // However the session ended — the client left, an error, or a takeover
    // cancelling the loop mid-write — the capture it may still hold is closed
    // here rather than by dropping `session`: closing joins PipeWire's thread,
    // and that blocking wait does not belong on a runtime worker. The session
    // is over either way, so the result stands whatever the join does.
    if let Some(capture) = session.audio.take()
        && let Err(e) = tokio::task::spawn_blocking(move || drop(capture)).await
    {
        warn!("client {}: the audio thread did not stop: {e}", id.0);
    }
    // The camera the same way: unplugging joins its PipeWire thread.
    if let Some(camera) = session.camera.take()
        && let Err(e) = tokio::task::spawn_blocking(move || drop(camera)).await
    {
        warn!("client {}: the camera thread did not stop: {e}", id.0);
    }
    // And the microphone.
    if let Some(microphone) = session.microphone.take()
        && let Err(e) = tokio::task::spawn_blocking(move || drop(microphone)).await
    {
        warn!("client {}: the microphone thread did not stop: {e}", id.0);
    }
    result
}

/// Resolves, with why, once this session's desk is no longer its own. Ids only
/// go up, so a holder above this session's is a client that joined after it;
/// anything below it — 0 included — is the compositor not having read this
/// session's own join yet, which is what the wait is for. A display beside ends
/// when the compositor says every such connection up to its id has.
/// Where the output a session waited for stands once the wait is over.
#[derive(Debug, PartialEq, Eq)]
enum Arrival {
    /// The desktop is on it.
    Shared,
    /// The compositor has it and the desktop is on another, which a client
    /// chose: an appearing output is shared before it is listed, so this is
    /// never one still arriving.
    Elsewhere,
    /// It did not appear within the wait.
    Absent,
}

/// Wait until the compositor has the output of this name, for at most `wait`.
/// `arrivals` was subscribed before the join that may bring the output about,
/// so its arriving is not missed; the list is read again on every event rather
/// than trusted to one, since a receiver that lagged has dropped some.
async fn output_shared(
    shared: &Shared,
    wanted: &str,
    wait: Duration,
    arrivals: &mut broadcast::Receiver<Event>,
) -> Arrival {
    let waiting = async {
        while !shared.displays().lists(wanted) {
            if let Err(broadcast::error::RecvError::Closed) = arrivals.recv().await {
                break;
            }
        }
    };
    let _ = tokio::time::timeout(wait, waiting).await;
    let displays = shared.displays();
    if displays.shares(FIRST, wanted) {
        Arrival::Shared
    } else if displays.lists(wanted) {
        Arrival::Elsewhere
    } else {
        Arrival::Absent
    }
}

/// Resolves when the peer has closed the connection or it has failed, and
/// never for one that is still there. Nothing is read: bytes a client sent
/// ahead of its ServerInit are the session's, and with those in the way the
/// socket says no more until they are read, so this then waits for good.
async fn peer_closed(socket: &TcpStream) {
    if !matches!(socket.peek(&mut [0u8; 1]).await, Ok(1..)) {
        return;
    }
    std::future::pending().await
}

async fn superseded(
    seats: &mut watch::Receiver<Seats>,
    id: ClientId,
    beside: bool,
) -> anyhow::Result<anyhow::Error> {
    loop {
        let current = *seats.borrow_and_update();
        if beside && current.beside_ended >= id.0 {
            return Ok(anyhow::anyhow!("its display beside ended"));
        }
        if !beside && current.holder > id.0 {
            return Ok(anyhow::anyhow!(
                "client {} took the desktop",
                current.holder
            ));
        }
        seats
            .changed()
            .await
            .context("the compositor thread is gone")?;
    }
}

/// RFB 3.8 version, security and ClientInit. Returns the transport the rest of
/// the session runs over, and whether the ClientInit asked to be shown another
/// output beside the client on the desktop ([`wlshare_proto::CLIENT_INIT_BESIDE`]). Any
/// other value takes the desktop, RFB's shared flag included.
async fn handshake(
    mut reader: OwnedReadHalf,
    mut writer: OwnedWriteHalf,
    config: &SessionConfig,
    peer: &str,
) -> anyhow::Result<(Reader, Writer, bool)> {
    writer.write_all(msg::PROTOCOL_VERSION).await?;
    let mut version = [0u8; 12];
    reader
        .read_exact(&mut version)
        .await
        .context("reading the client's version")?;
    if &version != msg::PROTOCOL_VERSION {
        let reason = "this server speaks RFB 3.8 only";
        writer.write_all(&msg::security_refusal(reason)).await?;
        anyhow::bail!(
            "client version {:?}; {reason}",
            String::from_utf8_lossy(&version).trim_end()
        );
    }
    let offered = config.security.offered();
    writer.write_all(&msg::security_types(&offered)).await?;
    let chosen = reader
        .read_u8()
        .await
        .context("reading the security type")?;
    if !offered.contains(&chosen) {
        writer
            .write_all(&msg::security_failed("unsupported security type"))
            .await?;
        anyhow::bail!("client chose security type {chosen}, not one of {offered:?}");
    }
    // `chosen` is one of `offered`, so the branch it names is configured.
    let (mut reader, mut writer) = match chosen {
        msg::SECURITY_NONE => (Reader::Plain(reader), Writer::new(writer, None)),
        _ => {
            let RsaAes { key, login } = config
                .security
                .rsa_aes
                .as_ref()
                .expect("RSA-AES was offered");
            let strength = rsa_aes::Strength::of(chosen).expect("one of the two offered");
            let (credentials, session) =
                rsa_aes::authenticate(&mut reader, &mut writer, strength, key, login.subtype())
                    .await
                    .context("RSA-AES key exchange")?;
            // Everything from here on is inside the frames, the refusal included.
            let mut writer = Writer::new(writer, Some(session.sealer));
            let reader = Reader::Sealed(FrameReader::new(reader, session.opener));
            let (login, peer) = (login.clone(), peer.to_owned());
            let checked = tokio::task::spawn_blocking(move || login.check(&credentials, &peer))
                .await
                .context("the login check did not finish")?;
            if let Err(refused) = checked {
                tokio::time::sleep(Duration::from_secs(1)).await;
                writer
                    .send(&msg::security_failed("authentication failed"))
                    .await?;
                anyhow::bail!("login refused: {refused}");
            }
            (reader, writer)
        }
    };
    writer.send(&msg::security_ok()).await?;
    let init = reader.read_u8().await.context("reading ClientInit")?;
    Ok((reader, writer, init == wlshare_proto::CLIENT_INIT_BESIDE))
}

struct Session {
    id: ClientId,
    /// The desk this client is on: [`FIRST`], or [`BESIDE`].
    desk: usize,
    shared: Arc<Shared>,
    config: Arc<SessionConfig>,
    format: PixelFormat,
    zrle: Option<ZrleEncoder>,
    use_zrle: bool,
    /// The video stream's encoder, at the framebuffer's size and the stream's
    /// dial once a frame has been sent.
    video: Option<VideoEncoder>,
    /// What the video encoder is handed, written as it is handed it, while the
    /// daemon was started with a capture directory: opened at the session's
    /// first frame, and spanning every encoder the session makes.
    capture: Option<wlcap::Writer<BufWriter<File>>>,
    /// The client listed the video encoding, which it gets instead of Raw or
    /// ZRLE.
    use_video: bool,
    /// The video stream's picture, as the client's list asks: H.264 at
    /// 4:2:0, or the picture at 4:4:4, in HEVC where the client takes it and
    /// the agent codes it, else in three planes of H.264.
    video_picture: VideoPicture,
    /// What the last video stream opened was coded in, for the log.
    video_coded_in: Option<VideoCodec>,
    /// The tiles picture's encoder, at the framebuffer's size once an update
    /// has been sent in it.
    tiles: Option<TilesEncoder>,
    /// The client listed the tiles encoding, which it gets instead of Raw or ZRLE.
    use_tiles: bool,
    /// What the tiles picture is to be, as the client's list asks: held, or
    /// every tile lossless.
    tiles_picture: TilesPicture,
    /// What the tiles encoder's time is counted from.
    tiles_origin: Instant,
    /// The last tiles update was the tick's alone with the desktop stopped:
    /// it is quiet, and the walk was told so at the first.
    tiles_quiet: bool,
    /// The last video frame was a settle frame: the desktop is quiet, and
    /// the walk was told so at the first.
    video_quiet: bool,
    /// The next video frame must be a keyframe.
    keyframe_owed: bool,
    /// The frame rate this client's link will bear, of the video stream or
    /// the tiles picture, whichever it lists, and for the video stream the
    /// quality.
    walk: QualityWalk,
    /// The video frame or tiles update whose fence is outstanding: when it
    /// was written; how long writing it blocked, which the walk hears with
    /// the fence; and whether its delivery is a verdict about the link — a
    /// frame that is not an IDR, or a tiles update with no START and no
    /// picture whole.
    in_flight: Option<(Instant, Duration, bool)>,
    /// When the last video frame or tiles update went out. On a link the walk
    /// has slowed, the next may go the walk's interval after it
    /// ([`QualityWalk::interval`]), read when it is asked for, so a step the
    /// fence of that frame brings paces the very next one.
    frame_sent: Option<Instant>,
    continuous_supported: bool,
    fence_supported: bool,
    eds_supported: bool,
    desktop_size_supported: bool,
    /// The protocol version has been answered: once, to the first list that
    /// carried one ([`version`]).
    version_answered: bool,
    /// The client listed the required standard Cursor pseudo-encoding.
    cursor_supported: bool,
    /// The client listed Cursor With Alpha, which the cursor goes out as instead.
    alpha_cursor: bool,
    /// The cursor image is owed: after an accepted SetEncodings, and whenever it
    /// changes.
    announce_cursor: bool,
    density: bool,
    /// The client listed the outputs pseudo-encoding: it is sent the list of
    /// outputs and may ask for another one.
    outputs: bool,
    /// The client listed the audio pseudo-encoding and the configuration
    /// allows it.
    audio_supported: bool,
    /// The audio announcement is owed: sent as its own update, once.
    announce_audio: bool,
    /// The sample format the client set, or the extension's default.
    audio_format: AudioFormat,
    /// What the sound is coded as, which the client's list says ([`Codec`]).
    audio_codec: Codec,
    /// The rate the client set for Opus, in bits per second; `None` until it
    /// has, and an Opus stream is not started without one.
    audio_bitrate: Option<u32>,
    /// The capture, while the client has audio enabled.
    audio: Option<Capture>,
    /// The client listed the camera pseudo-encoding and the configuration
    /// allows it.
    camera_supported: bool,
    /// The camera, while the client has one plugged.
    camera: Option<Camera>,
    /// The client listed the microphone pseudo-encoding and the configuration
    /// allows it.
    microphone_supported: bool,
    /// The microphone, while the client has one plugged.
    microphone: Option<Microphone>,
    /// What the client takes of the clipboard, once it listed Extended
    /// Clipboard: its caps, or the extension's default until it sends them.
    clipboard: Option<Caps>,
    /// The answers owed to the client's provides, oldest first, each resolved
    /// when the compositor decides or at once where there is nothing to decide.
    /// Sent strictly in this order, which is the protocol's.
    clipboard_answers: VecDeque<oneshot::Receiver<bool>>,
    /// The client enabled continuous updates.
    continuous: bool,
    /// An update request not yet answered: `true` for incremental.
    pending: Option<bool>,
    /// The framebuffer generation the client has.
    seen: u64,
    known_size: (u16, u16),
    fence_outstanding: bool,
    fence_seq: u32,
    announce_eds: bool,
    events: broadcast::Receiver<Event>,
    frames: watch::Receiver<u64>,
    /// Pixels copied out of the framebuffer for encoding, rect by rect. A
    /// video frame is read straight into its stream and copies none, unless
    /// the frames are captured: then this is the whole picture in place, as
    /// the client holds it, which the capture is written from.
    scratch: Vec<u8>,
    out: Vec<u8>,
}

/// The tiles encoder's picture for the one the client's list asks for: a
/// held one's regions on a coder of the daemon's H.264 encoder, opened for
/// them, and a lossless one with none.
fn tiles_picture(
    h264: &crate::h264::Encoder,
    picture: TilesPicture,
) -> anyhow::Result<crate::rfb::tiles::Picture> {
    Ok(match picture {
        TilesPicture::Held => {
            // Opening a VA-API device blocks, as coding does. Its streams
            // said to be the tiles' regions.
            let coder = tokio::task::block_in_place(|| h264.coder())
                .map(crate::h264::Coder::for_regions)
                .with_context(|| {
                    format!(
                        "opening the H.264 encoder ({}) for the tiles picture",
                        h264.name()
                    )
                })?;
            crate::rfb::tiles::Picture::Held(Box::new(coder))
        }
        TilesPicture::Lossless => crate::rfb::tiles::Picture::Lossless,
    })
}

/// A damaged rectangle and its pixels, taken out of the framebuffer.
struct Piece {
    rect: Rect,
    offset: usize,
}

impl Session {
    /// The video stream made again over a `width`×`height` desktop, its
    /// first frame a keyframe. The old stream is ended before the new one is
    /// asked for, so that an encoding agent's shared memory need hold only
    /// the one picture.
    fn restart_video(&mut self, width: u16, height: u16) -> anyhow::Result<()> {
        self.video = None;
        // Opening a VA-API device and an encoder on it blocks, as coding does.
        let (h264, picture) = (&self.config.h264, self.video_picture);
        let encoder = tokio::task::block_in_place(|| {
            let mut coder: Box<dyn VideoCoder> = match picture {
                VideoPicture::Yuv420 => Box::new(h264.coder().with_context(|| {
                    format!(
                        "opening the H.264 encoder ({}) for the video stream",
                        h264.name()
                    )
                })?),
                // HEVC on the agent where the client takes it and the agent
                // codes it, else each plane a stream of the H.264 coder's.
                VideoPicture::Yuv444 { hevc } => Box::new(crate::h264::FullChroma::new(
                    h264.coder().with_context(|| {
                        format!(
                            "opening the H.264 encoder ({}) for the video stream at 4:4:4",
                            h264.name()
                        )
                    })?,
                    hevc,
                )),
            };
            VideoEncoder::new(&mut *coder, width, height)
                .with_context(|| format!("starting the video stream of a {width}x{height} desktop"))
        })?;
        let codec = encoder.codec();
        if self.video_coded_in != Some(codec) {
            info!(
                "client {}: the video stream in {codec}, by {}",
                self.id.0,
                self.config.h264.name()
            );
            self.video_coded_in = Some(codec);
        }
        self.video = Some(encoder);
        self.keyframe_owed = true;
        Ok(())
    }

    /// A session on `desk` before its first SetEncodings: no encoding listed,
    /// the client holding a desktop of `known_size`.
    fn new(
        id: ClientId,
        desk: usize,
        shared: Arc<Shared>,
        config: Arc<SessionConfig>,
        events: broadcast::Receiver<Event>,
        frames: watch::Receiver<u64>,
        known_size: (u16, u16),
    ) -> Self {
        let walk = QualityWalk::new(crate::rfb::QUALITY, config.capture);
        Self {
            id,
            desk,
            shared,
            config,
            format: PixelFormat::NATIVE,
            zrle: None,
            use_zrle: false,
            video: None,
            capture: None,
            use_video: false,
            video_picture: VideoPicture::Yuv420,
            video_coded_in: None,
            tiles: None,
            use_tiles: false,
            tiles_picture: TilesPicture::Held,
            tiles_origin: Instant::now(),
            tiles_quiet: false,
            video_quiet: false,
            keyframe_owed: false,
            walk,
            in_flight: None,
            frame_sent: None,
            continuous_supported: false,
            fence_supported: false,
            eds_supported: false,
            desktop_size_supported: false,
            version_answered: false,
            cursor_supported: false,
            alpha_cursor: false,
            announce_cursor: false,
            density: false,
            outputs: false,
            audio_supported: false,
            announce_audio: false,
            audio_format: AudioFormat::DEFAULT,
            audio_codec: Codec::Flac,
            audio_bitrate: None,
            audio: None,
            camera_supported: false,
            camera: None,
            microphone_supported: false,
            microphone: None,
            clipboard: None,
            clipboard_answers: VecDeque::new(),
            continuous: false,
            pending: None,
            seen: 0,
            known_size,
            fence_outstanding: false,
            fence_seq: 0,
            announce_eds: false,
            events,
            frames,
            scratch: Vec::new(),
            out: Vec::new(),
        }
    }

    async fn pump(&mut self, mut reader: Reader, mut writer: Writer) -> anyhow::Result<()> {
        let mut inbuf: Vec<u8> = Vec::with_capacity(4096);
        loop {
            self.flush_audio(&mut writer).await?;
            self.maybe_update(&mut writer).await?;
            let frame_at = self.frame_at();
            let tick_at = self.tick_at();
            let settle_at = self.settle_at();
            let beat_at = self.beat_at(&writer);
            tokio::select! {
                read = reader.read_buf(&mut inbuf) => {
                    let n = read.context("reading from the client")?;
                    if n == 0 {
                        return Ok(());
                    }
                    let mut consumed = 0;
                    while let Some((message, used)) = msg::parse(&inbuf[consumed..])? {
                        consumed += used;
                        self.handle(message, &mut writer).await?;
                    }
                    inbuf.drain(..consumed);
                }
                changed = self.frames.changed() => {
                    if changed.is_err() {
                        anyhow::bail!("the framebuffer is gone");
                    }
                }
                event = self.events.recv() => match event {
                    Ok(event) => self.handle_event(event, &mut writer).await?,
                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        warn!("client {}: missed {n} events", self.id.0);
                        // A cursor change may have been among them, and the
                        // image is read when it is sent, so sending it again is
                        // never wrong.
                        if self.cursor_supported {
                            self.announce_cursor = true;
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => anyhow::bail!("the compositor thread is gone"),
                },
                // The oldest provide's answer, once the compositor has decided it.
                taken = next_clipboard_answer(&mut self.clipboard_answers) => {
                    self.clipboard_answers.pop_front();
                    self.answer_clipboard(&mut writer, taken).await?;
                }
                // The slowed frame's turn: the top of the loop sends it.
                () = until(frame_at) => {}
                // The tiles picture's tick: the top of the loop sends what it owes.
                () = until(tick_at) => {}
                // The video stream's settle frame: the top of the loop sends it.
                () = until(settle_at) => {}
                // Nothing has gone to the client for the beat's interval.
                () = until(beat_at) => writer.send(&beat::beat()).await?,
                // Woken to drain the capture at the top of the loop.
                () = audio_ready(&self.audio) => {}
                signal = camera_signal(&mut self.camera) => self.send_camera_signal(signal, &mut writer).await?,
                signal = microphone_signal(&mut self.microphone) => match signal {
                    MicrophoneSignal::Start => writer.send(&microphone_start(crate::microphone::FORMAT)).await?,
                    MicrophoneSignal::Stop => writer.send(&microphone_stop()).await?,
                },
            }
        }
    }

    /// When the client is owed a beat: [`beat::INTERVAL`] after the last
    /// message it was sent, so that a still desktop's connection is never
    /// silent for longer and a client can tell it from a daemon that has
    /// stopped. Never, for a client whose list carried no protocol version:
    /// one of standard RFB, which reads the beat's type as an error.
    fn beat_at(&self, writer: &Writer) -> Option<Instant> {
        self.version_answered.then(|| writer.sent + beat::INTERVAL)
    }

    /// Plug the client's microphone, replacing one already plugged. A microphone
    /// that cannot be made is logged and leaves the client without one, not
    /// without a desktop; the client is then never asked to start it.
    async fn plug_microphone(&mut self) -> anyhow::Result<()> {
        self.unplug_microphone().await?;
        let id = self.id;
        match tokio::task::spawn_blocking(move || Microphone::plug(id))
            .await
            .context("the microphone thread did not start")?
        {
            Ok(microphone) => self.microphone = Some(microphone),
            Err(e) => warn!(
                "client {}: the microphone could not be plugged: {e:#}",
                self.id.0
            ),
        }
        Ok(())
    }

    /// Unplug the client's microphone, if one is plugged.
    async fn unplug_microphone(&mut self) -> anyhow::Result<()> {
        if let Some(microphone) = self.microphone.take() {
            // Unplugging joins PipeWire's thread, which is a blocking wait.
            tokio::task::spawn_blocking(move || drop(microphone))
                .await
                .context("the microphone thread did not stop")?;
        }
        Ok(())
    }

    /// Tell the client what the desktop decided about its camera. A camera that
    /// failed is told to stop, so the client encodes nothing more for it, and
    /// unplugged.
    async fn send_camera_signal(
        &mut self,
        signal: CameraSignal,
        writer: &mut Writer,
    ) -> anyhow::Result<()> {
        let Some(camera) = &self.camera else {
            return Ok(());
        };
        match signal {
            CameraSignal::Start => writer.send(&camera_start(camera.format)).await?,
            CameraSignal::Stop => writer.send(&camera_stop()).await?,
            CameraSignal::Keyframe => writer.send(&camera_keyframe()).await?,
            CameraSignal::Failed => {
                writer.send(&camera_stop()).await?;
                self.unplug_camera().await?;
            }
        }
        Ok(())
    }

    /// Plug the client's camera, replacing one already plugged. A camera that
    /// cannot be made is logged and leaves the client without one, not without
    /// a desktop; the client is then never asked to start it.
    async fn plug_camera(&mut self, format: CameraFormat) -> anyhow::Result<()> {
        self.unplug_camera().await?;
        let id = self.id;
        match tokio::task::spawn_blocking(move || Camera::plug(id, format))
            .await
            .context("the camera thread did not start")?
        {
            Ok(camera) => self.camera = Some(camera),
            Err(e) => warn!(
                "client {}: the camera could not be plugged: {e:#}",
                self.id.0
            ),
        }
        Ok(())
    }

    /// Unplug the client's camera, if one is plugged.
    async fn unplug_camera(&mut self) -> anyhow::Result<()> {
        if let Some(camera) = self.camera.take() {
            // Unplugging joins PipeWire's thread, which is a blocking wait.
            tokio::task::spawn_blocking(move || drop(camera))
                .await
                .context("the camera thread did not stop")?;
        }
        Ok(())
    }

    /// Send every frame the capture has queued.
    async fn flush_audio(&mut self, writer: &mut Writer) -> anyhow::Result<()> {
        while let Some(frame) = self.audio.as_ref().and_then(Capture::take) {
            writer.send(&frame).await.context("writing audio")?;
        }
        Ok(())
    }

    /// Open the capture in the client's format and codec and say so. A capture that
    /// cannot be opened is logged and leaves the client without sound, not
    /// without a desktop.
    async fn start_audio(&mut self, writer: &mut Writer) -> anyhow::Result<()> {
        let (id, codec, format, bitrate) = (
            self.id,
            self.audio_codec,
            self.audio_format,
            self.audio_bitrate,
        );
        match tokio::task::spawn_blocking(move || Capture::start(id, codec, format, bitrate))
            .await
            .context("the audio thread did not start")?
        {
            Ok(capture) => {
                self.audio = Some(capture);
                writer.send(&audio_begin()).await?;
            }
            Err(e) => warn!("client {}: audio could not be captured: {e:#}", self.id.0),
        }
        Ok(())
    }

    /// Close the capture, if one is open, and say so.
    async fn stop_audio(&mut self, writer: &mut Writer) -> anyhow::Result<()> {
        if let Some(capture) = self.audio.take() {
            // Closing joins PipeWire's thread, which is a blocking wait.
            tokio::task::spawn_blocking(move || drop(capture))
                .await
                .context("the audio thread did not stop")?;
            writer.send(&audio_end()).await?;
            info!("client {}: audio stopped", self.id.0);
        }
        Ok(())
    }

    /// Close a running capture and open it again as the client now asks for
    /// it, with the speaker held across, so the desktop keeps playing into it
    /// rather than on the host between the two captures.
    async fn restart_audio(&mut self, writer: &mut Writer) -> anyhow::Result<()> {
        if self.audio.is_none() {
            return Ok(());
        }
        let speaker = tokio::task::spawn_blocking(Lease::take)
            .await
            .context("the speaker thread did not start")??;
        let restarted = async {
            self.stop_audio(writer).await?;
            self.start_audio(writer).await
        }
        .await;
        // The last hold, when the new capture did not start, joins the
        // speaker's thread.
        tokio::task::spawn_blocking(move || drop(speaker))
            .await
            .context("the speaker thread did not stop")?;
        restarted
    }

    async fn handle(&mut self, message: ClientMsg, writer: &mut Writer) -> anyhow::Result<()> {
        match message {
            ClientMsg::SetPixelFormat(format) => {
                format.check().map_err(|e| {
                    anyhow::anyhow!("the client's pixel format cannot be produced: {e}")
                })?;
                debug!("client {}: pixel format {format:?}", self.id.0);
                self.format = format;
            }
            ClientMsg::SetEncodings(encodings) => {
                // Ahead of everything: the private encodings below are this
                // version's, and a client of another reads none of them alike.
                // Its first answer goes before anything else is sent, so that
                // the client reads it first, and a client of another version
                // is told this one's before the connection closes.
                let listed = version::listed(&encodings)
                    .context("reading the protocol version the client lists")?;
                if let Some(listed) = listed {
                    if !self.version_answered {
                        self.version_answered = true;
                        writer.send(&version::answer(PROTOCOL_VERSION)).await?;
                    }
                    anyhow::ensure!(
                        listed == PROTOCOL_VERSION,
                        "client {} speaks wlshare protocol {listed}, and this daemon {PROTOCOL_VERSION}",
                        self.id.0
                    );
                }
                let has = |e: i32| encodings.contains(&e);
                anyhow::ensure!(
                    has(ENCODING_CURSOR),
                    "client {} did not advertise the required RFB Cursor pseudo-encoding",
                    self.id.0
                );
                self.cursor_supported = true;
                self.alpha_cursor = has(ENCODING_CURSOR_WITH_ALPHA);
                self.announce_cursor = true;
                self.use_zrle = has(ENCODING_ZRLE);
                if self.use_zrle && self.zrle.is_none() {
                    self.zrle = Some(ZrleEncoder::default());
                }
                let picture = VideoPicture::listed(&encodings);
                let video = picture.is_some();
                // The same encoding asking for another picture is another
                // stream.
                let recoded =
                    self.use_video && picture.is_some_and(|picture| picture != self.video_picture);
                if let Some(picture) = picture.filter(|_| !self.use_video || recoded) {
                    // HEVC is asked of an agent that may code it alone: one
                    // coding by its hardware, as only a Mac's does.
                    let agent_hevc = matches!(
                        &*self.config.h264,
                        crate::h264::Encoder::Remote(agent) if agent.prefers_hardware()
                    );
                    info!(
                        "client {}: asked for video, {} up to quality {}, walked by its lag",
                        self.id.0,
                        match picture {
                            VideoPicture::Yuv420 => "H.264",
                            VideoPicture::Yuv444 { hevc } if !hevc || !agent_hevc =>
                                "the picture at 4:4:4, in three planes of H.264",
                            VideoPicture::Yuv444 { .. } =>
                                "the picture at 4:4:4, in HEVC where the encoding agent codes it and three planes of H.264 otherwise",
                        },
                        crate::rfb::QUALITY
                    );
                    self.video_picture = picture;
                }
                if video && (!self.use_video || self.use_tiles || recoded) {
                    // The walk was the tiles picture's, where that was listed,
                    // or the other codec's stream's.
                    self.walk = QualityWalk::new(crate::rfb::QUALITY, self.config.capture);
                }
                if recoded {
                    // The encoder is made again at the next frame, whose
                    // stream starts at a keyframe.
                    self.video = None;
                } else if video && !self.use_video {
                    // A decoder that has seen nothing of this stream starts at a keyframe.
                    self.keyframe_owed = true;
                } else if !video && self.use_video {
                    // What the client holds is the stream's lossy picture, and
                    // damage alone would leave most of it on the screen.
                    self.video = None;
                    self.seen = 0;
                }
                self.use_video = video;
                // Fatal beside the video: no client sends such a list.
                let listed = TilesPicture::listed(&encodings)
                    .context("reading the tiles picture the client lists")?;
                if let Some(picture) = listed {
                    let changed = !self.use_tiles || picture != self.tiles_picture;
                    if changed {
                        match picture {
                            TilesPicture::Held => info!(
                                "client {}: asked for tiles at quality {}, held there, H.264 by {}",
                                self.id.0,
                                crate::rfb::QUALITY,
                                self.config.h264.name()
                            ),
                            TilesPicture::Lossless => info!(
                                "client {}: asked for lossless tiles, their frames walked by its lag",
                                self.id.0
                            ),
                        }
                    }
                    if !self.use_tiles && self.config.capture_frames.is_some() {
                        info!(
                            "client {}: the tiles picture is not captured: a capture is the video stream's",
                            self.id.0
                        );
                    }
                    if !self.use_tiles {
                        self.tiles = None;
                        self.seen = 0;
                        // The walk was the video stream's, whose dial the
                        // tiles picture is not coded at, or none's.
                        self.walk = QualityWalk::tiles(self.config.capture);
                    } else if picture != self.tiles_picture {
                        // A new picture: what the client holds was coded against the old one, so it
                        // starts over whole at the next update, whether or not
                        // the desktop changed, every live stream ended first.
                        if let Some(encoder) = &mut self.tiles {
                            encoder.set_picture(tiles_picture(&self.config.h264, picture)?);
                        }
                        self.seen = 0;
                    }
                    self.tiles_picture = picture;
                } else if self.use_tiles {
                    // What the client holds may be a stream's lossy picture
                    // where something moved, and its streams are over.
                    self.tiles = None;
                    self.seen = 0;
                }
                self.use_tiles = listed.is_some();
                if !self.use_video && !self.use_tiles && !self.use_zrle && !has(ENCODING_RAW) {
                    warn!(
                        "client {}: lists neither video, tiles, ZRLE nor Raw; sending Raw",
                        self.id.0
                    );
                }
                let announced_continuous =
                    !self.continuous_supported && has(ENCODING_CONTINUOUS_UPDATES);
                self.continuous_supported |= has(ENCODING_CONTINUOUS_UPDATES);
                self.fence_supported = has(ENCODING_FENCE);
                if !self.eds_supported && has(ENCODING_EXTENDED_DESKTOP_SIZE) {
                    self.announce_eds = true;
                }
                self.eds_supported = has(ENCODING_EXTENDED_DESKTOP_SIZE);
                self.desktop_size_supported = has(ENCODING_DESKTOP_SIZE);
                let density = has(ENCODING_DENSITY);
                if density && !self.density {
                    info!("client {}: asked for density reports", self.id.0);
                }
                self.density = density;
                let outputs = has(ENCODING_OUTPUTS);
                if outputs && !self.outputs {
                    info!("client {}: asked for the output list", self.id.0);
                }
                self.outputs = outputs;
                let audio = has(ENCODING_AUDIO);
                if audio && !self.audio_supported {
                    info!("client {}: asked for audio", self.id.0);
                    self.announce_audio = true;
                }
                self.audio_supported = audio;
                if !audio {
                    // A list without the extension withdraws it: nothing more is
                    // announced, and a running stream ends.
                    self.announce_audio = false;
                    self.stop_audio(writer).await?;
                }
                let codec = Codec::listed(&encodings);
                if audio && codec != self.audio_codec {
                    info!("client {}: asked for the sound as {codec:?}", self.id.0);
                }
                // A codec changed while the stream runs restarts it in the new
                // one, between an end and a begin.
                let recode = audio && codec != self.audio_codec;
                self.audio_codec = codec;
                if recode {
                    self.restart_audio(writer).await?;
                }
                let camera = has(ENCODING_CAMERA);
                if camera && !self.camera_supported {
                    info!("client {}: offers a camera", self.id.0);
                }
                self.camera_supported = camera;
                let microphone = has(ENCODING_MICROPHONE);
                if microphone && !self.microphone_supported {
                    info!("client {}: offers a microphone", self.id.0);
                }
                self.microphone_supported = microphone;
                let listed_clipboard = has(clipboard::ENCODING);
                if listed_clipboard && self.clipboard.is_none() {
                    info!("client {}: shares the clipboard", self.id.0);
                }
                self.clipboard = match listed_clipboard {
                    true => Some(self.clipboard.unwrap_or(Caps::CLIENT_DEFAULT)),
                    false => None,
                };
                debug!(
                    "client {}: encodings {encodings:?}; cursor={} alpha_cursor={} video={} tiles={} zrle={} continuous={} fence={} eds={} density={} outputs={} audio={} camera={} microphone={} clipboard={}",
                    self.id.0,
                    self.cursor_supported,
                    self.alpha_cursor,
                    self.use_video,
                    self.use_tiles,
                    self.use_zrle,
                    self.continuous_supported,
                    self.fence_supported,
                    self.eds_supported,
                    self.density,
                    self.outputs,
                    self.audio_supported,
                    self.camera_supported,
                    self.microphone_supported,
                    self.clipboard.is_some()
                );
                if announced_continuous {
                    // The only way support is ever announced.
                    writer.send(&msg::end_of_continuous_updates()).await?;
                }
                if self.density {
                    // Every SetEncodings that lists the extension is answered.
                    self.send_geometry(writer).await?;
                }
                if self.outputs {
                    // Likewise: the answer is how support is announced.
                    self.send_outputs(writer).await?;
                }
                if self.camera_supported {
                    // And for the camera.
                    writer.send(&camera_available()).await?;
                }
                if self.microphone_supported {
                    // And for the microphone.
                    writer.send(&microphone_available()).await?;
                }
                if self.clipboard.is_some() {
                    // The extension requires it of every SetEncodings listing it.
                    writer
                        .send(&msg::server_extended_cut_text(&clipboard::caps(
                            &Caps::WLSHARE,
                        )))
                        .await?;
                }
            }
            ClientMsg::FramebufferUpdateRequest { incremental, .. } => {
                anyhow::ensure!(
                    self.cursor_supported,
                    "client {} requested a framebuffer before advertising the required RFB Cursor pseudo-encoding",
                    self.id.0
                );
                self.pending = Some(match self.pending {
                    Some(false) => false,
                    _ => incremental,
                });
            }
            ClientMsg::KeyEvent { down, keysym } => self.shared.command(Command::Key {
                client: self.id,
                keysym,
                down,
            }),
            ClientMsg::PointerEvent { buttons, x, y } => self.shared.command(Command::Pointer {
                client: self.id,
                buttons,
                x: x.into(),
                y: y.into(),
                across: false,
            }),
            ClientMsg::Pointer { buttons, x, y } => self.shared.command(Command::Pointer {
                client: self.id,
                buttons,
                x,
                y,
                across: true,
            }),
            ClientMsg::Scroll { dx, dy } => self.shared.command(Command::Scroll {
                client: self.id,
                dx,
                dy,
            }),
            // Without the tiles picture there is no record of a cache to forget.
            // A client whose cache is gone holds nothing else to draw an update
            // on either, so the next is the picture whole, whether the request
            // it sends after comes in the same read or not: no update of damage
            // goes between the two.
            ClientMsg::CacheEmpty => {
                if let Some(encoder) = &mut self.tiles {
                    debug!("client {}: its cache of tiles is empty", self.id.0);
                    encoder.forget_cache();
                    self.seen = 0;
                }
            }
            ClientMsg::CutText(_) => debug!(
                "client {}: latin-1 cut text, which is not spoken here; ignored",
                self.id.0
            ),
            ClientMsg::ExtendedCutText(body) => self.handle_clipboard(&body, writer).await?,
            ClientMsg::EnableContinuousUpdates { enable, .. } => {
                self.continuous = enable && self.continuous_supported;
                if !enable {
                    writer.send(&msg::end_of_continuous_updates()).await?;
                }
                debug!(
                    "client {}: continuous updates {}",
                    self.id.0,
                    if self.continuous { "on" } else { "off" }
                );
            }
            ClientMsg::Fence { flags, payload } => {
                if flags & msg::FENCE_REQUEST != 0 {
                    // The client's own fence: nothing is reordered here, so every
                    // flag it asks for holds, and the echo is the whole answer.
                    let echo = flags
                        & (msg::FENCE_BLOCK_BEFORE | msg::FENCE_BLOCK_AFTER | msg::FENCE_SYNC_NEXT);
                    writer.send(&msg::fence(echo, &payload)).await?;
                } else {
                    self.fence_outstanding = false;
                    if let Some((sent, blocked, verdict)) = self.in_flight.take() {
                        let now = Instant::now();
                        let delivery = now.saturating_duration_since(sent);
                        let moved = self.walk.fenced(delivery, blocked, verdict, now);
                        if moved.is_some() {
                            debug!(
                                "client {}: the frame before took {}ms to deliver",
                                self.id.0,
                                delivery.as_millis()
                            );
                        }
                        self.follow_walk(moved);
                    }
                }
            }
            ClientMsg::SetDesktopSize {
                width,
                height,
                screens,
            } => {
                if !self.eds_supported {
                    warn!(
                        "client {}: SetDesktopSize without ExtendedDesktopSize; ignored",
                        self.id.0
                    );
                    return Ok(());
                }
                let current = {
                    let fb = self.shared.desks[self.desk].framebuffer.lock().unwrap();
                    (fb.width, fb.height)
                };
                if screens.len() != 1 || width == 0 || height == 0 {
                    return self
                        .send_eds(
                            writer,
                            msg::EDS_REASON_THIS_CLIENT,
                            msg::EDS_STATUS_INVALID_LAYOUT,
                            current,
                        )
                        .await;
                }
                if (width, height) == current {
                    return self
                        .send_eds(
                            writer,
                            msg::EDS_REASON_THIS_CLIENT,
                            msg::EDS_STATUS_OK,
                            current,
                        )
                        .await;
                }
                self.shared.command(Command::Resize {
                    client: self.id,
                    width,
                    height,
                });
            }
            ClientMsg::ClientDensity {
                width,
                height,
                fixed,
            } => {
                if !self.density {
                    debug!(
                        "client {}: a density declaration without the extension; ignored",
                        self.id.0
                    );
                    return Ok(());
                }
                let scale = from_fixed(fixed);
                info!(
                    "client {}: declares a display density of {scale:.2} for {width}x{height} pixels",
                    self.id.0
                );
                if !(0.5..=8.0).contains(&scale) {
                    warn!(
                        "client {}: density {scale:.2} is out of range; reporting the output as it is",
                        self.id.0
                    );
                    return self.send_geometry(writer).await;
                }
                if width == 0 || height == 0 {
                    warn!(
                        "client {}: a declaration of {width}x{height} pixels; reporting the output as it is",
                        self.id.0
                    );
                    return self.send_geometry(writer).await;
                }
                if !self.eds_supported {
                    // The resize could not be told to it, as a SetDesktopSize's
                    // could not.
                    warn!(
                        "client {}: a density declaration without ExtendedDesktopSize; reporting the output as it is",
                        self.id.0
                    );
                    return self.send_geometry(writer).await;
                }
                self.shared.command(Command::Declare {
                    client: self.id,
                    width,
                    height,
                    scale,
                });
            }
            ClientMsg::SelectOutput { id } => {
                if !self.outputs {
                    debug!(
                        "client {}: an output selection without the extension; ignored",
                        self.id.0
                    );
                    return Ok(());
                }
                info!("client {}: asks for output {id}", self.id.0);
                self.shared.command(Command::SelectOutput {
                    client: self.id,
                    id,
                });
            }
            ClientMsg::VirtualDisplays { count } => {
                if !self.outputs {
                    debug!(
                        "client {}: a virtual displays request without the extension; ignored",
                        self.id.0
                    );
                    return Ok(());
                }
                info!(
                    "client {}: asks for {count} virtual display{}",
                    self.id.0,
                    if count == 1 { "" } else { "s" }
                );
                self.shared.command(Command::VirtualDisplays {
                    client: self.id,
                    count,
                });
            }
            ClientMsg::AudioEnable => {
                if !self.audio_supported {
                    warn!(
                        "client {}: enables audio without the extension; ignored",
                        self.id.0
                    );
                } else if self.audio.is_none() {
                    self.start_audio(writer).await?;
                }
            }
            ClientMsg::AudioDisable => {
                if !self.audio_supported {
                    warn!(
                        "client {}: disables audio without the extension; ignored",
                        self.id.0
                    );
                } else {
                    self.stop_audio(writer).await?;
                }
            }
            ClientMsg::AudioFormat(format) => {
                if !self.audio_supported {
                    warn!(
                        "client {}: sets an audio format without the extension; ignored",
                        self.id.0
                    );
                    return Ok(());
                }
                debug!(
                    "client {}: wants audio as {:?} x{} at {} Hz",
                    self.id.0, format.sample, format.channels, format.frequency
                );
                self.audio_format = format;
                // A format set while the stream runs restarts it in the new one.
                self.restart_audio(writer).await?;
            }
            ClientMsg::AudioBitrate(bitrate) => {
                if !self.audio_supported {
                    warn!(
                        "client {}: sets an audio bitrate without the extension; ignored",
                        self.id.0
                    );
                    return Ok(());
                }
                debug!("client {}: wants Opus at {bitrate} bit/s", self.id.0);
                self.audio_bitrate = Some(bitrate);
                // A running stream moves to it with no restart: every Opus
                // packet states its own coding.
                if let Some(capture) = &self.audio {
                    capture.set_bitrate(bitrate);
                }
            }
            ClientMsg::CameraPlug(format) => {
                if !self.camera_supported {
                    warn!(
                        "client {}: plugs a camera without the extension; ignored",
                        self.id.0
                    );
                    return Ok(());
                }
                self.plug_camera(format).await?;
            }
            ClientMsg::CameraUnplug => self.unplug_camera().await?,
            ClientMsg::CameraSample { keyframe, data } => match &mut self.camera {
                Some(camera) => camera.sample(data, keyframe),
                // Samples already on the wire when the camera went.
                None => debug!(
                    "client {}: a camera sample with no camera plugged; dropped",
                    self.id.0
                ),
            },
            ClientMsg::MicrophonePlug => {
                if !self.microphone_supported {
                    warn!(
                        "client {}: plugs a microphone without the extension; ignored",
                        self.id.0
                    );
                    return Ok(());
                }
                self.plug_microphone().await?;
            }
            ClientMsg::MicrophoneUnplug => self.unplug_microphone().await?,
            ClientMsg::MicrophoneSample(pcm) => {
                // The format is the one every start names, so a length that is not
                // whole frames of it is a client that means something else.
                let frame = crate::microphone::FORMAT.frame_bytes();
                anyhow::ensure!(
                    pcm.len().is_multiple_of(frame),
                    "client {} sent {} bytes of microphone samples, not whole {frame}-byte frames",
                    self.id.0,
                    pcm.len()
                );
                match &self.microphone {
                    Some(microphone) => microphone.sample(&pcm),
                    // Samples already on the wire when the microphone went.
                    None => debug!(
                        "client {}: microphone samples with no microphone plugged; dropped",
                        self.id.0
                    ),
                }
            }
        }
        Ok(())
    }

    async fn handle_event(&mut self, event: Event, writer: &mut Writer) -> anyhow::Result<()> {
        match event {
            Event::Geometry { desk, to } => {
                if desk == self.desk && to.is_none_or(|c| c == self.id) && self.density {
                    self.send_geometry(writer).await?;
                }
            }
            Event::ResizeRefused { client, status } => {
                if client == self.id && self.eds_supported {
                    let current = {
                        let fb = self.shared.desks[self.desk].framebuffer.lock().unwrap();
                        (fb.width, fb.height)
                    };
                    self.send_eds(writer, msg::EDS_REASON_THIS_CLIENT, status, current)
                        .await?;
                }
            }
            Event::Outputs => {
                if self.outputs {
                    self.send_outputs(writer).await?;
                }
            }
            Event::Clipboard => self.announce_clipboard(writer).await?,
            Event::Cursor { desk } => {
                // Not before SetEncodings: that is when it is owed anyway.
                if desk == self.desk && self.cursor_supported {
                    self.announce_cursor = true;
                }
            }
        }
        Ok(())
    }

    /// One of the client's Extended Clipboard messages. One that cannot be read
    /// is dropped rather than the connection: it was framed, and is consumed.
    async fn handle_clipboard(&mut self, body: &[u8], writer: &mut Writer) -> anyhow::Result<()> {
        let parsed = clipboard::parse(body);
        // A provide is answered even where it is not taken for being unreadable,
        // or sent without listing the extension: an answer is owed for every one.
        let provide = matches!(
            parsed,
            Ok(ClipboardMessage::Provide { .. })
                | Err(ClipboardError::Inflate(_)
                    | ClipboardError::ShortProvide
                    | ClipboardError::TooLong(_))
        );
        let Some(caps) = self.clipboard else {
            debug!(
                "client {}: an extended cut text without listing the extension; ignored",
                self.id.0
            );
            if provide {
                self.refuse_provide();
            }
            return Ok(());
        };
        let message = match parsed {
            Ok(message) => message,
            Err(e) => {
                warn!("client {}: {e}; ignored", self.id.0);
                if provide {
                    self.refuse_provide();
                }
                return Ok(());
            }
        };
        match message {
            ClipboardMessage::Caps(theirs) => {
                debug!("client {}: clipboard caps {theirs:?}", self.id.0);
                self.clipboard = Some(theirs);
            }
            // A notify of nothing is the client's clipboard emptied or holding
            // what is not text; the desktop's is left as it is.
            ClipboardMessage::Notify { formats } => {
                if formats & clipboard::FORMAT_TEXT != 0 && caps.takes(clipboard::ACTION_REQUEST) {
                    writer
                        .send(&msg::server_extended_cut_text(&clipboard::request()))
                        .await?;
                }
            }
            ClipboardMessage::Provide { text: Some(text) } => {
                debug!(
                    "client {}: {} bytes for the clipboard",
                    self.id.0,
                    text.len()
                );
                let (answer, answered) = oneshot::channel();
                self.clipboard_answers.push_back(answered);
                self.shared.command(Command::SetClipboard {
                    client: self.id,
                    text,
                    answer,
                });
            }
            ClipboardMessage::Provide { text: None } => {
                debug!("client {}: a clipboard with no text; ignored", self.id.0);
                self.refuse_provide();
            }
            ClipboardMessage::Request { formats } => {
                if formats & clipboard::FORMAT_TEXT != 0 && caps.takes(clipboard::ACTION_PROVIDE) {
                    let text = self.shared.clipboard();
                    match clipboard::provide(&text) {
                        Ok(body) => writer.send(&msg::server_extended_cut_text(&body)).await?,
                        Err(e) => warn!("client {}: the clipboard is not sent: {e}", self.id.0),
                    }
                }
            }
            ClipboardMessage::Peek => {
                if caps.takes(clipboard::ACTION_NOTIFY) {
                    let has_text = !self.shared.clipboard().is_empty();
                    writer
                        .send(&msg::server_extended_cut_text(&clipboard::notify(has_text)))
                        .await?;
                }
            }
        }
        Ok(())
    }

    /// Owe the client a provide's answer, not taken, behind any provide still
    /// waiting on the compositor.
    fn refuse_provide(&mut self) {
        let (answer, answered) = oneshot::channel();
        let _ = answer.send(false);
        self.clipboard_answers.push_back(answered);
    }

    /// Answer the client's oldest unanswered provide, where it speaks the
    /// protocol version: a client of standard RFB reads the type as an error.
    async fn answer_clipboard(&mut self, writer: &mut Writer, taken: bool) -> anyhow::Result<()> {
        if self.version_answered {
            debug!("client {}: clipboard taken: {taken}", self.id.0);
            writer
                .send(&wlshare_proto::clipboard::answer(taken))
                .await?;
        }
        Ok(())
    }

    /// Tell the client the desktop's clipboard changed: a notify, or — to a
    /// client that takes no notify — the text itself, if it takes that unasked.
    async fn announce_clipboard(&mut self, writer: &mut Writer) -> anyhow::Result<()> {
        let Some(caps) = self.clipboard else {
            return Ok(());
        };
        let text = self.shared.clipboard();
        if caps.takes(clipboard::ACTION_NOTIFY) {
            writer
                .send(&msg::server_extended_cut_text(&clipboard::notify(
                    !text.is_empty(),
                )))
                .await?;
        } else if caps.takes(clipboard::ACTION_PROVIDE)
            && caps.takes_text()
            && !text.is_empty()
            && caps
                .text_size
                .is_some_and(|size| text.len() <= size as usize)
            && let Ok(body) = clipboard::provide(&text)
        {
            writer.send(&msg::server_extended_cut_text(&body)).await?;
        }
        Ok(())
    }

    async fn send_geometry(&mut self, writer: &mut Writer) -> anyhow::Result<()> {
        let g = self.shared.desks[self.desk].geometry();
        debug!(
            "client {}: reporting {}x{} at scale {:.2}",
            self.id.0, g.width, g.height, g.scale
        );
        writer
            .send(&output_scale(g.width, g.height, g.scale))
            .await?;
        Ok(())
    }

    async fn send_outputs(&mut self, writer: &mut Writer) -> anyhow::Result<()> {
        let displays = self.shared.displays();
        let active = displays.active[self.desk];
        debug!(
            "client {}: listing {} outputs, sharing id {active}",
            self.id.0,
            displays.entries.len()
        );
        writer
            .send(&output_list(
                active,
                self.shared.most_virtual_displays,
                &displays.entries,
            ))
            .await?;
        Ok(())
    }

    /// One ExtendedDesktopSize rectangle as its own update.
    async fn send_eds(
        &mut self,
        writer: &mut Writer,
        reason: u16,
        status: u16,
        size: (u16, u16),
    ) -> anyhow::Result<()> {
        let mut update = msg::update_header(1).to_vec();
        update.extend_from_slice(&msg::extended_desktop_size_rect(
            reason,
            status,
            size.0,
            size.1,
            &[Screen::whole(size.0, size.1)],
        ));
        writer.send(&update).await?;
        Ok(())
    }

    /// Send pixels if the client wants some and something has changed.
    async fn maybe_update(&mut self, writer: &mut Writer) -> anyhow::Result<()> {
        let wants = self.continuous || self.pending.is_some();
        if !wants || self.fence_outstanding {
            return Ok(());
        }
        // The cursor, ExtendedDesktopSize and audio announcements are updates like any
        // other, so they wait for a request. Each is sent as its own update
        // ahead of the pixels; when there are none to send they are the
        // request's whole answer.
        let announced = self.announce_cursor || self.announce_eds || self.announce_audio;
        if self.announce_cursor {
            self.announce_cursor = false;
            let image = self.shared.desks[self.desk].cursor();
            let mut update = msg::update_header(1).to_vec();
            if self.alpha_cursor {
                update.extend_from_slice(&alpha_cursor_rect(image.as_deref()));
            } else {
                update.extend_from_slice(&cursor_rect(&self.format, image.as_deref()));
            }
            writer.send(&update).await?;
        }
        if self.announce_eds {
            self.announce_eds = false;
            let size = self.known_size;
            self.send_eds(writer, msg::EDS_REASON_SERVER, msg::EDS_STATUS_OK, size)
                .await?;
        }
        if self.announce_audio {
            self.announce_audio = false;
            let mut update = msg::update_header(1).to_vec();
            update.extend_from_slice(&audio_rect());
            writer.send(&update).await?;
        }
        let answered = |this: &mut Self| {
            if announced {
                this.pending = None;
            }
        };
        // A slowed link's frame waits for its turn; the announcements above do
        // not, since none of them is a frame, and neither does a desktop that
        // changed size, whose frame carries the geometry the client is drawing
        // everything else against. A cursor or a resize a quarter of a second
        // late is the one lag the walk is not there to add.
        let resized = {
            let fb = self.shared.desks[self.desk].framebuffer.lock().unwrap();
            fb.painted && (fb.width, fb.height) != self.known_size
        };
        if !resized && self.frame_at().is_some() {
            answered(self);
            return Ok(());
        }

        // A framebuffer with nothing in it ends the tiles picture's streams,
        // whose ends are owed now rather than with the picture that fills it.
        if self.use_tiles
            && !self.shared.desks[self.desk]
                .framebuffer
                .lock()
                .unwrap()
                .painted
        {
            if let Some(encoder) = &mut self.tiles {
                encoder.forget();
            }
            if self.tiles.as_ref().is_some_and(TilesEncoder::owed) {
                let generation = self.seen;
                return self.send_tiles(writer, generation, answered).await;
            }
            answered(self);
            return Ok(());
        }

        // Under the lock: decide, and take the pixels: read into the video
        // stream's planes, or copied out for the other encodings. Encoding
        // happens after.
        let mut pieces: Vec<Piece> = Vec::new();
        let mut resized = None;
        let generation;
        let size;
        let full;
        // Where a video frame's picture changed, or `None` for a whole one.
        let changed: Option<Vec<crate::rfb::Rect>>;
        // The video stream is owed a settle frame and its time has come.
        let settling;
        {
            // A video stream is made for the desktop's size with the lock let
            // go, since opening an encoder takes the compositor's time while
            // it waits on the lock; the desktop is then looked at again, which
            // may have changed size meanwhile. A stream made is owed its IDR
            // until one is sent, which may not be this time: the desktop may
            // be unpainted by then.
            // The scale the output is drawn at, for the tiles' regions, read
            // before the framebuffer's lock and never under it.
            let scale = self.shared.desks[self.desk].geometry().scale;
            let fb = loop {
                let fb = self.shared.desks[self.desk].framebuffer.lock().unwrap();
                let (width, height) = (fb.width, fb.height);
                if self.use_tiles {
                    // A framebuffer with nothing in it yet — a new size, another
                    // output — starts the picture over: every stream the client
                    // holds is owed its end, and the picture is sent again whole
                    // once there is one. At a new size the encoder is made again
                    // below and its streams end unannounced, since the client is
                    // told the size first.
                    if !fb.painted {
                        if let Some(encoder) = &mut self.tiles {
                            encoder.forget();
                        }
                        break fb;
                    }
                    if self
                        .tiles
                        .as_ref()
                        .is_some_and(|encoder| encoder.size() == (width, height))
                    {
                        break fb;
                    }
                    drop(fb);
                    let picture = tiles_picture(&self.config.h264, self.tiles_picture)?;
                    let mut encoder =
                        TilesEncoder::new(width, height, picture).with_context(|| {
                            format!("starting the tiles picture of a {width}x{height} desktop")
                        })?;
                    encoder.set_debug(self.config.motion_debug);
                    // The client keeps its cache of tiles through the new
                    // size, and so does the record of it.
                    if let Some(old) = self.tiles.take() {
                        encoder.keep_cache(old);
                    }
                    self.tiles = Some(encoder);
                    continue;
                }
                if !self.use_video
                    || !fb.painted
                    || self
                        .video
                        .as_ref()
                        .is_some_and(|encoder| encoder.size() == (width, height))
                {
                    break fb;
                }
                drop(fb);
                self.restart_video(width, height)?;
            };
            if !fb.painted {
                drop(fb);
                // No picture, so none to settle: the frame that paints the
                // desktop owes its own.
                if let Some(video) = &mut self.video {
                    video.settled();
                }
                answered(self);
                return Ok(());
            }
            size = (fb.width, fb.height);
            generation = fb.generation;
            if size != self.known_size {
                resized = Some(fb.resize_origin);
            }
            full = resized.is_some() || self.pending == Some(false) || self.seen == 0;
            // A video frame that starts its stream over is the whole picture,
            // which has none to be damage to.
            let starting = self.use_video && self.keyframe_owed;
            // The tiles picture owes what its tick looks for whether or not
            // anything changed.
            let now = self.tiles_origin.elapsed();
            let ticking = self.use_tiles
                && self
                    .tiles
                    .as_ref()
                    .and_then(TilesEncoder::tick_at)
                    .is_some_and(|at| at <= now);
            settling = self.use_video && self.settle_due().is_some_and(|at| at <= Instant::now());
            let damage = if full || starting {
                None
            } else {
                match fb.damage_since(self.seen) {
                    Some(rects) if rects.is_empty() && !ticking && !settling => {
                        drop(fb);
                        answered(self);
                        return Ok(());
                    }
                    damage => damage,
                }
            };
            let stride = fb.stride();
            if self.use_tiles {
                // Copied out of the framebuffer into the encoder's own picture,
                // and compared there with what the client holds; coded once
                // the lock is let go.
                let read: Option<Vec<crate::rfb::Rect>> = damage.as_ref().map(|rects| {
                    rects
                        .iter()
                        .map(|r| crate::rfb::Rect {
                            x: r.x,
                            y: r.y,
                            width: r.width,
                            height: r.height,
                        })
                        .collect()
                });
                let encoder = self.tiles.as_mut().expect("made before the lock was kept");
                encoder.set_scale(scale);
                if full {
                    encoder.forget();
                }
                encoder
                    .read(&fb.pixels, stride, read.as_deref(), now)
                    .with_context(|| format!("reading a {}x{} framebuffer", fb.width, fb.height))?;
                changed = None;
            } else if self.use_video {
                // A video frame is the whole picture, of which the stream
                // reads the rectangles that changed, straight out of the
                // framebuffer and into its planes: the lock is held for the
                // conversion, which a copy of the same pixels took as long
                // as, and the frame is coded from the planes once it is let
                // go.
                let read: Option<Vec<crate::rfb::Rect>> = damage.as_ref().map(|rects| {
                    rects
                        .iter()
                        .map(|r| crate::rfb::Rect {
                            x: r.x,
                            y: r.y,
                            width: r.width,
                            height: r.height,
                        })
                        .collect()
                });
                let encoder = self.video.as_mut().expect("made before the lock was kept");
                encoder
                    .read(&fb.pixels, stride, read.as_deref())
                    .with_context(|| format!("reading a {}x{} framebuffer", fb.width, fb.height))?;
                if self.config.capture_frames.is_some() {
                    // The capture is written after the lock is let go, from
                    // a copy kept for it: the rectangles that changed, and
                    // the rest of `scratch` is what the frames before left
                    // there, which is the picture as the client holds it.
                    let row_len = usize::from(fb.width) * 4;
                    self.scratch.resize(row_len * usize::from(fb.height), 0);
                    let whole = [Rect::whole(fb.width, fb.height)];
                    for rect in damage.as_deref().unwrap_or(&whole) {
                        let right = (usize::from(rect.x) + usize::from(rect.width))
                            .min(usize::from(fb.width));
                        let bottom = (usize::from(rect.y) + usize::from(rect.height))
                            .min(usize::from(fb.height));
                        let cols = usize::from(rect.x) * 4..right * 4;
                        if cols.is_empty() {
                            continue;
                        }
                        for row in usize::from(rect.y)..bottom {
                            self.scratch[row * row_len..][cols.clone()]
                                .copy_from_slice(&fb.pixels[row * stride..][cols.clone()]);
                        }
                    }
                }
                changed = read;
            } else {
                let rects = damage.unwrap_or_else(|| vec![Rect::whole(fb.width, fb.height)]);
                let rects = if rects.len() > MAX_RECTS {
                    crate::framebuffer::merge(rects, 1)
                } else {
                    rects
                };
                self.scratch.clear();
                for rect in rects {
                    let offset = self.scratch.len();
                    let row_len = usize::from(rect.width) * 4;
                    for row in usize::from(rect.y)..usize::from(rect.y) + usize::from(rect.height) {
                        let start = row * stride + usize::from(rect.x) * 4;
                        self.scratch
                            .extend_from_slice(&fb.pixels[start..start + row_len]);
                    }
                    pieces.push(Piece { rect, offset });
                }
                changed = None;
            }
        }

        if let Some(origin) = resized {
            let (reason, status) = match origin {
                ResizeOrigin::Client(c) if c == self.id => {
                    (msg::EDS_REASON_THIS_CLIENT, msg::EDS_STATUS_OK)
                }
                ResizeOrigin::Client(_) => (msg::EDS_REASON_OTHER_CLIENT, msg::EDS_STATUS_OK),
                ResizeOrigin::Server => (msg::EDS_REASON_SERVER, msg::EDS_STATUS_OK),
            };
            self.known_size = size;
            if self.eds_supported {
                self.send_eds(writer, reason, status, size).await?;
            } else if self.desktop_size_supported {
                let mut update = msg::update_header(1).to_vec();
                update.extend_from_slice(&msg::desktop_size_rect(size.0, size.1));
                writer.send(&update).await?;
            } else {
                anyhow::bail!(
                    "the desktop is now {}x{} and the client negotiated neither ExtendedDesktopSize nor DesktopSize to be told",
                    size.0,
                    size.1
                );
            }
        }

        if self.use_tiles {
            return self.send_tiles(writer, generation, answered).await;
        }
        self.out.clear();
        self.out
            .extend_from_slice(&msg::update_header(if self.use_video {
                1
            } else {
                pieces.len() as u16
            }));
        // Whether the update is a video frame, and if so whether it is an IDR,
        // which is no verdict about the link: it is the whole picture again,
        // slow by its nature.
        // A settle frame is one of no damage: the desktop as the last frame
        // read it, coded again at the dial's fine end.
        let settle = settling && changed.as_ref().is_some_and(Vec::is_empty);
        let keyframe = if self.use_video {
            let Some(keyframe) = self.encode_video(full, changed.as_deref(), settle)? else {
                // Nothing to send, and nothing changes hands: the damage stays
                // unseen, the request pending and the IDR owed, for the frame
                // the next change brings.
                warn!(
                    "client {}: the video's encoder made no frame of the desktop; waiting for the next change",
                    self.id.0
                );
                return Ok(());
            };
            Some(keyframe)
        } else {
            self.encode_pieces(&pieces);
            None
        };
        if self.fence_supported {
            self.fence_seq = self.fence_seq.wrapping_add(1);
            self.out.extend_from_slice(&msg::fence(
                msg::FENCE_REQUEST,
                &self.fence_seq.to_be_bytes(),
            ));
            self.fence_outstanding = true;
        }
        let sent = Instant::now();
        // How long the socket had no room for the update, which the walk
        // hears now or with the fence.
        let blocked = writer
            .send_timed(&self.out)
            .await
            .context("writing an update")?;
        if let Some(keyframe) = keyframe {
            if keyframe {
                // The frames behind it queue behind its crossing.
                self.walk.keyframe(sent);
            }
            // The desktop stopping settles the walk, at the first settle
            // frame; none of them is a verdict, the link having borne what
            // moved and these being what it is owed after.
            if settle && !self.video_quiet {
                self.walk.settle(sent);
            }
            self.video_quiet = settle;
            self.frame_sent = Some(sent);
            let verdict = !keyframe && !settle;
            if verdict {
                let moved = self
                    .walk
                    .written(blocked, self.fence_supported, Instant::now());
                self.follow_walk(moved);
            }
            if self.fence_supported {
                self.in_flight = Some((sent, blocked, verdict));
            }
        }
        self.seen = generation;
        self.pending = None;
        Ok(())
    }

    /// The picture the video stream read under the lock as its next frame: an
    /// IDR when the update is a full one or one is owed. `changed` is the
    /// damage the frame carries, or `None` for a whole picture, which is what
    /// a capture is told; the stream knows what it read. Returns whether the
    /// frame was an IDR, or `None` when the encoder made no frame of it: `out`
    /// is left as it was, and so is the IDR owed. `settle` makes it a settle
    /// frame ([`VideoEncoder::settle`]), of no damage and at the dial's fine end,
    /// which a capture is not told of: it is the session's, not the desktop's.
    fn encode_video(
        &mut self,
        full: bool,
        changed: Option<&[crate::rfb::Rect]>,
        settle: bool,
    ) -> anyhow::Result<Option<bool>> {
        let (width, height) = self.known_size;
        let rect_at = self.out.len();
        self.out
            .extend_from_slice(&msg::rect_header(0, 0, width, height, ENCODING_VIDEO));
        let (encoder, out) = (
            self.video.as_mut().expect("made for the read"),
            &mut self.out,
        );
        let keyframe = full || self.keyframe_owed;
        let quality = self.walk.quality();
        let settle = settle && !keyframe;
        if let Some(dir) = self.config.capture_frames.as_ref().filter(|_| !settle) {
            let capture = match &mut self.capture {
                Some(capture) => capture,
                None => {
                    let millis = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map_or(0, |d| d.as_millis());
                    let path = dir.join(format!("{millis}-client{}.wlcap", self.id.0));
                    let file = File::create(&path)
                        .with_context(|| format!("creating {}", path.display()))?;
                    info!(
                        "client {}: capturing what the video encoder is handed into {}",
                        self.id.0,
                        path.display()
                    );
                    let writer = wlcap::Writer::new(BufWriter::with_capacity(1 << 20, file))
                        .context("beginning the capture")?;
                    self.capture.insert(writer)
                }
            };
            // The frame as the encoder is handed it; what it says is what
            // the stream reads.
            let stride = usize::from(width) * 4;
            tokio::task::block_in_place(|| {
                capture.frame(
                    (width, height),
                    quality,
                    keyframe,
                    changed,
                    &self.scratch,
                    stride,
                )
            })
            .context("writing the capture")?;
        }
        // Tens of milliseconds for a large desktop that changed all over, which
        // is the worker's to spend and not the runtime's to wait on.
        let encoded = tokio::task::block_in_place(|| {
            if settle {
                encoder.settle(out)
            } else {
                encoder.encode(keyframe, quality, out)
            }
        })
        .with_context(|| format!("encoding a {width}x{height} video frame"))?;
        if !encoded {
            self.out.truncate(rect_at);
            return Ok(None);
        }
        self.keyframe_owed = false;
        Ok(Some(keyframe))
    }

    /// When a frame the walk slowed may go out, or `None` when the next frame
    /// is not held: nothing is wanted, a fence is outstanding, the link is not
    /// slowed, or its interval has passed. The interval is the walk's as it
    /// stands now, not as it stood when the last frame went out.
    fn frame_at(&self) -> Option<Instant> {
        if !(self.use_video || self.use_tiles)
            || self.fence_outstanding
            || !(self.continuous || self.pending.is_some())
        {
            return None;
        }
        if !self.walk.slowed() {
            return None;
        }
        self.frame_sent
            .map(|sent| sent + self.walk.interval())
            .filter(|at| Instant::now() < *at)
    }

    /// When the video stream's next settle frame is due
    /// ([`VideoEncoder::settle`]), or `None` while it is owed none: half a
    /// second after the last frame of the desktop
    /// ([`crate::rfb::video::SETTLE_AFTER`]), and each one after the first as
    /// soon as the one before is fenced. The damage a frame carries owes them
    /// all again, so a desktop that goes on changing is sent none.
    fn settle_due(&self) -> Option<Instant> {
        if !self.video.as_ref().is_some_and(VideoEncoder::settle_owed) {
            return None;
        }
        let sent = self.frame_sent?;
        Some(if self.video_quiet {
            sent
        } else {
            sent + crate::rfb::video::SETTLE_AFTER
        })
    }

    /// When the loop is to wake for the video stream's settle frame, or
    /// `None` while none is owed or no update may go: nothing is wanted, or a
    /// fence is outstanding. Not before a held frame's turn
    /// ([`Self::frame_at`]), as the tiles picture's tick is not.
    fn settle_at(&self) -> Option<Instant> {
        if !self.use_video || self.fence_outstanding || !(self.continuous || self.pending.is_some())
        {
            return None;
        }
        let at = self.settle_due()?;
        Some(self.frame_at().map_or(at, |held| at.max(held)))
    }

    /// Encode what the tiles picture owes and send it as one update, with its
    /// fence, and the framebuffer seen up to `generation`. An encode that owes
    /// nothing — damage that changed nothing the client holds — sends nothing,
    /// and the request waits for what will; `answered` is what is done of it then.
    /// The update is the walk's to judge as a video frame is: one with the
    /// picture whole crosses the link as a keyframe and is no verdict, and one
    /// of the tick alone — what tiles already sent are owed — is no verdict
    /// either; once the desktop has stopped the walk keeps its place through
    /// the quiet, its verdicts starting over at the first such
    /// ([`QualityWalk::settle`]), where one between a typist's keys leaves it
    /// where it was going. Any other is a verdict, a START among it.
    async fn send_tiles(
        &mut self,
        writer: &mut Writer,
        generation: u64,
        answered: impl FnOnce(&mut Self),
    ) -> anyhow::Result<()> {
        self.out.clear();
        self.out.extend_from_slice(&msg::update_header(0));
        let (encoder, out) = (
            self.tiles.as_mut().expect("made for the read"),
            &mut self.out,
        );
        let (width, height) = encoder.size();
        // Tens of milliseconds for a large desktop that changed all over,
        // which is the worker's to spend and not the runtime's to wait on.
        let update =
            tokio::task::block_in_place(|| encoder.encode(self.tiles_origin.elapsed(), out))
                .with_context(|| format!("encoding a {width}x{height} tiles picture"))?;
        self.seen = generation;
        if update.rects == 0 {
            answered(self);
            return Ok(());
        }
        self.out[..4].copy_from_slice(&msg::update_header(update.rects));
        if self.fence_supported {
            self.fence_seq = self.fence_seq.wrapping_add(1);
            self.out.extend_from_slice(&msg::fence(
                msg::FENCE_REQUEST,
                &self.fence_seq.to_be_bytes(),
            ));
            self.fence_outstanding = true;
        }
        let sent = Instant::now();
        // How long the socket had no room for the update, which the walk
        // hears now or with the fence.
        let blocked = writer
            .send_timed(&self.out)
            .await
            .context("writing an update")?;
        let verdict = !update.keyframe && !update.tick;
        if update.keyframe {
            // The updates behind it queue behind its crossing.
            self.walk.keyframe(sent);
        }
        // The desktop stopping settles the walk; a tick between a typist's
        // keys is no verdict, and leaves the walk where it was going: one
        // after every key kept a walk on the floor while it typed.
        if update.stopped && !self.tiles_quiet {
            self.walk.settle(sent);
        }
        self.tiles_quiet = update.stopped;
        self.frame_sent = Some(sent);
        let now = Instant::now();
        if verdict {
            let moved = self.walk.written(blocked, self.fence_supported, now);
            self.follow_walk(moved);
        }
        if self.fence_supported {
            self.in_flight = Some((sent, blocked, verdict));
        }
        self.pending = None;
        Ok(())
    }

    /// When the tiles picture's tick is owed an update — a stream to end, a
    /// tile to send losslessly — or `None` while it owes nothing, or no update may
    /// go: nothing is wanted, or a fence is outstanding. Not before a held
    /// frame's turn ([`Self::frame_at`]), which holds the tick's update as any
    /// other: a tick due in the meantime woke the loop to find the update held,
    /// again and again until the turn came.
    fn tick_at(&self) -> Option<Instant> {
        if !self.use_tiles || self.fence_outstanding || !(self.continuous || self.pending.is_some())
        {
            return None;
        }
        let at = self.tiles_origin + self.tiles.as_ref()?.tick_at()?;
        Some(self.frame_at().map_or(at, |held| at.max(held)))
    }

    /// Say where the walk went, if it went anywhere. The video stream reads
    /// the walk's quality as it codes each frame, and the interval the walk
    /// asks for is read when a frame goes out, the video stream's as the
    /// tiles picture's.
    fn follow_walk(&mut self, moved: Option<Pace>) {
        let Some(pace) = moved else {
            return;
        };
        let slowed = self.walk.slowed();
        if slowed {
            debug!(
                "client {}: quality {}, at most one frame per {:?}",
                self.id.0, pace.quality, pace.interval
            );
        } else {
            debug!("client {}: quality {}", self.id.0, pace.quality);
        }
    }

    /// The damaged rectangles, each as ZRLE or — for a client that never listed
    /// it — Raw.
    fn encode_pieces(&mut self, pieces: &[Piece]) {
        let encoding = if self.use_zrle {
            ENCODING_ZRLE
        } else {
            ENCODING_RAW
        };
        for piece in pieces {
            let r = piece.rect;
            self.out
                .extend_from_slice(&msg::rect_header(r.x, r.y, r.width, r.height, encoding));
            let stride = usize::from(r.width) * 4;
            let pixels = &self.scratch[piece.offset..piece.offset + stride * usize::from(r.height)];
            match &mut self.zrle {
                Some(zrle) if self.use_zrle => zrle.encode_rect(
                    pixels,
                    stride,
                    usize::from(r.width),
                    usize::from(r.height),
                    &self.format,
                    &mut self.out,
                ),
                _ => encode_raw_rect(
                    pixels,
                    stride,
                    usize::from(r.width),
                    usize::from(r.height),
                    &self.format,
                    &mut self.out,
                ),
            }
        }
    }
}

/// Resolves at `at`; never, without one.
async fn until(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at.into()).await,
        None => std::future::pending().await,
    }
}

/// Resolves with the oldest provide's answer once it is decided, not taken where
/// the compositor went before deciding it; never, while none is owed. The caller
/// takes it off the queue.
async fn next_clipboard_answer(answers: &mut VecDeque<oneshot::Receiver<bool>>) -> bool {
    match answers.front_mut() {
        Some(answer) => answer.await.unwrap_or(false),
        None => std::future::pending().await,
    }
}

/// Resolves with the desktop's next decision about the camera; never, while
/// none is plugged.
async fn camera_signal(camera: &mut Option<Camera>) -> CameraSignal {
    match camera {
        Some(camera) => camera.signal().await,
        None => std::future::pending().await,
    }
}

/// Resolves with the desktop's next decision about the microphone; never, while
/// none is plugged.
async fn microphone_signal(microphone: &mut Option<Microphone>) -> MicrophoneSignal {
    match microphone {
        Some(microphone) => microphone.signal().await,
        None => std::future::pending().await,
    }
}

/// Resolves when the capture has queued a buffer; never, while there is none.
async fn audio_ready(audio: &Option<Capture>) {
    match audio {
        Some(capture) => capture.ready().await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
mod security_tests {
    use super::*;

    /// Either login lists RSA-AES at both widths, the wider first, and nothing
    /// else — the offer says how the credentials travel, not what checks them.
    /// A server with neither table lists None alone, and still does.
    #[test]
    fn the_offer_is_rsa_aes_or_none() {
        assert_eq!(Security::default().offered(), vec![msg::SECURITY_NONE]);
        let logins = [
            Login::Pam {
                service: "wlshare".into(),
                account: "me".into(),
            },
            Login::Password {
                hash: "$argon2id$v=19$x".into(),
            },
        ];
        for login in logins {
            let rsa_aes = RsaAes {
                key: Arc::new(ServerKey::generate().unwrap()),
                login,
            };
            assert_eq!(
                Security {
                    rsa_aes: Some(rsa_aes)
                }
                .offered(),
                vec![rsa_aes::SECURITY_RSA_AES_256, rsa_aes::SECURITY_RSA_AES_128]
            );
        }
    }
}

#[cfg(test)]
mod output_tests {
    use super::*;
    use crate::framebuffer::Framebuffer;
    use crate::shared::{Displays, Geometry};
    use wlshare_proto::outputs::OutputEntry;

    fn entry(id: u32, name: &str) -> OutputEntry {
        OutputEntry {
            id,
            name: name.into(),
            width: 1920,
            height: 1080,
            scale: 1.0,
            headless: name.starts_with("HEADLESS-"),
        }
    }

    /// A desktop on the monitor, the configured output not enabled.
    fn shared() -> Arc<Shared> {
        let (commands, _rx) = calloop::channel::channel();
        let displays = Displays {
            active: [7, 0],
            entries: vec![entry(7, "Virtual-1")],
        };
        Arc::new(Shared::new(
            Framebuffer::new(1, 1),
            Geometry {
                width: 1,
                height: 1,
                scale: 1.0,
            },
            displays,
            commands,
            0,
        ))
    }

    /// What the compositor thread does when the configured output appears.
    fn arrive(shared: &Shared) {
        *shared.displays.lock().unwrap() = Displays {
            active: [9, 0],
            entries: vec![entry(9, "HEADLESS-1"), entry(7, "Virtual-1")],
        };
        shared.emit(Event::Outputs);
    }

    /// The desk's shared output is the test, not the list: an output the
    /// compositor has and the desktop is not on is not the client's yet.
    #[test]
    fn an_output_listed_is_not_an_output_shared() {
        let displays = Displays {
            active: [7, 9],
            entries: vec![entry(9, "HEADLESS-1"), entry(7, "Virtual-1")],
        };
        assert!(displays.shares(FIRST, "Virtual-1"));
        assert!(!displays.shares(FIRST, "HEADLESS-1"));
        assert!(displays.shares(BESIDE, "HEADLESS-1"));
        assert!(!Displays::default().shares(FIRST, "HEADLESS-1"));
    }

    #[tokio::test]
    async fn the_wait_ends_when_the_output_arrives() {
        let shared = shared();
        let mut arrivals = shared.events.subscribe();
        let waiting = {
            let shared = shared.clone();
            tokio::spawn(async move {
                output_shared(
                    &shared,
                    "HEADLESS-1",
                    Duration::from_secs(30),
                    &mut arrivals,
                )
                .await
            })
        };
        // Other news first, which is not the output arriving.
        shared.emit(Event::Clipboard);
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());
        arrive(&shared);
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(5), waiting)
                .await
                .unwrap()
                .unwrap(),
            Arrival::Shared
        );
    }

    /// An output that arrived between the subscription and the wait is found
    /// in the list, with no event left to say so.
    #[tokio::test]
    async fn an_output_already_there_keeps_nobody_waiting() {
        let shared = shared();
        arrive(&shared);
        let mut arrivals = shared.events.subscribe();
        assert_eq!(
            output_shared(
                &shared,
                "HEADLESS-1",
                Duration::from_secs(30),
                &mut arrivals
            )
            .await,
            Arrival::Shared
        );
    }

    /// The configured output there and a client's choice elsewhere is no
    /// output still to come: nothing would move the desktop to it, so the wait
    /// does not run out on it.
    #[tokio::test]
    async fn an_output_a_client_left_keeps_nobody_waiting() {
        let shared = shared();
        *shared.displays.lock().unwrap() = Displays {
            active: [7, 0],
            entries: vec![entry(9, "HEADLESS-1"), entry(7, "Virtual-1")],
        };
        let mut arrivals = shared.events.subscribe();
        assert_eq!(
            output_shared(
                &shared,
                "HEADLESS-1",
                Duration::from_secs(30),
                &mut arrivals
            )
            .await,
            Arrival::Elsewhere
        );
    }

    /// Both ends of a loopback connection: the client's, and the server's.
    async fn connection() -> (TcpStream, TcpStream) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();
        let (server, _) = listener.accept().await.unwrap();
        (client, server)
    }

    #[tokio::test]
    async fn a_peer_that_left_is_noticed_and_one_that_is_there_is_not() {
        let (client, server) = connection().await;
        assert!(
            tokio::time::timeout(Duration::from_millis(100), peer_closed(&server))
                .await
                .is_err()
        );
        drop(client);
        tokio::time::timeout(Duration::from_secs(5), peer_closed(&server))
            .await
            .unwrap();
    }

    /// Bytes sent ahead are not a peer leaving, and are still there to read.
    #[tokio::test]
    async fn bytes_sent_ahead_are_left_for_the_session() {
        let (mut client, mut server) = connection().await;
        client.write_all(b"x").await.unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(100), peer_closed(&server))
                .await
                .is_err()
        );
        let mut byte = [0u8; 1];
        server.read_exact(&mut byte).await.unwrap();
        assert_eq!(&byte, b"x");
    }

    #[tokio::test]
    async fn the_wait_gives_up_on_an_output_that_never_comes() {
        let shared = shared();
        let mut arrivals = shared.events.subscribe();
        assert_eq!(
            output_shared(
                &shared,
                "HEADLESS-1",
                Duration::from_millis(50),
                &mut arrivals
            )
            .await,
            Arrival::Absent
        );
    }
}

#[cfg(test)]
mod pacing_tests {
    use super::*;
    use crate::framebuffer::Framebuffer;
    use crate::shared::{Displays, Geometry};
    use crate::walk::QUALITY_FLOOR;

    /// A session on a 512x256 desktop that lists the tiles picture and asked
    /// for continuous updates, with no tiles encoder yet, its H.264 coded by
    /// `h264`.
    fn session_with(h264: Arc<crate::h264::Encoder>) -> Session {
        let (w, h) = (512u16, 256u16);
        let (commands, _rx) = calloop::channel::channel();
        let shared = Arc::new(Shared::new(
            Framebuffer::new(w, h),
            Geometry {
                width: w,
                height: h,
                scale: 1.0,
            },
            Displays::default(),
            commands,
            0,
        ));
        let config = SessionConfig {
            security: Security::default(),
            name: "test".into(),
            capture: Duration::from_millis(33),
            handshake_timeout: Duration::from_secs(10),
            output: None,
            output_wait: Duration::ZERO,
            capture_frames: None,
            h264,
            motion_debug: false,
        };
        let (events, frames) = (
            shared.events.subscribe(),
            shared.desks[FIRST].frame_tx.subscribe(),
        );
        let mut session = Session::new(
            ClientId(1),
            FIRST,
            shared,
            Arc::new(config),
            events,
            frames,
            (w, h),
        );
        session.use_tiles = true;
        session.continuous = true;
        session
    }

    /// [`session_with`] by the encoder the machine has, with a tiles
    /// encoder that has coded nothing.
    fn tiled() -> Session {
        let mut session = session_with(Arc::new(crate::h264::Encoder::find(false, None).unwrap()));
        let (w, h) = session.known_size;
        session.tiles = Some(
            TilesEncoder::new(
                w,
                h,
                crate::rfb::tiles::Picture::Held(Box::new(session.config.h264.coder().unwrap())),
            )
            .unwrap(),
        );
        session
    }

    /// [`tiled`], its first picture sent as a region: a tick owed.
    fn ticking() -> Session {
        let mut session = tiled();
        let (w, h) = session.known_size;
        let tiles = session.tiles.as_mut().unwrap();
        // Noise, past what an update's stills carry: the first picture goes
        // as a region, whose end and stills the tick is owed.
        let mut state = 0x9e37_79b9u32;
        let pixels: Vec<u8> = (0..usize::from(w) * usize::from(h) * 4)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                state as u8
            })
            .collect();
        tiles
            .read(&pixels, usize::from(w) * 4, None, Duration::ZERO)
            .unwrap();
        tiles.encode(Duration::ZERO, &mut Vec::new()).unwrap();
        session
    }

    /// The video stream's settle frames are due half a second after the last
    /// frame of the desktop and then one behind the other, while an update
    /// may go, and no more once the picture has had them all.
    #[test]
    fn a_settle_frame_is_due_half_a_second_after_the_last_frame() {
        use crate::rfb::video::SETTLE_AFTER;
        let mut session = session_with(Arc::new(crate::h264::Encoder::find(false, None).unwrap()));
        session.use_tiles = false;
        session.use_video = true;
        let (w, h) = (256u16, 128u16);
        let mut coder = session.config.h264.coder().unwrap();
        let mut video = VideoEncoder::new(&mut coder, w, h).unwrap();
        assert_eq!(session.settle_at(), None, "no stream, nothing owed");
        let pixels = vec![0x55u8; usize::from(w) * usize::from(h) * 4];
        video.read(&pixels, usize::from(w) * 4, None).unwrap();
        let mut out = Vec::new();
        assert!(video.encode(true, 40, &mut out).unwrap());
        session.video = Some(video);
        assert_eq!(session.settle_at(), None, "no frame went out");

        let sent = Instant::now();
        session.frame_sent = Some(sent);
        assert_eq!(session.settle_at(), Some(sent + SETTLE_AFTER));
        session.fence_outstanding = true;
        assert_eq!(session.settle_at(), None, "not while a frame is in flight");
        session.fence_outstanding = false;

        // The first settle frame went out: the next is due at once.
        assert!(session.video.as_mut().unwrap().settle(&mut out).unwrap());
        session.video_quiet = true;
        assert_eq!(session.settle_at(), Some(sent));
        assert!(session.video.as_mut().unwrap().settle(&mut out).unwrap());
        assert_eq!(session.settle_at(), None, "settled");

        // A frame of the desktop owes them again, and a desktop with no
        // picture owes none.
        let video = session.video.as_mut().unwrap();
        assert!(video.encode(false, 90, &mut out).unwrap());
        session.video_quiet = false;
        assert_eq!(session.settle_at(), Some(sent + SETTLE_AFTER));
        session.video.as_mut().unwrap().settled();
        assert_eq!(session.settle_at(), None);
    }

    /// A desktop resized back and forth, its H.264 coded by an encoding
    /// agent whose shared memory has room for either of its pictures and
    /// not both: the session's video stream is made again at each size, the
    /// old one ended first, and codes the resized picture.
    #[test]
    fn a_resized_desktop_needs_room_in_shared_memory_for_one_picture() {
        use wlshare_core::agent::shared::picture_bytes;
        use wlshare_core::h264::Format;
        let (large, small) = ((256u16, 128u16), (192u16, 96u16));
        let bytes =
            |(w, h): (u16, u16)| picture_bytes(Format::Nv12, (usize::from(w), usize::from(h)));
        let room = bytes(large);
        assert!(room >= bytes(small) && room < bytes(large) + bytes(small));
        let mut session = session_with(Arc::new(crate::h264::tests::sharing_agent_of(room as u64)));
        session.use_tiles = false;
        session.use_video = true;
        let mut out = Vec::new();
        for (w, h) in [large, small, large, small] {
            session.restart_video(w, h).unwrap();
            let video = session.video.as_mut().unwrap();
            assert_eq!(video.size(), (w, h));
            let pixels = vec![0x55u8; usize::from(w) * usize::from(h) * 4];
            video.read(&pixels, usize::from(w) * 4, None).unwrap();
            assert!(video.encode(true, 40, &mut out).unwrap(), "{w}x{h}");
        }
    }

    /// A client that lists `WLS4` beside the video, on a daemon set to an
    /// encoding agent: its three planes are the agent's, so with the agent
    /// away the stream fails to start, having asked it, and with one there
    /// its first frame is an IDR of each plane that libavcodec decodes.
    #[tokio::test(flavor = "multi_thread")]
    async fn three_planes_are_coded_by_the_agent() {
        use std::sync::atomic::Ordering;
        use wlshare_proto::video::{FRAME_HEADER_LEN, parse_frame_header, split_planes};
        let (agent, connections) = crate::h264::tests::agent_hanging_up().await;
        let mut session = session_with(Arc::new(agent));
        session.use_tiles = false;
        let (w, h) = (256u16, 128u16);

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let socket = TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();
        let (_, inner) = socket.into_split();
        let mut writer = Writer::new(inner, None);
        let mut encodings = vec![ENCODING_CURSOR, version::encoding(PROTOCOL_VERSION)];
        encodings.extend(VideoPicture::Yuv444 { hevc: false }.encodings());
        session
            .handle(ClientMsg::SetEncodings(encodings.clone()), &mut writer)
            .await
            .unwrap();
        assert!(session.use_video);
        assert_eq!(session.video_picture, VideoPicture::Yuv444 { hevc: false });

        let asked = connections.load(Ordering::SeqCst);
        assert!(session.restart_video(w, h).is_err());
        assert!(
            connections.load(Ordering::SeqCst) > asked,
            "the three planes did not ask the agent"
        );
        let mut session = session_with(Arc::new(crate::h264::tests::agent(
            crate::h264::Encoder::X264,
        )));
        session.use_tiles = false;
        session
            .handle(ClientMsg::SetEncodings(encodings), &mut writer)
            .await
            .unwrap();
        assert_eq!(session.video_picture, VideoPicture::Yuv444 { hevc: false });
        session.restart_video(w, h).unwrap();
        let video = session.video.as_mut().unwrap();
        assert_eq!(video.size(), (w, h));
        let pixels: Vec<u8> = (0..usize::from(w) * usize::from(h) * 4)
            .map(|i| (i * 7 % 251) as u8)
            .collect();
        video.read(&pixels, usize::from(w) * 4, None).unwrap();
        let mut out = Vec::new();
        assert!(video.encode(false, 100, &mut out).unwrap());
        let (header, frame) = out.split_first_chunk::<FRAME_HEADER_LEN>().unwrap();
        assert_eq!(
            parse_frame_header(header).unwrap(),
            (VideoCodec::H264Planes, frame.len())
        );
        for unit in split_planes(frame).unwrap() {
            let unit = unit.expect("every plane in the stream's first frame");
            assert!(crate::h264::nal_types(unit).contains(&5), "an IDR");
            let mut picture = Vec::new();
            let decoded = crate::decode::Decoder::new()
                .unwrap()
                .decode(unit, &mut picture)
                .unwrap()
                .expect("a picture of the plane's first frame");
            assert_eq!(
                (decoded.width, decoded.height),
                (usize::from(w), usize::from(h))
            );
        }
    }

    /// A client that lists `WLH4` beside `WLS4` and the video is sent HEVC
    /// at 4:4:4 by an agent that says it codes it, each frame saying so, and
    /// the picture handed to it whole at 4:4:4; and by one that says it
    /// codes none, or by one that does where the daemon prefers software,
    /// H.264 in three planes, the agent asked for no HEVC.
    #[tokio::test(flavor = "multi_thread")]
    async fn hevc_is_sent_where_the_client_takes_it_and_the_agent_codes_it() {
        use wlshare_core::hevc;
        use wlshare_proto::video::{FRAME_HEADER_LEN, parse_frame_header, split_planes};
        let (w, h) = (201u16, 151u16);
        let pixels: Vec<u8> = (0..usize::from(w) * usize::from(h) * 4)
            .map(|i| (i * 7 % 251) as u8)
            .collect();
        let mut encodings = vec![ENCODING_CURSOR, version::encoding(PROTOCOL_VERSION)];
        encodings.extend(VideoPicture::Yuv444 { hevc: true }.encodings());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let socket = TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();
        let (_, inner) = socket.into_split();
        let mut writer = Writer::new(inner, None);
        let mut first_frame = async |h264: crate::h264::Encoder| {
            let mut session = session_with(Arc::new(h264));
            session.use_tiles = false;
            session
                .handle(ClientMsg::SetEncodings(encodings.clone()), &mut writer)
                .await
                .unwrap();
            assert_eq!(session.video_picture, VideoPicture::Yuv444 { hevc: true });
            session.restart_video(w, h).unwrap();
            let video = session.video.as_mut().unwrap();
            video.read(&pixels, usize::from(w) * 4, None).unwrap();
            let mut out = Vec::new();
            assert!(video.encode(false, 100, &mut out).unwrap());
            let (header, frame) = out.split_first_chunk::<FRAME_HEADER_LEN>().unwrap();
            let (codec, len) = parse_frame_header(header).unwrap();
            assert_eq!(len, frame.len());
            assert_eq!(video.codec(), codec);
            (codec, frame.to_vec())
        };

        let (codec, frame) = first_frame(crate::h264::tests::agent_of_hevc()).await;
        assert_eq!(codec, VideoCodec::Hevc);
        let coded = hevc::Frame::read(&frame).unwrap();
        assert!(coded.keyframe, "the stream's first frame");
        assert_eq!(coded.size, (w, h), "the picture whole at 4:4:4");
        assert_eq!(coded.quantizer, crate::h264::qp(100));

        let (codec, frame) =
            first_frame(crate::h264::tests::agent(crate::h264::Encoder::X264)).await;
        assert_eq!(codec, VideoCodec::H264Planes);
        assert!(split_planes(&frame).unwrap().iter().all(Option::is_some));

        // A daemon that prefers software is sent no hardware's HEVC.
        let crate::h264::Encoder::Remote(agent) = crate::h264::tests::agent_of_hevc() else {
            unreachable!("an agent's encoder");
        };
        let (codec, _) = first_frame(crate::h264::Encoder::Remote(agent.software())).await;
        assert_eq!(codec, VideoCodec::H264Planes);
    }

    /// A client that says its cache of tiles is empty is sent the picture
    /// whole next, not damage: the request for it may come in a later read,
    /// and an update between would be drawn on nothing the client holds.
    #[tokio::test]
    async fn a_cache_emptied_makes_the_next_update_whole() {
        let mut session = tiled();
        session.seen = 3;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let socket = TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();
        let (_, inner) = socket.into_split();
        let mut writer = Writer::new(inner, None);
        session
            .handle(ClientMsg::CacheEmpty, &mut writer)
            .await
            .unwrap();
        assert_eq!(session.seen, 0, "the next update is whole");
    }

    /// A client that listed the protocol version is owed a beat an interval
    /// after the last message it was sent, and one of standard RFB none.
    #[tokio::test]
    async fn a_beat_is_due_an_interval_after_the_last_message_to_a_versioned_client() {
        let mut session = session_with(Arc::new(crate::h264::Encoder::find(false, None).unwrap()));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let socket = TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();
        let (_, inner) = socket.into_split();
        let mut writer = Writer::new(inner, None);
        assert_eq!(session.beat_at(&writer), None, "no list yet");

        session
            .handle(ClientMsg::SetEncodings(vec![ENCODING_CURSOR]), &mut writer)
            .await
            .unwrap();
        assert_eq!(session.beat_at(&writer), None, "a client of standard RFB");

        let made = writer.sent;
        session
            .handle(
                ClientMsg::SetEncodings(vec![ENCODING_CURSOR, version::encoding(PROTOCOL_VERSION)]),
                &mut writer,
            )
            .await
            .unwrap();
        assert!(writer.sent > made, "the version's answer went out");
        assert_eq!(session.beat_at(&writer), Some(writer.sent + beat::INTERVAL));
    }

    /// A provide is answered, to a client that listed the protocol version, in
    /// the order the provides came: one waiting on the compositor first, and one
    /// with no text and one that cannot be read after it, though their answers,
    /// not taken, were known at once. A client of standard RFB is answered
    /// nothing.
    #[tokio::test]
    async fn a_versioned_clients_provides_are_answered_in_order() {
        use tokio::io::AsyncReadExt as _;
        async fn heard(versioned: bool) -> Vec<crate::rfb::client::ServerMsg> {
            let mut session =
                session_with(Arc::new(crate::h264::Encoder::find(false, None).unwrap()));
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let (client, served) = tokio::join!(
                TcpStream::connect(listener.local_addr().unwrap()),
                listener.accept()
            );
            let (mut client, (served, _)) = (client.unwrap(), served.unwrap());
            let (_, inner) = served.into_split();
            let mut writer = Writer::new(inner, None);
            let mut list = vec![ENCODING_CURSOR, clipboard::ENCODING];
            if versioned {
                list.push(version::encoding(PROTOCOL_VERSION));
            }
            session
                .handle(ClientMsg::SetEncodings(list), &mut writer)
                .await
                .unwrap();
            // A provide the compositor has yet to decide, as a text provide is,
            // and after it a provide that carries no format: no text.
            let (compositor, waiting) = oneshot::channel();
            session.clipboard_answers.push_back(waiting);
            let no_text = (clipboard::ACTION_PROVIDE).to_be_bytes().to_vec();
            session
                .handle(ClientMsg::ExtendedCutText(no_text), &mut writer)
                .await
                .unwrap();
            // And one whose text does not inflate: unreadable, and still answered.
            let mut unreadable = (clipboard::ACTION_PROVIDE | clipboard::FORMAT_TEXT)
                .to_be_bytes()
                .to_vec();
            unreadable.extend_from_slice(&[0xFF; 8]);
            session
                .handle(ClientMsg::ExtendedCutText(unreadable), &mut writer)
                .await
                .unwrap();
            compositor.send(true).unwrap();
            while !session.clipboard_answers.is_empty() {
                let taken = next_clipboard_answer(&mut session.clipboard_answers).await;
                session.clipboard_answers.pop_front();
                session.answer_clipboard(&mut writer, taken).await.unwrap();
            }
            drop(writer);
            let mut wire = Vec::new();
            client.read_to_end(&mut wire).await.unwrap();
            let mut messages = Vec::new();
            // The version's answer first, which the test client does not read.
            let mut at = if versioned {
                let answer: [u8; version::ANSWER_LEN] =
                    wire[..version::ANSWER_LEN].try_into().unwrap();
                assert_eq!(version::parse_answer(&answer), Ok(PROTOCOL_VERSION));
                version::ANSWER_LEN
            } else {
                0
            };
            while let Some((message, used)) = crate::rfb::client::parse(&wire[at..]).unwrap() {
                at += used;
                messages.push(message);
            }
            assert_eq!(at, wire.len(), "every byte a message");
            messages
        }
        let answers = |messages: Vec<crate::rfb::client::ServerMsg>| -> Vec<bool> {
            messages
                .into_iter()
                .filter_map(|message| match message {
                    crate::rfb::client::ServerMsg::ClipboardAnswer { taken } => Some(taken),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(answers(heard(true).await), [true, false, false]);
        assert_eq!(answers(heard(false).await), Vec::<bool>::new());
    }

    /// The session's loop sends the beat when it is due, and the next an
    /// interval after it: a still desktop's client hears one every interval,
    /// and nothing else.
    #[tokio::test]
    async fn a_still_desktops_client_is_sent_a_beat_every_interval() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let mut session = session_with(Arc::new(crate::h264::Encoder::find(false, None).unwrap()));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (client, served) = tokio::join!(
            TcpStream::connect(listener.local_addr().unwrap()),
            listener.accept()
        );
        let (mut client, (served, _)) = (client.unwrap(), served.unwrap());
        let (reader, writer) = served.into_split();
        let pump = tokio::spawn(async move {
            session
                .pump(Reader::Plain(reader), Writer::new(writer, None))
                .await
        });

        client
            .write_all(&crate::rfb::client::set_encodings(&[
                ENCODING_CURSOR,
                version::encoding(PROTOCOL_VERSION),
            ]))
            .await
            .unwrap();
        let mut answer = [0u8; version::ANSWER_LEN];
        client.read_exact(&mut answer).await.unwrap();
        assert_eq!(version::parse_answer(&answer), Ok(PROTOCOL_VERSION));

        // Whatever the daemon has to say first, the cursor for one, and then
        // beats: each an interval after the message before it.
        let (mut wire, mut last, mut beats) = (Vec::new(), Instant::now(), Vec::new());
        let heard = async {
            while beats.len() < 2 {
                let mut read = [0u8; 4096];
                let n = client.read(&mut read).await.unwrap();
                assert_ne!(n, 0, "the daemon hung up");
                wire.extend_from_slice(&read[..n]);
                while let Some((message, used)) = crate::rfb::client::parse(&wire).unwrap() {
                    wire.drain(..used);
                    if matches!(message, crate::rfb::client::ServerMsg::Beat) {
                        beats.push(last.elapsed());
                    }
                    last = Instant::now();
                }
            }
        };
        tokio::time::timeout(beat::INTERVAL * 5, heard)
            .await
            .expect("two beats inside five intervals");
        for after in beats {
            assert!(
                after >= beat::INTERVAL - Duration::from_millis(100) && after < beat::INTERVAL * 2,
                "a beat {after:?} after the message before it"
            );
        }

        drop(client);
        pump.await.unwrap().unwrap();
    }

    /// The tick's update is held for a slowed link's frame as any other, so
    /// the tick is not due before that frame's turn: due sooner, it woke the
    /// session loop to find the update held, again and again until the turn
    /// came.
    #[test]
    fn a_tick_waits_for_a_held_frame() {
        let mut session = ticking();
        let owed = session.tiles_origin
            + session
                .tiles
                .as_ref()
                .unwrap()
                .tick_at()
                .expect("a tick owed");
        assert_eq!(
            session.frame_at(),
            None,
            "no frame held on a link at full rate"
        );
        assert_eq!(session.tick_at(), Some(owed), "the tick when it is owed");

        let start = Instant::now();
        // On the floor, a link 100 ms behind its best slows the frames.
        session.walk = QualityWalk::new(QUALITY_FLOOR, session.config.capture);
        session
            .walk
            .fenced(Duration::from_millis(40), Duration::ZERO, true, start);
        for _ in 0..2 {
            session
                .walk
                .fenced(Duration::from_millis(140), Duration::ZERO, true, start);
        }
        assert!(session.walk.slowed(), "the link slowed");
        // The last frame went out as the tick came due: the next may go an
        // interval after it.
        session.frame_sent = Some(owed);
        let held = session.frame_at().expect("the next frame held");
        assert!(held > owed);
        assert_eq!(
            session.tick_at(),
            Some(held),
            "the tick at the held frame's turn"
        );
    }
}
