//! The client's half of the wire, which the tests read the server's with and
//! `examples/video-sink.rs` connects with: the messages a client sends, built
//! into bytes, and the server's, parsed from a byte buffer.
//!
//! This is [`crate::rfb::msg`] seen from the other end — it frames exactly what
//! wlshare sends and nothing a server of another kind might. The builders are
//! checked against [`crate::rfb::msg::parse`], and the parser against the builders
//! the daemon sends with, so neither half is tested against itself.
//!
//! Parsing is incremental, as the server's is: [`parse`] looks at the front of
//! whatever has been read and returns a message and its length, asks for more,
//! or fails. A rectangle's pixels are framed here and not decoded.

use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt as _};

use wlshare_proto::audio::{
    AUDIO_FRAME_HEADER_LEN, AudioParseError, MSG_AUDIO_FRAME, MSG_QEMU, ServerAudio,
};
use wlshare_proto::density::{Density, MSG_DENSITY};
use wlshare_proto::tiles::{MarkWhy, TileHeader, TilesParseError};
use wlshare_proto::video::{FRAME_HEADER_LEN, VideoFrameError};
use wlshare_proto::{ENCODING_AUDIO, ENCODING_TILES, ENCODING_VIDEO};

use crate::rfb::msg::{
    CLIENT_ENABLE_CONTINUOUS_UPDATES, CLIENT_FENCE, CLIENT_FRAMEBUFFER_UPDATE_REQUEST,
    CLIENT_KEY_EVENT, CLIENT_POINTER_EVENT, CLIENT_SET_DESKTOP_SIZE, CLIENT_SET_ENCODINGS,
    CLIENT_SET_PIXEL_FORMAT, FENCE_MAX_PAYLOAD, MAX_CUT_TEXT, MAX_RECT_BODY, SERVER_CUT_TEXT,
    SERVER_END_OF_CONTINUOUS_UPDATES, SERVER_FENCE, SERVER_FRAMEBUFFER_UPDATE, Screen,
};
use crate::rfb::pixel::PixelFormat;
use crate::rfb::{
    ENCODING_CURSOR, ENCODING_CURSOR_WITH_ALPHA, ENCODING_DESKTOP_SIZE,
    ENCODING_EXTENDED_DESKTOP_SIZE, ENCODING_RAW, ENCODING_ZRLE,
};

// ── Handshake ────────────────────────────────────────────────────────────────

/// The longest reason or desktop name read from a server before the session is
/// trusted with anything.
const MAX_HANDSHAKE_TEXT: usize = 64 * 1024;

/// Why the handshake ended before the session began.
#[derive(Debug, Error)]
pub enum HandshakeError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("the server speaks {0:?}, not RFB 3.8")]
    Version(String),
    #[error("the server refused the connection: {0}")]
    Refused(String),
    #[error("the login was refused: {0}")]
    Failed(String),
    #[error("the server sent {0} bytes of text where a sentence was expected")]
    TextTooLong(usize),
    #[error(transparent)]
    NotVersioned(#[from] wlshare_proto::version::VersionAnswerError),
    #[error("the server speaks wlshare protocol {0}, and this client {PROTOCOL_VERSION}", PROTOCOL_VERSION = wlshare_proto::PROTOCOL_VERSION)]
    ProtocolVersion(u8),
}

/// Read the server's version banner, which must be the one the daemon speaks.
pub async fn read_version<R: AsyncRead + Unpin>(reader: &mut R) -> Result<(), HandshakeError> {
    let mut version = [0u8; 12];
    reader.read_exact(&mut version).await?;
    if &version != crate::rfb::msg::PROTOCOL_VERSION {
        return Err(HandshakeError::Version(
            String::from_utf8_lossy(&version).trim_end().to_owned(),
        ));
    }
    Ok(())
}

/// Read the security types on offer, or the reason there are none.
pub async fn read_security_types<R: AsyncRead + Unpin>(
    reader: &mut R,
) -> Result<Vec<u8>, HandshakeError> {
    let count = usize::from(reader.read_u8().await?);
    if count == 0 {
        return Err(HandshakeError::Refused(read_text(reader).await?));
    }
    let mut types = vec![0u8; count];
    reader.read_exact(&mut types).await?;
    Ok(types)
}

/// Read the SecurityResult, and the reason behind a failed one.
pub async fn read_security_result<R: AsyncRead + Unpin>(
    reader: &mut R,
) -> Result<(), HandshakeError> {
    match reader.read_u32().await? {
        0 => Ok(()),
        _ => Err(HandshakeError::Failed(read_text(reader).await?)),
    }
}

/// What a ServerInit says: the framebuffer as it is now, the format pixels
/// arrive in until another is set, and the desktop's name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerInit {
    pub width: u16,
    pub height: u16,
    pub format: PixelFormat,
    pub name: String,
}

pub async fn read_server_init<R: AsyncRead + Unpin>(
    reader: &mut R,
) -> Result<ServerInit, HandshakeError> {
    let width = reader.read_u16().await?;
    let height = reader.read_u16().await?;
    let mut format = [0u8; 16];
    reader.read_exact(&mut format).await?;
    let name = read_text(reader).await?;
    Ok(ServerInit {
        width,
        height,
        format: PixelFormat::parse(&format),
        name,
    })
}

/// Read the server's answer to the protocol version the client's first list
/// of private encodings carried ([`wlshare_proto::version`]): the first
/// message after it, which must name this build's version. Anything else
/// first is no answer, and is not waited out to the answer's length.
pub async fn read_protocol_version<R: AsyncRead + Unpin>(
    reader: &mut R,
) -> Result<(), HandshakeError> {
    let mut answer = [0u8; wlshare_proto::version::ANSWER_LEN];
    reader.read_exact(&mut answer[..1]).await?;
    if answer[0] == 0 {
        reader.read_exact(&mut answer[1..]).await?;
    }
    match wlshare_proto::version::parse_answer(&answer)? {
        version if version == wlshare_proto::PROTOCOL_VERSION => Ok(()),
        version => Err(HandshakeError::ProtocolVersion(version)),
    }
}

async fn read_text<R: AsyncRead + Unpin>(reader: &mut R) -> Result<String, HandshakeError> {
    let len = reader.read_u32().await? as usize;
    if len > MAX_HANDSHAKE_TEXT {
        return Err(HandshakeError::TextTooLong(len));
    }
    let mut text = vec![0u8; len];
    reader.read_exact(&mut text).await?;
    Ok(String::from_utf8_lossy(&text).into_owned())
}

// ── Client messages ──────────────────────────────────────────────────────────

pub fn set_pixel_format(format: &PixelFormat) -> [u8; 20] {
    let mut msg = [0u8; 20];
    msg[0] = CLIENT_SET_PIXEL_FORMAT;
    msg[4..].copy_from_slice(&format.to_bytes());
    msg
}

/// SetEncodings, in the client's order of preference.
pub fn set_encodings(encodings: &[i32]) -> Vec<u8> {
    let mut msg = vec![CLIENT_SET_ENCODINGS, 0];
    msg.extend_from_slice(&(encodings.len() as u16).to_be_bytes());
    for encoding in encodings {
        msg.extend_from_slice(&encoding.to_be_bytes());
    }
    msg
}

fn region(kind: u8, flag: bool, x: u16, y: u16, width: u16, height: u16) -> [u8; 10] {
    let mut msg = [0u8; 10];
    msg[0] = kind;
    msg[1] = u8::from(flag);
    msg[2..4].copy_from_slice(&x.to_be_bytes());
    msg[4..6].copy_from_slice(&y.to_be_bytes());
    msg[6..8].copy_from_slice(&width.to_be_bytes());
    msg[8..10].copy_from_slice(&height.to_be_bytes());
    msg
}

pub fn framebuffer_update_request(
    incremental: bool,
    x: u16,
    y: u16,
    width: u16,
    height: u16,
) -> [u8; 10] {
    region(
        CLIENT_FRAMEBUFFER_UPDATE_REQUEST,
        incremental,
        x,
        y,
        width,
        height,
    )
}

pub fn enable_continuous_updates(
    enable: bool,
    x: u16,
    y: u16,
    width: u16,
    height: u16,
) -> [u8; 10] {
    region(
        CLIENT_ENABLE_CONTINUOUS_UPDATES,
        enable,
        x,
        y,
        width,
        height,
    )
}

/// A KeyEvent carrying an X11 keysym.
pub fn key_event(down: bool, keysym: u32) -> [u8; 8] {
    let mut msg = [0u8; 8];
    msg[0] = CLIENT_KEY_EVENT;
    msg[1] = u8::from(down);
    msg[4..].copy_from_slice(&keysym.to_be_bytes());
    msg
}

/// A PointerEvent: the button mask and the position in framebuffer pixels.
pub fn pointer_event(buttons: u8, x: u16, y: u16) -> [u8; 6] {
    let mut msg = [0u8; 6];
    msg[0] = CLIENT_POINTER_EVENT;
    msg[1] = buttons;
    msg[2..4].copy_from_slice(&x.to_be_bytes());
    msg[4..6].copy_from_slice(&y.to_be_bytes());
    msg
}

/// A ClientFence. The echo of a server's fence is its flags without
/// [`crate::rfb::msg::FENCE_REQUEST`] and its payload as it came.
pub fn fence(flags: u32, payload: &[u8]) -> Vec<u8> {
    debug_assert!(payload.len() <= FENCE_MAX_PAYLOAD);
    let mut msg = vec![CLIENT_FENCE, 0, 0, 0];
    msg.extend_from_slice(&flags.to_be_bytes());
    msg.push(payload.len() as u8);
    msg.extend_from_slice(payload);
    msg
}

/// SetDesktopSize: the framebuffer wanted, as one screen covering all of it —
/// the only layout this server accepts.
pub fn set_desktop_size(width: u16, height: u16) -> Vec<u8> {
    let screen = Screen::whole(width, height);
    let mut msg = vec![CLIENT_SET_DESKTOP_SIZE, 0];
    msg.extend_from_slice(&width.to_be_bytes());
    msg.extend_from_slice(&height.to_be_bytes());
    msg.extend_from_slice(&[1, 0]);
    msg.extend_from_slice(&screen.id.to_be_bytes());
    msg.extend_from_slice(&screen.x.to_be_bytes());
    msg.extend_from_slice(&screen.y.to_be_bytes());
    msg.extend_from_slice(&screen.width.to_be_bytes());
    msg.extend_from_slice(&screen.height.to_be_bytes());
    msg.extend_from_slice(&screen.flags.to_be_bytes());
    msg
}

/// ClientCutText carrying an Extended Clipboard body ([`crate::rfb::clipboard`]):
/// the length is the body's, negated.
pub fn client_extended_cut_text(body: &[u8]) -> Vec<u8> {
    crate::rfb::msg::extended_cut_text(crate::rfb::msg::CLIENT_CUT_TEXT, body)
}

// ── Server messages ──────────────────────────────────────────────────────────

/// What a rectangle of a FramebufferUpdate carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RectBody {
    /// Pixels in the format last set, four bytes each, rows top down.
    Raw(Vec<u8>),
    /// A ZRLE payload without its length word.
    Zrle(Vec<u8>),
    /// A frame of the video stream without its codec and length, and the
    /// codec it says it is in; the rectangle is the whole framebuffer.
    Video {
        codec: wlshare_proto::video::Codec,
        frame: Vec<u8>,
    },
    /// A rectangle of the tiles encoding ([`wlshare_proto::tiles`]).
    Tiles(TileBody),
    /// The framebuffer is now the rectangle's width and height.
    DesktopSize,
    /// The same, with the rectangle's x as the reason and its y as the status;
    /// a status other than OK answers this client's request and changes nothing.
    ExtendedDesktopSize { screens: Vec<Screen> },
    /// The pointer as pixels in the format last set and a 1-bit mask, the
    /// rectangle's x and y being the hotspot; empty for no pointer.
    Cursor { pixels: Vec<u8>, mask: Vec<u8> },
    /// The pointer as premultiplied RGBA; empty for no pointer.
    AlphaCursor(Vec<u8>),
    /// The server speaks the audio extension, which this client listed: an
    /// empty rectangle, and the only way that is ever said.
    Audio,
}

/// What a rectangle of the tiles encoding is, by its kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TileBody {
    /// A WebP of the rectangle's pixels, lossless.
    Webp(Vec<u8>),
    /// The first frame of a region's stream on `stream`, a keyframe.
    Start { stream: u8, frame: Vec<u8> },
    /// The next frame of the stream on `stream`.
    Frame { stream: u8, frame: Vec<u8> },
    /// The stream on `stream` is over.
    End { stream: u8 },
    /// What the client holds at `(x, y)`, the rectangle's size, drawn at the
    /// rectangle.
    Copy { x: u16, y: u16 },
    /// The tile the client keeps in `slot`, drawn at the rectangle.
    Cached { slot: u16 },
    /// What the client holds at the rectangle, one tile, kept in `slot`.
    Store { slot: u16 },
    /// The still stream's bytes of a planar bitmap of the rectangle's
    /// pixels, on a lossless list where the desktop is still.
    Still(Vec<u8>),
    /// A median predictor's residuals of the rectangle's pixels in three
    /// zstd frames, on a lossless list where the desktop moves.
    Median(Vec<u8>),
    /// Where the stream on `stream` moves, the rectangle, and why its region
    /// is one: none of the picture.
    Mark { stream: u8, why: MarkWhy },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rect {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
    pub body: RectBody,
}

/// A server-to-client message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerMsg {
    Update(Vec<Rect>),
    /// Latin-1 cut text, which wlshare never sends: framed so that it can be
    /// skipped, and otherwise ignored.
    CutText(Vec<u8>),
    /// An Extended Clipboard body ([`crate::rfb::clipboard`]): a `ServerCutText`
    /// with a negative length.
    ExtendedCutText(Vec<u8>),
    EndOfContinuousUpdates,
    Fence {
        flags: u32,
        payload: Vec<u8>,
    },
    /// The density extension's `OutputScale`: the framebuffer's size and the
    /// scale it is drawn at, as 16.16 fixed point.
    OutputScale {
        width: u16,
        height: u16,
        fixed: u32,
    },
    /// The audio extension: a stream is starting, and its frames follow.
    AudioBegin,
    /// The audio extension: the stream stopped.
    AudioEnd,
    /// The audio extension: one FLAC frame or one Opus packet, without its
    /// message header.
    AudioFrame(Vec<u8>),
    /// The daemon's beat ([`wlshare_proto::beat`]): it is there, with nothing
    /// else to send.
    Beat,
    /// The daemon's answer to a provide ([`wlshare_proto::clipboard`]):
    /// whether its text is the desktop's clipboard.
    ClipboardAnswer {
        taken: bool,
    },
}

/// Why a server's bytes could not be a message.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ParseError {
    #[error("unknown server message type {0}")]
    UnknownType(u8),
    #[error("a rectangle of encoding {0}, which was never asked for")]
    UnknownEncoding(i32),
    #[error("a cursor with alpha whose pixels are in encoding {0}, not Raw")]
    CursorEncoding(i32),
    #[error("a rectangle of {0} bytes is over the {MAX_RECT_BODY}-byte ceiling")]
    RectTooLong(usize),
    #[error("a cut text of {0} bytes is over the {MAX_CUT_TEXT}-byte ceiling")]
    CutTextTooLong(usize),
    #[error("a fence payload of {0} bytes is over the {FENCE_MAX_PAYLOAD}-byte ceiling")]
    FencePayloadTooLong(usize),
    #[error(transparent)]
    Audio(#[from] AudioParseError),
    #[error(transparent)]
    Video(#[from] VideoFrameError),
    #[error(transparent)]
    Tiles(#[from] TilesParseError),
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_be_bytes([b[i], b[i + 1]])
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// Parse the message at the front of `buf`.
///
/// `Ok(None)` means more bytes are needed and nothing was consumed.
pub fn parse(buf: &[u8]) -> Result<Option<(ServerMsg, usize)>, ParseError> {
    let Some(&kind) = buf.first() else {
        return Ok(None);
    };
    macro_rules! need {
        ($n:expr) => {
            if buf.len() < $n {
                return Ok(None);
            }
        };
    }
    let msg = match kind {
        SERVER_FRAMEBUFFER_UPDATE => {
            need!(4);
            let count = usize::from(u16_at(buf, 2));
            let mut at = 4;
            let mut rects = Vec::with_capacity(count);
            for _ in 0..count {
                let Some((rect, used)) = parse_rect(&buf[at..])? else {
                    return Ok(None);
                };
                rects.push(rect);
                at += used;
            }
            (ServerMsg::Update(rects), at)
        }
        SERVER_CUT_TEXT => {
            need!(8);
            let len = u32_at(buf, 4) as i32;
            let extended = len < 0;
            let len = len.unsigned_abs() as usize;
            if len > MAX_CUT_TEXT {
                return Err(ParseError::CutTextTooLong(len));
            }
            need!(8 + len);
            let body = buf[8..8 + len].to_vec();
            (
                if extended {
                    ServerMsg::ExtendedCutText(body)
                } else {
                    ServerMsg::CutText(body)
                },
                8 + len,
            )
        }
        SERVER_END_OF_CONTINUOUS_UPDATES => (ServerMsg::EndOfContinuousUpdates, 1),
        SERVER_FENCE => {
            need!(9);
            let len = usize::from(buf[8]);
            if len > FENCE_MAX_PAYLOAD {
                return Err(ParseError::FencePayloadTooLong(len));
            }
            need!(9 + len);
            (
                ServerMsg::Fence {
                    flags: u32_at(buf, 4),
                    payload: buf[9..9 + len].to_vec(),
                },
                9 + len,
            )
        }
        wlshare_proto::beat::MSG_BEAT => (ServerMsg::Beat, wlshare_proto::beat::parse(buf)),
        wlshare_proto::clipboard::MSG_CLIPBOARD_ANSWER => {
            let Some((taken, used)) = wlshare_proto::clipboard::parse(buf) else {
                return Ok(None);
            };
            (ServerMsg::ClipboardAnswer { taken }, used)
        }
        MSG_DENSITY => {
            let Some((
                Density {
                    width,
                    height,
                    fixed,
                },
                used,
            )) = Density::parse(buf)
            else {
                return Ok(None);
            };
            (
                ServerMsg::OutputScale {
                    width,
                    height,
                    fixed,
                },
                used,
            )
        }
        MSG_QEMU => match wlshare_proto::audio::parse_server(buf)? {
            None => return Ok(None),
            Some((ServerAudio::Begin, used)) => (ServerMsg::AudioBegin, used),
            Some((ServerAudio::End, used)) => (ServerMsg::AudioEnd, used),
        },
        MSG_AUDIO_FRAME => {
            let Some(header) = buf.first_chunk() else {
                return Ok(None);
            };
            let len = wlshare_proto::audio::frame_len(header)?;
            need!(AUDIO_FRAME_HEADER_LEN + len);
            (
                ServerMsg::AudioFrame(
                    buf[AUDIO_FRAME_HEADER_LEN..AUDIO_FRAME_HEADER_LEN + len].to_vec(),
                ),
                AUDIO_FRAME_HEADER_LEN + len,
            )
        }
        other => return Err(ParseError::UnknownType(other)),
    };
    Ok(Some(msg))
}

/// One rectangle at the front of `buf`: its header, and the body its encoding
/// says follows.
fn parse_rect(buf: &[u8]) -> Result<Option<(Rect, usize)>, ParseError> {
    if buf.len() < 12 {
        return Ok(None);
    }
    let (x, y, width, height) = (
        u16_at(buf, 0),
        u16_at(buf, 2),
        u16_at(buf, 4),
        u16_at(buf, 6),
    );
    let encoding = u32_at(buf, 8) as i32;
    let pixels = usize::from(width) * usize::from(height) * 4;
    // Take `len` bytes at `from`, or ask for more.
    let take = |from: usize, len: usize| -> Result<Option<Vec<u8>>, ParseError> {
        if len > MAX_RECT_BODY {
            return Err(ParseError::RectTooLong(len));
        }
        Ok(buf.get(from..from + len).map(<[u8]>::to_vec))
    };
    let (body, used) = match encoding {
        ENCODING_RAW => {
            let Some(raw) = take(12, pixels)? else {
                return Ok(None);
            };
            (RectBody::Raw(raw), 12 + pixels)
        }
        ENCODING_ZRLE => {
            if buf.len() < 16 {
                return Ok(None);
            }
            let len = u32_at(buf, 12) as usize;
            let Some(payload) = take(16, len)? else {
                return Ok(None);
            };
            (RectBody::Zrle(payload), 16 + len)
        }
        ENCODING_VIDEO => {
            let Some(header) = buf[12..].first_chunk::<FRAME_HEADER_LEN>() else {
                return Ok(None);
            };
            let (codec, len) = wlshare_proto::video::parse_frame_header(header)?;
            let at = 12 + FRAME_HEADER_LEN;
            let Some(frame) = take(at, len)? else {
                return Ok(None);
            };
            (RectBody::Video { codec, frame }, at + len)
        }
        ENCODING_TILES => {
            let Some((header, used)) = TileHeader::parse(&buf[12..])? else {
                return Ok(None);
            };
            let at = 12 + used;
            let body = |len: usize| take(at, len);
            match header {
                TileHeader::Webp { len } => {
                    let Some(webp) = body(len)? else {
                        return Ok(None);
                    };
                    (RectBody::Tiles(TileBody::Webp(webp)), at + len)
                }
                TileHeader::Start { stream, len } => {
                    let Some(frame) = body(len)? else {
                        return Ok(None);
                    };
                    (RectBody::Tiles(TileBody::Start { stream, frame }), at + len)
                }
                TileHeader::Frame { stream, len } => {
                    let Some(frame) = body(len)? else {
                        return Ok(None);
                    };
                    (RectBody::Tiles(TileBody::Frame { stream, frame }), at + len)
                }
                TileHeader::End { stream } => (RectBody::Tiles(TileBody::End { stream }), at),
                TileHeader::Copy { x, y } => (RectBody::Tiles(TileBody::Copy { x, y }), at),
                TileHeader::Cached { slot } => (RectBody::Tiles(TileBody::Cached { slot }), at),
                TileHeader::Store { slot } => (RectBody::Tiles(TileBody::Store { slot }), at),
                TileHeader::Mark { stream, why } => {
                    (RectBody::Tiles(TileBody::Mark { stream, why }), at)
                }
                TileHeader::Still { len } => {
                    let Some(bytes) = body(len)? else {
                        return Ok(None);
                    };
                    (RectBody::Tiles(TileBody::Still(bytes)), at + len)
                }
                TileHeader::Median { len } => {
                    let Some(planes) = body(len)? else {
                        return Ok(None);
                    };
                    (RectBody::Tiles(TileBody::Median(planes)), at + len)
                }
            }
        }
        ENCODING_DESKTOP_SIZE => (RectBody::DesktopSize, 12),
        ENCODING_EXTENDED_DESKTOP_SIZE => {
            if buf.len() < 16 {
                return Ok(None);
            }
            let count = usize::from(buf[12]);
            if buf.len() < 16 + 16 * count {
                return Ok(None);
            }
            let screens = (0..count)
                .map(|i| {
                    let o = 16 + 16 * i;
                    Screen {
                        id: u32_at(buf, o),
                        x: u16_at(buf, o + 4),
                        y: u16_at(buf, o + 6),
                        width: u16_at(buf, o + 8),
                        height: u16_at(buf, o + 10),
                        flags: u32_at(buf, o + 12),
                    }
                })
                .collect();
            (RectBody::ExtendedDesktopSize { screens }, 16 + 16 * count)
        }
        ENCODING_CURSOR => {
            let mask_len = usize::from(width).div_ceil(8) * usize::from(height);
            let Some(body) = take(12, pixels + mask_len)? else {
                return Ok(None);
            };
            let mask = body[pixels..].to_vec();
            let mut body = body;
            body.truncate(pixels);
            (
                RectBody::Cursor { pixels: body, mask },
                12 + pixels + mask_len,
            )
        }
        ENCODING_CURSOR_WITH_ALPHA => {
            if buf.len() < 16 {
                return Ok(None);
            }
            let inner = u32_at(buf, 12) as i32;
            if inner != ENCODING_RAW {
                return Err(ParseError::CursorEncoding(inner));
            }
            let Some(rgba) = take(16, pixels)? else {
                return Ok(None);
            };
            (RectBody::AlphaCursor(rgba), 16 + pixels)
        }
        ENCODING_AUDIO => (RectBody::Audio, 12),
        other => return Err(ParseError::UnknownEncoding(other)),
    };
    Ok(Some((
        Rect {
            x,
            y,
            width,
            height,
            body,
        },
        used,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wlshare_proto::audio::{
        AudioFormat, MAX_AUDIO_FRAME, SampleFormat, audio_begin, audio_end, audio_rect,
    };
    use wlshare_proto::tiles::{
        KIND_CACHED, KIND_COPY, KIND_END, KIND_FRAME, KIND_MARK, KIND_MEDIAN, KIND_START,
        KIND_STILL, KIND_STORE, KIND_WEBP,
    };

    use crate::rfb::audio::FlacEncoder;
    use crate::rfb::cursor::{CursorImage, alpha_cursor_rect, cursor_rect};
    use crate::rfb::msg::{self, ClientMsg};

    /// Every builder, read back by the parser the server reads clients with.
    #[test]
    fn the_server_parses_what_the_client_builds() {
        let parsed = |bytes: &[u8]| {
            let (m, n) = msg::parse(bytes).unwrap().unwrap();
            assert_eq!(n, bytes.len(), "{m:?} is the whole message");
            m
        };
        let rgbx = PixelFormat {
            red_shift: 0,
            green_shift: 8,
            blue_shift: 16,
            ..PixelFormat::NATIVE
        };
        assert_eq!(
            parsed(&set_pixel_format(&rgbx)),
            ClientMsg::SetPixelFormat(rgbx)
        );
        assert_eq!(
            parsed(&set_encodings(&[
                ENCODING_ZRLE,
                ENCODING_CURSOR,
                wlshare_proto::ENCODING_DENSITY
            ])),
            ClientMsg::SetEncodings(vec![16, -239, 0x574c_5348])
        );
        assert_eq!(
            parsed(&framebuffer_update_request(true, 1, 2, 3456, 1802)),
            ClientMsg::FramebufferUpdateRequest {
                incremental: true,
                x: 1,
                y: 2,
                width: 3456,
                height: 1802
            }
        );
        assert_eq!(
            parsed(&enable_continuous_updates(true, 0, 0, 8, 4)),
            ClientMsg::EnableContinuousUpdates {
                enable: true,
                x: 0,
                y: 0,
                width: 8,
                height: 4
            }
        );
        assert_eq!(
            parsed(&key_event(true, 0xFFEB)),
            ClientMsg::KeyEvent {
                down: true,
                keysym: 0xFFEB
            }
        );
        assert_eq!(
            parsed(&key_event(false, 0x0100_20AC)),
            ClientMsg::KeyEvent {
                down: false,
                keysym: 0x0100_20AC
            }
        );
        assert_eq!(
            parsed(&pointer_event(0b101, 300, 20)),
            ClientMsg::PointerEvent {
                buttons: 5,
                x: 300,
                y: 20
            }
        );
        assert_eq!(
            parsed(&wlshare_proto::pointer::pointer(1, -40, 70_000)),
            ClientMsg::Pointer {
                buttons: 1,
                x: -40,
                y: 70_000
            }
        );
        assert_eq!(
            parsed(&wlshare_proto::scroll::scroll(48, -700)),
            ClientMsg::Scroll { dx: 48, dy: -700 }
        );
        assert_eq!(
            parsed(&wlshare_proto::tiles::cache_empty()),
            ClientMsg::CacheEmpty
        );
        assert_eq!(
            parsed(&fence(msg::FENCE_BLOCK_BEFORE, &[0, 0, 0, 9])),
            ClientMsg::Fence {
                flags: 1,
                payload: vec![0, 0, 0, 9]
            }
        );
        assert_eq!(
            parsed(&set_desktop_size(3456, 1802)),
            ClientMsg::SetDesktopSize {
                width: 3456,
                height: 1802,
                screens: vec![Screen::whole(3456, 1802)]
            }
        );
        assert_eq!(
            parsed(&wlshare_proto::density::client_density(2592, 1350, 1.5)),
            ClientMsg::ClientDensity {
                width: 2592,
                height: 1350,
                fixed: 0x0001_8000
            }
        );
        assert_eq!(
            parsed(&client_extended_cut_text(&[2, 0, 0, 1])),
            ClientMsg::ExtendedCutText(vec![2, 0, 0, 1])
        );
        use wlshare_proto::audio::{disable, enable, set_bitrate, set_format};
        assert_eq!(parsed(&enable()), ClientMsg::AudioEnable);
        assert_eq!(parsed(&disable()), ClientMsg::AudioDisable);
        for sample in [
            SampleFormat::U8,
            SampleFormat::S8,
            SampleFormat::U16,
            SampleFormat::S16,
        ] {
            let format = AudioFormat {
                sample,
                channels: 1,
                frequency: 44_100,
            };
            assert_eq!(parsed(&set_format(format)), ClientMsg::AudioFormat(format));
        }
        let format = AudioFormat {
            sample: SampleFormat::S16,
            channels: 2,
            frequency: 48_000,
        };
        assert_eq!(parsed(&set_format(format)), ClientMsg::AudioFormat(format));
        assert_eq!(
            parsed(&set_bitrate(64_000)),
            ClientMsg::AudioBitrate(64_000)
        );
    }

    #[test]
    fn the_client_parses_what_the_server_builds() {
        let (m, n) = parse(&msg::end_of_continuous_updates()).unwrap().unwrap();
        assert_eq!((m, n), (ServerMsg::EndOfContinuousUpdates, 1));
        let wire = msg::fence(msg::FENCE_REQUEST, &[0, 0, 0, 7]);
        assert_eq!(
            parse(&wire).unwrap().unwrap(),
            (
                ServerMsg::Fence {
                    flags: msg::FENCE_REQUEST,
                    payload: vec![0, 0, 0, 7]
                },
                wire.len()
            )
        );
        let wire = msg::server_extended_cut_text(&[8, 0, 0, 1]);
        assert_eq!(
            parse(&wire).unwrap().unwrap(),
            (ServerMsg::ExtendedCutText(vec![8, 0, 0, 1]), wire.len())
        );
        let latin1 = [3, 0, 0, 0, 0, 0, 0, 2, 0xE9, b'a'];
        assert_eq!(
            parse(&latin1).unwrap().unwrap(),
            (ServerMsg::CutText(vec![0xE9, b'a']), latin1.len())
        );
        let wire = wlshare_proto::density::output_scale(3456, 1802, 2.0);
        assert_eq!(
            parse(&wire).unwrap().unwrap(),
            (
                ServerMsg::OutputScale {
                    width: 3456,
                    height: 1802,
                    fixed: 0x0002_0000
                },
                10
            )
        );
        assert_eq!(parse(&[7]), Err(ParseError::UnknownType(7)));
    }

    /// The audio extension as the daemon sends it: the announcement, begin and
    /// end, and a frame the encoder made, each whole or not at all.
    #[test]
    fn the_client_parses_the_audio_the_server_builds() {
        let mut wire = msg::update_header(1).to_vec();
        wire.extend_from_slice(&audio_rect());
        let (m, n) = parse(&wire).unwrap().unwrap();
        assert_eq!(
            (m, n),
            (
                ServerMsg::Update(vec![Rect {
                    x: 0,
                    y: 0,
                    width: 0,
                    height: 0,
                    body: RectBody::Audio
                }]),
                wire.len()
            )
        );

        assert_eq!(
            parse(&audio_begin()).unwrap().unwrap(),
            (ServerMsg::AudioBegin, 4)
        );
        assert_eq!(
            parse(&audio_end()).unwrap().unwrap(),
            (ServerMsg::AudioEnd, 4)
        );
        assert_eq!(parse(&audio_begin()[..3]), Ok(None));

        let format = AudioFormat {
            sample: SampleFormat::S16,
            channels: 2,
            frequency: 48_000,
        };
        let frames = FlacEncoder::new(format)
            .unwrap()
            .push(&vec![0; format.block_frames() * format.frame_bytes()])
            .unwrap();
        let mut wire = frames[0].clone();
        let whole = wire.len();
        wire.push(0xFF);
        for short in 0..whole {
            assert_eq!(parse(&wire[..short]), Ok(None), "{short} of {whole} bytes");
        }
        assert_eq!(
            parse(&wire).unwrap().unwrap(),
            (ServerMsg::AudioFrame(frames[0][8..].to_vec()), whole)
        );
    }

    /// A QEMU submessage or operation that cannot be measured leaves the stream
    /// where nothing recovers it, and a frame length past any frame is a server
    /// that has lost its framing: all three end the connection.
    #[test]
    fn audio_that_cannot_be_framed_is_fatal() {
        assert_eq!(
            parse(&[255, 2, 0, 0]),
            Err(ParseError::Audio(AudioParseError::UnknownSubmessage(2)))
        );
        // QEMU's own raw data, which this extension never sends.
        assert_eq!(
            parse(&[255, 1, 0, 2]),
            Err(ParseError::Audio(AudioParseError::UnknownOperation(2)))
        );
        let mut wire = vec![0xE4, 0, 0, 0];
        wire.extend_from_slice(&(MAX_AUDIO_FRAME as u32 + 1).to_be_bytes());
        assert_eq!(
            parse(&wire),
            Err(ParseError::Audio(AudioParseError::FrameTooLong(
                MAX_AUDIO_FRAME + 1
            )))
        );
    }

    /// One update with a rectangle of every kind, fed a byte short at every
    /// length: nothing is consumed until all of it is there, and the byte after
    /// it is left alone.
    #[test]
    fn an_update_of_every_rectangle_parses_whole_or_not_at_all() {
        let image = CursorImage::cropped(2, 1, (1, 0), &[255, 0, 0, 255, 0, 0, 128, 128]).unwrap();
        let mut wire = msg::update_header(17).to_vec();
        wire.extend_from_slice(&msg::rect_header(3, 4, 2, 1, ENCODING_RAW));
        wire.extend_from_slice(&[1, 2, 3, 0, 4, 5, 6, 0]);
        wire.extend_from_slice(&msg::rect_header(0, 0, 64, 64, ENCODING_ZRLE));
        wire.extend_from_slice(&[0, 0, 0, 3, 0xAA, 0xBB, 0xCC]);
        wire.extend_from_slice(&msg::desktop_size_rect(800, 600));
        wire.extend_from_slice(&msg::extended_desktop_size_rect(
            msg::EDS_REASON_THIS_CLIENT,
            msg::EDS_STATUS_PROHIBITED,
            800,
            600,
            &[Screen::whole(800, 600)],
        ));
        wire.extend_from_slice(&alpha_cursor_rect(Some(&image)));
        wire.extend_from_slice(&cursor_rect(&PixelFormat::NATIVE, Some(&image)));
        wire.extend_from_slice(&msg::rect_header(0, 0, 800, 600, ENCODING_VIDEO));
        // HEVC's byte, the length, and the frame.
        wire.extend_from_slice(&[2, 0, 0, 0, 2, 0x82, 0x49]);
        wire.extend_from_slice(&msg::rect_header(64, 0, 64, 64, ENCODING_TILES));
        wire.extend_from_slice(&[KIND_WEBP, 0, 0, 0, 2, 0x52, 0x49]);
        wire.extend_from_slice(&msg::rect_header(0, 64, 320, 192, ENCODING_TILES));
        wire.extend_from_slice(&[KIND_START, 2, 0, 0, 0, 1, 0x82]);
        wire.extend_from_slice(&msg::rect_header(0, 64, 320, 192, ENCODING_TILES));
        wire.extend_from_slice(&[KIND_FRAME, 2, 0, 0, 0, 1, 0x86]);
        wire.extend_from_slice(&msg::rect_header(6, 70, 308, 180, ENCODING_TILES));
        wire.extend_from_slice(&[KIND_MARK, 2, 1]);
        wire.extend_from_slice(&msg::rect_header(0, 64, 320, 192, ENCODING_TILES));
        wire.extend_from_slice(&[KIND_END, 2]);
        wire.extend_from_slice(&msg::rect_header(0, 0, 320, 160, ENCODING_TILES));
        wire.extend_from_slice(&[KIND_COPY, 0, 0, 0, 40]);
        wire.extend_from_slice(&msg::rect_header(64, 64, 64, 64, ENCODING_TILES));
        wire.extend_from_slice(&[KIND_STORE, 0x0F, 0xFF]);
        wire.extend_from_slice(&msg::rect_header(128, 64, 64, 64, ENCODING_TILES));
        wire.extend_from_slice(&[KIND_CACHED, 0, 7]);
        wire.extend_from_slice(&msg::rect_header(128, 128, 64, 64, ENCODING_TILES));
        wire.extend_from_slice(&[KIND_STILL, 0, 0, 0, 2, 0x28, 0xB5]);
        wire.extend_from_slice(&msg::rect_header(192, 128, 64, 64, ENCODING_TILES));
        wire.extend_from_slice(&[KIND_MEDIAN, 0, 0, 0, 3, 0x28, 0xB5, 0x2F]);
        let whole = wire.len();
        wire.push(0xFF);

        for short in 0..whole {
            assert_eq!(parse(&wire[..short]), Ok(None), "{short} of {whole} bytes");
        }
        let (m, n) = parse(&wire).unwrap().unwrap();
        assert_eq!(n, whole);
        let ServerMsg::Update(rects) = m else {
            panic!("an update")
        };
        assert_eq!(
            rects[0],
            Rect {
                x: 3,
                y: 4,
                width: 2,
                height: 1,
                body: RectBody::Raw(vec![1, 2, 3, 0, 4, 5, 6, 0])
            }
        );
        assert_eq!(rects[1].body, RectBody::Zrle(vec![0xAA, 0xBB, 0xCC]));
        assert_eq!(
            (rects[2].width, rects[2].height, &rects[2].body),
            (800, 600, &RectBody::DesktopSize)
        );
        assert_eq!(
            (rects[3].x, rects[3].y),
            (msg::EDS_REASON_THIS_CLIENT, msg::EDS_STATUS_PROHIBITED)
        );
        assert_eq!(
            rects[3].body,
            RectBody::ExtendedDesktopSize {
                screens: vec![Screen::whole(800, 600)]
            }
        );
        assert_eq!((rects[4].x, rects[4].y), (1, 0), "the hotspot");
        assert_eq!(
            rects[4].body,
            RectBody::AlphaCursor(vec![255, 0, 0, 255, 0, 0, 128, 128])
        );
        // Opaque red, and half-transparent blue divided back out; both in the mask.
        assert_eq!(
            rects[5].body,
            RectBody::Cursor {
                pixels: vec![0, 0, 255, 0, 255, 0, 0, 0],
                mask: vec![0b1100_0000]
            }
        );
        assert_eq!(
            rects[6],
            Rect {
                x: 0,
                y: 0,
                width: 800,
                height: 600,
                body: RectBody::Video {
                    codec: wlshare_proto::video::Codec::Hevc,
                    frame: vec![0x82, 0x49]
                }
            }
        );
        assert_eq!(
            rects[7],
            Rect {
                x: 64,
                y: 0,
                width: 64,
                height: 64,
                body: RectBody::Tiles(TileBody::Webp(vec![0x52, 0x49]))
            }
        );
        assert_eq!(
            rects[8].body,
            RectBody::Tiles(TileBody::Start {
                stream: 2,
                frame: vec![0x82]
            })
        );
        assert_eq!(
            rects[9].body,
            RectBody::Tiles(TileBody::Frame {
                stream: 2,
                frame: vec![0x86]
            })
        );
        assert_eq!(
            rects[10],
            Rect {
                x: 6,
                y: 70,
                width: 308,
                height: 180,
                body: RectBody::Tiles(TileBody::Mark {
                    stream: 2,
                    why: MarkWhy::Burst
                })
            }
        );
        assert_eq!(
            (rects[11].width, &rects[11].body),
            (320, &RectBody::Tiles(TileBody::End { stream: 2 }))
        );
        assert_eq!(
            rects[12],
            Rect {
                x: 0,
                y: 0,
                width: 320,
                height: 160,
                body: RectBody::Tiles(TileBody::Copy { x: 0, y: 40 })
            }
        );
        assert_eq!(
            rects[13],
            Rect {
                x: 64,
                y: 64,
                width: 64,
                height: 64,
                body: RectBody::Tiles(TileBody::Store { slot: 4095 })
            }
        );
        assert_eq!(
            rects[14],
            Rect {
                x: 128,
                y: 64,
                width: 64,
                height: 64,
                body: RectBody::Tiles(TileBody::Cached { slot: 7 })
            }
        );
        assert_eq!(
            rects[15],
            Rect {
                x: 128,
                y: 128,
                width: 64,
                height: 64,
                body: RectBody::Tiles(TileBody::Still(vec![0x28, 0xB5]))
            }
        );
        assert_eq!(
            rects[16],
            Rect {
                x: 192,
                y: 128,
                width: 64,
                height: 64,
                body: RectBody::Tiles(TileBody::Median(vec![0x28, 0xB5, 0x2F]))
            }
        );
    }

    #[test]
    fn a_rectangle_nobody_asked_for_is_fatal() {
        let mut wire = msg::update_header(1).to_vec();
        wire.extend_from_slice(&msg::rect_header(0, 0, 1, 1, 5));
        assert_eq!(parse(&wire), Err(ParseError::UnknownEncoding(5)));
        let mut wire = msg::update_header(1).to_vec();
        wire.extend_from_slice(&msg::rect_header(0, 0, 1, 1, ENCODING_ZRLE));
        wire.extend_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(
            parse(&wire),
            Err(ParseError::RectTooLong(u32::MAX as usize))
        );
        let mut wire = msg::update_header(1).to_vec();
        wire.extend_from_slice(&msg::rect_header(0, 0, 1, 1, ENCODING_TILES));
        wire.push(11);
        assert_eq!(
            parse(&wire),
            Err(ParseError::Tiles(TilesParseError::UnknownKind(11)))
        );
        let mut wire = msg::update_header(1).to_vec();
        wire.extend_from_slice(&msg::rect_header(0, 0, 64, 64, ENCODING_TILES));
        wire.extend_from_slice(&[KIND_CACHED, 0x10, 0]);
        assert_eq!(
            parse(&wire),
            Err(ParseError::Tiles(TilesParseError::Slot(4096)))
        );
    }

    #[tokio::test]
    async fn the_handshake_reads_what_the_server_writes() {
        let mut wire = msg::PROTOCOL_VERSION.to_vec();
        wire.extend(msg::security_types(&[129, 5]));
        wire.extend(msg::security_ok());
        wire.extend(msg::server_init(1024, 768, &PixelFormat::NATIVE, "wlshare"));
        let mut reader = wire.as_slice();
        read_version(&mut reader).await.unwrap();
        assert_eq!(
            read_security_types(&mut reader).await.unwrap(),
            vec![129, 5]
        );
        read_security_result(&mut reader).await.unwrap();
        let init = read_server_init(&mut reader).await.unwrap();
        assert_eq!(
            init,
            ServerInit {
                width: 1024,
                height: 768,
                format: PixelFormat::NATIVE,
                name: "wlshare".to_owned()
            }
        );
        assert!(reader.is_empty());

        let refusal = msg::security_refusal("this server speaks RFB 3.8 only");
        let err = read_security_types(&mut refusal.as_slice())
            .await
            .unwrap_err();
        assert!(
            matches!(&err, HandshakeError::Refused(r) if r == "this server speaks RFB 3.8 only"),
            "{err}"
        );
        let failed = msg::security_failed("authentication failed");
        let err = read_security_result(&mut failed.as_slice())
            .await
            .unwrap_err();
        assert!(
            matches!(&err, HandshakeError::Failed(r) if r == "authentication failed"),
            "{err}"
        );
        let err = read_version(&mut b"RFB 003.003\n".as_slice())
            .await
            .unwrap_err();
        assert!(
            matches!(&err, HandshakeError::Version(v) if v == "RFB 003.003"),
            "{err}"
        );
    }

    #[tokio::test]
    async fn the_protocol_version_is_read_as_the_server_answers_it() {
        use wlshare_proto::{PROTOCOL_VERSION, version};
        read_protocol_version(&mut version::answer(PROTOCOL_VERSION).as_slice())
            .await
            .unwrap();
        let other = version::answer(PROTOCOL_VERSION + 1);
        let err = read_protocol_version(&mut other.as_slice())
            .await
            .unwrap_err();
        assert!(
            matches!(err, HandshakeError::ProtocolVersion(v) if v == PROTOCOL_VERSION + 1),
            "{err}"
        );
        // A daemon from before the versions answered the density request first.
        let density = wlshare_proto::density::output_scale(1024, 768, 1.0);
        let err = read_protocol_version(&mut density.as_slice())
            .await
            .unwrap_err();
        assert!(matches!(err, HandshakeError::NotVersioned(_)), "{err}");
    }
}
