//! The encoders an agent opens its streams by, as the daemon would open its
//! own: H.264 by the hardware where the agent has some and the daemon
//! prefers it ([`Coding::hardware`]), else by libx264, set for what the
//! pictures' luma holds; and HEVC at 4:4:4 by the mock that stands in the
//! place of the hardware encoder of it. The hardware is VA-API's on Linux
//! and VideoToolbox's on a Mac, where the tiles' regions are libx264's all
//! the same.

use std::sync::Arc;

use crate::agent::link::{Codec, Coding};
use crate::agent::serve::{Open, Streams};
use crate::h264::{Backend, x264};
use crate::hevc;

/// An agent's hardware H.264 encoder: on Linux its render node and whether
/// the low-power encoder is the one that works ([`vaapi::find`]).
#[cfg(target_os = "linux")]
pub type Hardware = (std::path::PathBuf, bool);

/// An agent's hardware H.264 encoder: on a Mac VideoToolbox's
/// ([`videotoolbox::find`]).
#[cfg(target_os = "macos")]
pub type Hardware = videotoolbox::Hardware;

#[cfg(target_os = "linux")]
use crate::h264::vaapi;
#[cfg(target_os = "macos")]
use crate::h264::videotoolbox;

/// What opens the streams of an agent whose hardware H.264 encoder is
/// `hardware`, none where it has none. On Linux, a display for the daemon
/// the agent is coding for, opened as it takes its first H.264 stream by the
/// hardware and closed with its last stream: its streams share it, as a
/// session's share theirs, and none waits on the driver being loaded again.
/// On a Mac each hardware stream is a VideoToolbox session of its own. A
/// stream by libx264 opens none, nor one in HEVC at 4:4:4.
pub fn encoders(hardware: Option<Hardware>) -> Arc<Open> {
    Arc::new(move || {
        let hardware = hardware.clone();
        #[cfg(target_os = "linux")]
        let display = std::sync::Mutex::new(None::<Arc<vaapi::Display>>);
        Ok(Arc::new(move |codec, coding: Coding, coded| {
            Ok(match (codec, &hardware) {
                #[cfg(target_os = "linux")]
                (Codec::H264, Some((device, low_power))) if coding.hardware => {
                    let display = {
                        let mut display = display
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        match &*display {
                            Some(opened) => opened.clone(),
                            None => display
                                .insert(Arc::new(vaapi::Display::open(device)?))
                                .clone(),
                        }
                    };
                    Box::new(vaapi::Stream::open(display, *low_power, coded)?) as Box<dyn Backend>
                }
                // Not the tiles' regions, whose shapes VideoToolbox refuses
                // some of ([`crate::agent::link::REGION`]).
                #[cfg(target_os = "macos")]
                (Codec::H264, Some(found)) if coding.hardware && !coding.region => {
                    Box::new(videotoolbox::Stream::open(found, coded)?) as Box<dyn Backend>
                }
                (Codec::H264, _) => Box::new(x264::Stream::open(coded, coding.samples)?),
                (Codec::Hevc, _) => Box::new(hevc::Mock::open(coded)?),
            })
        }) as Arc<Streams>)
    })
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use crate::agent::client::{Agent, Stream};
    use crate::agent::serve::serve;
    use crate::h264::videotoolbox::tests::{Scratch, decode, draw, held_to, picture};
    use crate::h264::{Format, Planes};
    use std::net::TcpListener;

    const KEY: &[u8] = b"a key for the tests' agent";

    /// An agent on loopback in front of `hardware`'s encoders, as the
    /// binary runs one, network only: its address.
    fn agent(hardware: Option<Hardware>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let allowed = vec!["127.0.0.1/32".parse().unwrap()];
        std::thread::spawn(move || serve(listener, KEY.into(), allowed, None, encoders(hardware)));
        address
    }

    /// Frames of a moving picture coded through `agent`, an IDR asked at
    /// the fifth: each access unit, and the picture it was of.
    fn through(agent: &Agent) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
        let (w, h) = (322u16, 182u16);
        let mut stream = Stream::open(agent, Codec::H264, (w.into(), h.into())).unwrap();
        let mut planes = stream.planes(w, h);
        let (mut units, mut pictures) = (Vec::new(), Vec::new());
        for t in 0..10 {
            draw(&mut planes, t);
            planes.touch((0, 0), planes.coded);
            let mut unit = Vec::new();
            assert!(stream.frame(&mut planes, t == 5, 20, &mut unit).unwrap());
            planes.coded_frame();
            units.push(unit);
            pictures.push(picture(&planes));
        }
        (units, pictures)
    }

    /// A daemon that prefers the hardware has its stream coded by a Mac's
    /// VideoToolbox through the agent: an IDR first and where asked, P
    /// frames between, and the frames decode to the pictures it sent.
    /// Passes with a word where this Mac has no encoder.
    #[test]
    fn a_macs_agent_codes_by_videotoolbox_for_a_daemon_preferring_the_hardware() {
        let Some(hardware) = crate::h264::videotoolbox::find() else {
            assert!(
                !crate::h264::videotoolbox::required(),
                "WLSHARE_REQUIRE_VIDEOTOOLBOX is set, and no VideoToolbox H.264 encoder works"
            );
            eprintln!("no VideoToolbox H.264 encoder on this Mac; the agent's is not exercised");
            return;
        };
        let (units, pictures) = through(&Agent::new(agent(Some(hardware)), KEY.to_vec()));
        for (t, unit) in units.iter().enumerate() {
            assert_eq!(
                crate::h264::nal_types(unit).contains(&5),
                t == 0 || t == 5,
                "frame {t}"
            );
        }
        let Some(decoded) = decode(&Scratch::new("agent"), &units.concat()) else {
            eprintln!("no ffmpeg on the path; the stream is not decoded");
            return;
        };
        held_to(&decoded, &pictures, 38.0);
    }

    /// A picture past what the hardware codes, 8192x5120 being past every
    /// H.264 level, is refused as its stream opens, saying its size, and not
    /// on its first frame. Passes with a word where this Mac has no encoder.
    #[test]
    fn a_macs_agent_refuses_a_picture_too_large_for_its_hardware_as_the_stream_opens() {
        let Some(hardware) = crate::h264::videotoolbox::find() else {
            assert!(
                !crate::h264::videotoolbox::required(),
                "WLSHARE_REQUIRE_VIDEOTOOLBOX is set, and no VideoToolbox H.264 encoder works"
            );
            eprintln!("no VideoToolbox H.264 encoder on this Mac; its sizes are not tried");
            return;
        };
        let agent = Agent::new(agent(Some(hardware)), KEY.to_vec());
        let Err(why) = Stream::open(&agent, Codec::H264, (8192, 5120)) else {
            panic!("an 8192x5120 stream opened on VideoToolbox");
        };
        let why = format!("{why:#}");
        assert!(why.contains("codes no 8192x5120 picture"), "{why}");
        // And the agent codes the next stream, of a size it takes.
        Stream::open(&agent, Codec::H264, (1920, 1080)).unwrap();
    }

    /// A daemon that prefers software has its stream coded by libx264 on
    /// the Mac, byte for byte the stream libx264 codes there without the
    /// agent, hardware or none.
    #[test]
    fn a_macs_agent_codes_by_libx264_for_a_daemon_preferring_software() {
        let hardware = crate::h264::videotoolbox::find();
        coded_by_libx264(&Agent::new(agent(hardware), KEY.to_vec()).software());
    }

    /// A region of the tiles is coded by libx264 on the Mac, byte for byte,
    /// for a daemon that prefers the hardware all the same, hardware or
    /// none: VideoToolbox refuses some of the shapes a region can be.
    #[test]
    fn a_macs_agent_codes_the_tiles_regions_by_libx264() {
        let hardware = crate::h264::videotoolbox::find();
        let agent = Agent::new(agent(hardware), KEY.to_vec()).regions();
        assert!(agent.prefers_hardware());
        coded_by_libx264(&agent);
    }

    /// The stream `agent` codes ([`through`]) is byte for byte the one
    /// libx264 codes on this Mac without it.
    fn coded_by_libx264(agent: &Agent) {
        let (units, _) = through(agent);
        let (w, h) = (322u16, 182u16);
        let mut direct = x264::Stream::open((w.into(), h.into()), x264::Samples::Luma).unwrap();
        let mut planes = Planes::new(Format::Nv12, w, h);
        for (t, unit) in units.iter().enumerate() {
            draw(&mut planes, t);
            planes.touch((0, 0), planes.coded);
            let mut own = Vec::new();
            assert!(direct.frame(&mut planes, t == 5, 20, &mut own).unwrap());
            planes.coded_frame();
            assert!(*unit == own, "frame {t}: the agent's libx264 coded another");
        }
    }
}
