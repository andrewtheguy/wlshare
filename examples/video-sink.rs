//! A client that takes the daemon's video stream and throws it away: what the
//! capture container (`docker/capture/`) connects to the daemon with, so that
//! a session runs — the stream is coded, the walk hears its fences, and a
//! daemon started with `--capture-frames` writes what the encoder was handed —
//! without the zDesk gateway.
//!
//! ```text
//! video-sink ADDR --size WxH [--seconds N]
//!            [--frames N] [--resize SECS:WxH] [--slow SECS:SECS:MILLIS]
//!            [--keyframe SECS] [--keys] [--h264 FILE] [--beside]
//!            [--vp9 [--ivf FILE]] [--planes]
//!            [--login USER --fingerprint FINGERPRINT]
//! ```
//!
//! The handshake is RFB 3.8 with security None, so the daemon is one started
//! without a `[pam]` or `[password]` table, or with `--login` RSA-AES: the
//! exchange `crate::rfb::rsa_aes` has both ends of, answered with that
//! username and the password in the environment's `VIDEO_SINK_PASSWORD`, and
//! only to the server whose key has `--fingerprint`, which is what the daemon
//! logs of its key as it starts: neither goes to any other. The list names the
//! video, Fence and ContinuousUpdates so frames flow and the walk is
//! answered, the protocol version, whose answer is read before anything else
//! and must be this build's, and ExtendedDesktopSize so the desktop can be
//! resized: `--size`
//! is sent as a SetDesktopSize before the first frame, so the headless output
//! takes the size the capture is to be at, and `--resize` sends another at
//! that many seconds in. `--slow FROM:FOR:MILLIS` makes every read of the
//! socket wait that many milliseconds, from that second for that many
//! seconds: on a loopback link that is what moves the walk, since every
//! fence then comes back late and the frames are slowed; the fences
//! answered promptly after it bring them back.
//! `--keyframe` asks for the whole framebuffer, non-incrementally, at that
//! second, which the daemon answers with a keyframe. `--frames` keeps the
//! session past `--seconds` until that many frames have come, for content
//! the encoder takes long over, and for ten times `--seconds` at most: a
//! desktop that has gone still never sends them. With `--keys` the sink types:
//! every line of its standard input is a keysym in hexadecimal, pressed and
//! let go as a KeyEvent each, or `@X,Y,BUTTONS`, a PointerEvent at that pixel
//! with that button mask, so that what plays the desktop types through
//! the daemon as a person at a client does, on the daemon's own keyboard.
//! With `--beside` the sink is the display beside the client on the desktop,
//! as a zDesk second display's tab is: its ClientInit byte is
//! `wlshare_proto::CLIENT_INIT_BESIDE` where RFB has the shared flag, and it is
//! shown the output that client is not on, with a pointer of its own there.
//! With `--h264` the frames are not thrown away but written to that file as
//! an Annex B elementary stream, in the order they came, for a decoder that
//! is not this repository's to be run on what a session was sent. A stream is
//! of one size, so the file is begun at the first frame, and a frame of
//! another size, which a resize brings, begins another: `FILE.2`, `FILE.3`
//! and so on. With `--vp9` the list names `WLS9` beside the video, so the
//! stream is VP9 at 4:4:4, and `--ivf` writes its frames as an IVF file where
//! `--h264` would write H.264's, begun again at a new size as that is. With
//! `--planes` it names `WLS4`, so the stream is H.264 at 4:4:4 in three
//! planes, and `--h264` writes each plane's stream to a file of its own,
//! `FILE.y`, `FILE.u` and `FILE.v`, each a grey picture to a decoder. Every
//! second a line says how many frames and bytes came, and how many were
//! keyframes, and of three planes how many frames had `U`'s and `V`'s.

use std::io::Write as _;
use std::time::{Duration, Instant};

use tokio::io::{
    AsyncBufReadExt as _, AsyncRead, AsyncReadExt as _, AsyncWriteExt as _, BufReader,
};
use tokio::net::TcpStream;
use tokio::net::tcp::OwnedWriteHalf;
use wlshare_proto::video::{Codec, PLANES, split_planes};

use crate::rfb::client::{self, RectBody, ServerMsg};
use crate::rfb::msg::{FENCE_REQUEST, SECURITY_NONE};
use crate::rfb::rsa_aes::{
    self, ClientKey, Credentials, FrameReader, SECURITY_RSA_AES_128, SECURITY_RSA_AES_256, Sealer,
    Strength,
};
use crate::rfb::{
    ENCODING_CONTINUOUS_UPDATES, ENCODING_CURSOR, ENCODING_EXTENDED_DESKTOP_SIZE, ENCODING_FENCE,
};

// The daemon's protocol module, of which the sink uses the client's half.
#[allow(unused)]
#[path = "../src/rfb/mod.rs"]
mod rfb;

struct Args {
    addr: String,
    size: (u16, u16),
    seconds: u64,
    frames: u64,
    resize: Option<(f64, (u16, u16))>,
    slow: Option<(f64, (f64, u64))>,
    keyframe: Option<f64>,
    keys: bool,
    beside: bool,
    h264: Option<String>,
    vp9: bool,
    ivf: Option<String>,
    planes: bool,
    login: Option<String>,
    fingerprint: Option<String>,
}

/// The way out to the daemon: in the clear, or in the frames of the RSA-AES
/// session a login left.
struct Out {
    half: OwnedWriteHalf,
    sealer: Option<Sealer>,
}

impl Out {
    async fn send(&mut self, msg: &[u8]) -> std::io::Result<()> {
        match &mut self.sealer {
            Some(sealer) => self.half.write_all(&sealer.frame(msg)).await,
            None => self.half.write_all(msg).await,
        }
    }
}

/// A line of `--keys` that is a pointer's: `@X,Y,BUTTONS`.
fn pointer(line: &str) -> Option<(u16, u16, u8)> {
    let mut fields = line.strip_prefix('@')?.split(',');
    let at = (
        fields.next()?.parse().ok()?,
        fields.next()?.parse().ok()?,
        fields.next()?.parse().ok()?,
    );
    fields.next().is_none().then_some(at)
}

/// Whether an Annex B access unit holds an IDR slice, NAL unit type 5.
fn idr(unit: &[u8]) -> bool {
    unit.windows(4)
        .any(|w| w[..3] == [0, 0, 1] && w[3] & 0x1f == 5)
}

/// Whether a VP9 frame of profile 1 is a keyframe: after its marker and its
/// profile, it shows no frame it holds already and its type is the key's.
fn vp9_keyframe(frame: &[u8]) -> bool {
    frame.first().is_some_and(|first| first & 0b0000_1100 == 0)
}

/// The `--h264` or `--ivf` file being written, the size of its frames and how
/// many it holds.
struct Recording {
    file: std::io::BufWriter<std::fs::File>,
    size: (u16, u16),
    frames: u64,
}

/// Write a frame of this size to the `--h264` or `--ivf` file: the one being
/// written if that is its size, and otherwise one begun for it, the first at
/// the path and each after it at the path with its number. An IVF file begins
/// with its header and has each frame behind its length and its number.
fn record(
    path: &str,
    ivf: bool,
    recording: &mut Option<Recording>,
    streams: &mut u32,
    size: (u16, u16),
    frame: &[u8],
) -> std::io::Result<()> {
    if recording.as_ref().is_none_or(|r| r.size != size) {
        if let Some(mut done) = recording.take() {
            done.file.flush()?;
        }
        *streams += 1;
        let path = if *streams == 1 {
            path.to_owned()
        } else {
            format!("{path}.{streams}")
        };
        eprintln!("video-sink: {path} is the frames at {}x{}", size.0, size.1);
        let mut file = std::io::BufWriter::new(std::fs::File::create(path)?);
        if ivf {
            // The count of frames is left at none: a reader goes by the file's end.
            file.write_all(b"DKIF\0\0\x20\0VP90")?;
            file.write_all(&size.0.to_le_bytes())?;
            file.write_all(&size.1.to_le_bytes())?;
            file.write_all(&30u32.to_le_bytes())?;
            file.write_all(&1u32.to_le_bytes())?;
            file.write_all(&[0; 8])?;
        }
        *recording = Some(Recording {
            file,
            size,
            frames: 0,
        });
    }
    let recording = recording.as_mut().expect("begun above");
    if ivf {
        recording
            .file
            .write_all(&(frame.len() as u32).to_le_bytes())?;
        recording.file.write_all(&recording.frames.to_le_bytes())?;
    }
    recording.frames += 1;
    recording.file.write_all(frame)
}

/// What a line says of three planes after its frames: how many had `U`'s and
/// how many `V`'s. Nothing of any other stream.
fn planes(codec: Codec, coloured: [u64; PLANES - 1]) -> String {
    match codec {
        Codec::H264Planes => format!(", {} with U {} with V", coloured[0], coloured[1]),
        Codec::H264 | Codec::Vp9 => String::new(),
    }
}

fn size(s: &str) -> Result<(u16, u16), String> {
    let (w, h) = s.split_once('x').ok_or_else(|| format!("{s}: not WxH"))?;
    Ok((
        w.parse().map_err(|_| format!("{w}: not a width"))?,
        h.parse().map_err(|_| format!("{h}: not a height"))?,
    ))
}

fn at<T>(s: &str, parse: impl Fn(&str) -> Result<T, String>) -> Result<(f64, T), String> {
    let (secs, rest) = s
        .split_once(':')
        .ok_or_else(|| format!("{s}: not SECS:..."))?;
    Ok((
        secs.parse().map_err(|_| format!("{secs}: not seconds"))?,
        parse(rest)?,
    ))
}

fn parse_args() -> Result<Args, String> {
    let mut args = std::env::args().skip(1);
    let addr = args.next().ok_or("an address to connect to")?;
    let mut parsed = Args {
        addr,
        size: (0, 0),
        seconds: 30,
        frames: 0,
        resize: None,
        slow: None,
        keyframe: None,
        keys: false,
        beside: false,
        h264: None,
        vp9: false,
        ivf: None,
        planes: false,
        login: None,
        fingerprint: None,
    };
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{flag} takes a value"));
        match flag.as_str() {
            "--size" => parsed.size = size(&value()?)?,
            "--seconds" => parsed.seconds = value()?.parse().map_err(|_| "a number of seconds")?,
            "--frames" => parsed.frames = value()?.parse().map_err(|_| "a number of frames")?,
            "--resize" => parsed.resize = Some(at(&value()?, size)?),
            "--slow" => {
                parsed.slow = Some(at(&value()?, |s| {
                    at(s, |ms| {
                        ms.parse().map_err(|_| format!("{ms}: not milliseconds"))
                    })
                })?)
            }
            "--keys" => parsed.keys = true,
            "--beside" => parsed.beside = true,
            "--h264" => parsed.h264 = Some(value()?),
            "--vp9" => parsed.vp9 = true,
            "--ivf" => parsed.ivf = Some(value()?),
            "--planes" => parsed.planes = true,
            "--login" => parsed.login = Some(value()?),
            "--fingerprint" => parsed.fingerprint = Some(value()?),
            "--keyframe" => parsed.keyframe = Some(value()?.parse().map_err(|_| "seconds")?),
            other => return Err(format!("{other}: not a flag")),
        }
    }
    if parsed.size == (0, 0) {
        return Err("--size WxH is needed".into());
    }
    if parsed.vp9 && parsed.h264.is_some() {
        return Err("--h264 writes H.264, which --vp9 asks for none of: --ivf writes VP9".into());
    }
    if parsed.vp9 && parsed.planes {
        return Err("--vp9 and --planes are two codecs for one stream".into());
    }
    if !parsed.vp9 && parsed.ivf.is_some() {
        return Err("--ivf writes VP9, which --vp9 asks for".into());
    }
    if parsed.login.is_some() != parsed.fingerprint.is_some() {
        return Err("--login and --fingerprint are given together: the credentials go only to the server whose key has that fingerprint".into());
    }
    Ok(parsed)
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args = match parse_args() {
        Ok(args) => args,
        Err(e) => {
            eprintln!("video-sink: {e}");
            std::process::exit(2);
        }
    };
    if let Err(e) = run(args).await {
        eprintln!("video-sink: {e}");
        std::process::exit(1);
    }
    // Not a return: with `--keys` a thread is still reading the standard
    // input, which the runtime would wait on for as long as nobody types.
    std::process::exit(0);
}

async fn run(args: Args) -> Result<(), Box<dyn std::error::Error>> {
    let socket = TcpStream::connect(&args.addr).await?;
    socket.set_nodelay(true)?;
    let (mut reader, half) = socket.into_split();
    let mut out = Out { half, sealer: None };
    client::read_version(&mut reader).await?;
    out.send(crate::rfb::msg::PROTOCOL_VERSION).await?;
    let types = client::read_security_types(&mut reader).await?;
    let mut socket: Box<dyn AsyncRead + Unpin> = match &args.login {
        None => {
            if !types.contains(&SECURITY_NONE) {
                return Err(format!("the daemon offers security {types:?}, not None: start it without [pam] and [password], or --login").into());
            }
            out.send(&[SECURITY_NONE]).await?;
            Box::new(reader)
        }
        Some(username) => {
            let chosen = [SECURITY_RSA_AES_256, SECURITY_RSA_AES_128]
                .into_iter()
                .find(|t| types.contains(t))
                .ok_or_else(|| {
                    format!("the daemon offers security {types:?}, not RSA-AES: it takes no login")
                })?;
            let strength = Strength::of(chosen).expect("both are RSA-AES types");
            let password = std::env::var("VIDEO_SINK_PASSWORD")
                .map_err(|_| "--login takes its password from VIDEO_SINK_PASSWORD")?;
            out.send(&[chosen]).await?;
            let exchange = rsa_aes::begin(
                &mut reader,
                &mut out.half,
                strength,
                ClientKey::of_bits(2048)?,
            )
            .await?;
            // Before the credentials: whoever holds another key is not the
            // daemon they are for.
            let pinned = args
                .fingerprint
                .as_deref()
                .expect("--login comes with --fingerprint");
            if !exchange.fingerprint().eq_ignore_ascii_case(pinned) {
                return Err(format!(
                    "the server's key is {}, not --fingerprint's {pinned}: nothing was sent to it",
                    exchange.fingerprint()
                )
                .into());
            }
            eprintln!(
                "video-sink: the server's key is {}, asking for {:?}",
                exchange.fingerprint(),
                exchange.subtype()
            );
            let session = exchange
                .login(
                    &mut out.half,
                    &Credentials {
                        username: username.clone(),
                        password,
                    },
                )
                .await?;
            out.sealer = Some(session.sealer);
            Box::new(FrameReader::new(reader, session.opener))
        }
    };
    client::read_security_result(&mut socket).await?;
    out.send(&[if args.beside {
        wlshare_proto::CLIENT_INIT_BESIDE
    } else {
        1
    }])
    .await?;
    let init = client::read_server_init(&mut socket).await?;
    eprintln!(
        "video-sink: {} is {}x{}",
        init.name, init.width, init.height
    );

    // Cursor because the daemon requires it of every client; its rectangles
    // are parsed and dropped like everything but the frames.
    let codec = if args.vp9 {
        Codec::Vp9
    } else if args.planes {
        Codec::H264Planes
    } else {
        Codec::H264
    };
    let mut encodings = codec.encodings();
    encodings.extend([
        ENCODING_FENCE,
        ENCODING_CONTINUOUS_UPDATES,
        ENCODING_EXTENDED_DESKTOP_SIZE,
        ENCODING_CURSOR,
    ]);
    encodings.push(wlshare_proto::version::encoding(
        wlshare_proto::PROTOCOL_VERSION,
    ));
    out.send(&client::set_encodings(&encodings)).await?;
    // The daemon answers the version first, before anything is asked of it.
    client::read_protocol_version(&mut socket).await?;
    let (mut width, mut height) = (init.width, init.height);
    if (width, height) != args.size {
        out.send(&client::set_desktop_size(args.size.0, args.size.1))
            .await?;
    }
    out.send(&client::enable_continuous_updates(
        true, 0, 0, width, height,
    ))
    .await?;
    out.send(&client::framebuffer_update_request(
        false, 0, 0, width, height,
    ))
    .await?;

    let began = Instant::now();
    let end = began + Duration::from_secs(args.seconds);
    let last = began + Duration::from_secs(args.seconds * 10);
    let (mut resize, mut keyframe) = (args.resize, args.keyframe);
    let mut slowed = false;
    // A file a plane where the stream is three, and the first alone where it
    // is one.
    let mut recordings: [(Option<Recording>, u32); PLANES] = Default::default();
    let mut coloured = [0u64; PLANES - 1];
    let mut keys = args
        .keys
        .then(|| BufReader::new(tokio::io::stdin()).lines());
    let mut buf = Vec::with_capacity(1 << 20);
    let mut chunk = vec![0u8; 1 << 16];
    let (mut frames, mut bytes, mut keyframes, mut second) = (0u64, 0u64, 0u64, 0u64);
    while Instant::now() < end || (frames < args.frames && Instant::now() < last) {
        let now = began.elapsed().as_secs_f64();
        if let Some((secs, to)) = resize
            && now >= secs
        {
            resize = None;
            out.send(&client::set_desktop_size(to.0, to.1)).await?;
        }
        if let Some((from, (for_secs, millis))) = args.slow
            && now >= from
            && now < from + for_secs
        {
            if !slowed {
                eprintln!("video-sink: {now:.1}s reading {millis} ms late for {for_secs} s");
                slowed = true;
            }
            tokio::time::sleep(Duration::from_millis(millis)).await;
        }
        if let Some(secs) = keyframe
            && now >= secs
        {
            keyframe = None;
            out.send(&client::framebuffer_update_request(
                false, 0, 0, width, height,
            ))
            .await?;
        }
        let typed = async {
            match &mut keys {
                Some(lines) => lines.next_line().await,
                None => std::future::pending().await,
            }
        };
        let read = tokio::select! {
            read = socket.read(&mut chunk) => read?,
            line = typed => {
                match line? {
                    Some(line) => {
                        if let Some((x, y, buttons)) = pointer(line.trim()) {
                            out.send(&client::pointer_event(buttons, x, y)).await?;
                            continue;
                        }
                        let keysym = u32::from_str_radix(line.trim(), 16).map_err(|_| format!("{line}: not a keysym in hexadecimal"))?;
                        out.send(&client::key_event(true, keysym)).await?;
                        out.send(&client::key_event(false, keysym)).await?;
                    }
                    // Nobody is left to type.
                    None => keys = None,
                }
                continue;
            }
            () = tokio::time::sleep(Duration::from_millis(100)) => continue,
        };
        if read == 0 {
            return Err("the daemon closed the connection".into());
        }
        buf.extend_from_slice(&chunk[..read]);
        let mut at = 0;
        while let Some((msg, used)) = client::parse(&buf[at..])? {
            at += used;
            match msg {
                ServerMsg::Update(rects) => {
                    for rect in rects {
                        match rect.body {
                            RectBody::Video(frame) => {
                                frames += 1;
                                bytes += frame.len() as u64;
                                let size = (rect.width, rect.height);
                                if codec == Codec::H264Planes {
                                    let planes = split_planes(&frame)?;
                                    if planes[0].is_some_and(idr) {
                                        keyframes += 1;
                                    }
                                    for (count, plane) in coloured.iter_mut().zip(&planes[1..]) {
                                        *count += u64::from(plane.is_some());
                                    }
                                    let Some(path) = &args.h264 else { continue };
                                    for (n, unit) in planes.into_iter().enumerate() {
                                        let Some(unit) = unit else { continue };
                                        let (recording, streams) = &mut recordings[n];
                                        let path = format!("{path}.{}", ["y", "u", "v"][n]);
                                        record(&path, false, recording, streams, size, unit)?;
                                    }
                                    continue;
                                }
                                if if args.vp9 {
                                    vp9_keyframe(&frame)
                                } else {
                                    idr(&frame)
                                } {
                                    keyframes += 1;
                                }
                                if let Some(path) = args.h264.as_ref().or(args.ivf.as_ref()) {
                                    let (recording, streams) = &mut recordings[0];
                                    record(path, args.vp9, recording, streams, size, &frame)?;
                                }
                            }
                            RectBody::ExtendedDesktopSize { .. } => {
                                (width, height) = (rect.width, rect.height);
                                eprintln!(
                                    "video-sink: {:.1}s desktop {width}x{height}",
                                    began.elapsed().as_secs_f64()
                                );
                                out.send(&client::enable_continuous_updates(
                                    true, 0, 0, width, height,
                                ))
                                .await?;
                                out.send(&client::framebuffer_update_request(
                                    false, 0, 0, width, height,
                                ))
                                .await?;
                            }
                            _ => {}
                        }
                    }
                }
                ServerMsg::Fence { flags, payload } if flags & FENCE_REQUEST != 0 => {
                    out.send(&client::fence(flags & !FENCE_REQUEST, &payload))
                        .await?;
                }
                _ => {}
            }
        }
        buf.drain(..at);
        let elapsed = began.elapsed().as_secs();
        if elapsed > second {
            second = elapsed;
            eprintln!(
                "video-sink: {second}s {frames} frames {bytes} bytes {keyframes} keyframes{}",
                planes(codec, coloured)
            );
        }
    }
    for (recording, _) in &mut recordings {
        if let Some(recording) = recording {
            recording.file.flush()?;
        }
    }
    eprintln!(
        "video-sink: done, {frames} frames {bytes} bytes {keyframes} keyframes{}",
        planes(codec, coloured)
    );
    Ok(())
}
