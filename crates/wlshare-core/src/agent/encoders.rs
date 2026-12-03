//! The encoders an agent opens its streams by, as the daemon would open its
//! own: H.264 by the hardware where the agent has some and the daemon
//! prefers it ([`Coding::hardware`]), else by libx264, set for what the
//! pictures' luma holds; and HEVC at 4:4:4 by the hardware, which only a
//! Mac's codes, and an agent says so ([`Hardware::codes`]). The hardware is
//! VA-API's on Linux and VideoToolbox's on a Mac, where the tiles' regions
//! are libx264's all the same.

use std::sync::Arc;

use crate::agent::link::{Codec, Codes, Coding};
use crate::agent::serve::{Open, Streams};
use crate::h264::{Backend, x264};

#[cfg(target_os = "linux")]
use crate::h264::vaapi;
#[cfg(target_os = "macos")]
use crate::videotoolbox;

/// An agent's hardware encoders on Linux: its H.264 encoder's render node
/// and whether the low-power encoder is the one that works
/// ([`vaapi::find`]), where it has one. It codes no HEVC.
#[cfg(target_os = "linux")]
#[derive(Clone, Debug, Default)]
pub struct Hardware {
    pub h264: Option<(std::path::PathBuf, bool)>,
}

/// An agent's hardware encoders on a Mac, VideoToolbox's
/// ([`videotoolbox::find`]): H.264's, and HEVC's at 4:4:4 in hevc-wasm's
/// shape, each where it works.
#[cfg(target_os = "macos")]
#[derive(Clone, Debug, Default)]
pub struct Hardware {
    pub h264: Option<videotoolbox::Hardware>,
    pub hevc: Option<videotoolbox::Hardware>,
}

impl Hardware {
    /// The codecs an agent with this hardware codes beyond H.264, which it
    /// says to the daemon: HEVC at 4:4:4 where a Mac's VideoToolbox codes it,
    /// and on Linux none.
    pub fn codes(&self) -> Codes {
        #[cfg(target_os = "linux")]
        return Codes::default();
        #[cfg(target_os = "macos")]
        Codes {
            hevc: self.hevc.is_some(),
        }
    }
}

/// What opens the streams of an agent whose hardware is `hardware`. On
/// Linux, a display for the daemon the agent is coding for, opened as it
/// takes its first H.264 stream by the hardware and closed with its last
/// stream: its streams share it, as a session's share theirs, and none waits
/// on the driver being loaded again. On a Mac each hardware stream is a
/// VideoToolbox session of its own. A stream in HEVC at 4:4:4 is refused
/// where the hardware codes none, as on Linux, there being no encoder of it
/// on a processor; the agent says as much before it is asked
/// ([`Hardware::codes`]). A stream by libx264 opens none.
pub fn encoders(hardware: Hardware) -> Arc<Open> {
    Arc::new(move || {
        let hardware = hardware.clone();
        #[cfg(target_os = "linux")]
        let display = std::sync::Mutex::new(None::<Arc<vaapi::Display>>);
        Ok(Arc::new(move |codec, coding: Coding, coded| {
            Ok(match codec {
                #[cfg(target_os = "linux")]
                Codec::H264 if coding.hardware && hardware.h264.is_some() => {
                    let (device, low_power) = hardware.h264.as_ref().expect("found");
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
                Codec::H264 if coding.hardware && !coding.region && hardware.h264.is_some() => {
                    let found = hardware.h264.as_ref().expect("found");
                    Box::new(videotoolbox::Stream::open(found, coded)?) as Box<dyn Backend>
                }
                Codec::H264 => Box::new(x264::Stream::open(coded, coding.samples)?),
                #[cfg(target_os = "linux")]
                Codec::Hevc => anyhow::bail!("an agent on Linux codes no HEVC at 4:4:4"),
                #[cfg(target_os = "macos")]
                Codec::Hevc => match &hardware.hevc {
                    Some(found) => Box::new(videotoolbox::Stream::open(found, coded)?),
                    None => anyhow::bail!(
                        "this Mac's VideoToolbox codes no HEVC at 4:4:4 in hevc-wasm's shape"
                    ),
                },
            })
        }) as Arc<Streams>)
    })
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use crate::agent::client::{Agent, Stream};
    use crate::agent::serve::serve;
    use crate::h264::{Format, Planes};
    use crate::videotoolbox::tests::{Scratch, decode, draw, encoder, held_to, picture};
    use std::net::TcpListener;

    const KEY: &[u8] = b"a key for the tests' agent";

    /// An agent on loopback in front of `hardware`'s encoders, as the
    /// binary runs one, network only: its address.
    fn agent(hardware: Hardware) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let allowed = vec!["127.0.0.1/32".parse().unwrap()];
        let codes = hardware.codes();
        std::thread::spawn(move || {
            serve(
                listener,
                KEY.into(),
                allowed,
                None,
                encoders(hardware),
                codes,
            )
        });
        address
    }

    /// This Mac's hardware as the agent's binary finds it.
    fn found() -> Hardware {
        Hardware {
            h264: videotoolbox::find(Codec::H264),
            hevc: videotoolbox::find(Codec::Hevc),
        }
    }

    /// Frames of a moving picture in `codec` coded through `agent`, an IDR
    /// asked at the fifth: each access unit, and the picture it was of.
    fn through(agent: &Agent, codec: Codec) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
        let (w, h) = match codec {
            Codec::H264 => (322u16, 182u16),
            Codec::Hevc => (321, 181),
        };
        let mut stream = Stream::open(agent, codec, (w.into(), h.into())).unwrap();
        let mut planes = stream.planes(w, h);
        assert_eq!(planes.format, codec.format());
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
        if encoder(Codec::H264, "the agent's is not exercised").is_none() {
            return;
        }
        let (units, pictures) = through(&Agent::new(agent(found()), KEY.to_vec()), Codec::H264);
        for (t, unit) in units.iter().enumerate() {
            assert_eq!(
                crate::h264::nal_types(unit).contains(&5),
                t == 0 || t == 5,
                "frame {t}"
            );
        }
        let Some(decoded) = decode(&Scratch::new("agent"), Codec::H264, &units.concat()) else {
            eprintln!("no ffmpeg on the path; the stream is not decoded");
            return;
        };
        held_to(&decoded, &pictures, Codec::H264, 38.0);
    }

    /// A stream in HEVC at 4:4:4 is coded by a Mac's VideoToolbox through
    /// the agent, for a daemon that prefers software all the same, there
    /// being no other encoder of it: an IDR first and where asked, each in
    /// hevc-wasm's shape, P frames between, and the frames decode to the
    /// pictures sent, every sample's colour. Passes with a word where this
    /// Mac has no encoder.
    #[test]
    fn a_macs_agent_codes_hevc_at_444_by_videotoolbox() {
        if encoder(Codec::Hevc, "the agent's is not exercised").is_none() {
            return;
        }
        let agent = Agent::new(agent(found()), KEY.to_vec()).software();
        let (units, pictures) = through(&agent, Codec::Hevc);
        for (t, unit) in units.iter().enumerate() {
            let idr = t == 0 || t == 5;
            assert_eq!(crate::hevc::is_idr(unit), idr, "frame {t}");
            if idr {
                assert_eq!(crate::hevc::shape::check(unit), Ok(()), "frame {t}");
            }
        }
        let Some(decoded) = decode(&Scratch::new("agent-hevc"), Codec::Hevc, &units.concat())
        else {
            eprintln!("no ffmpeg on the path; the stream is not decoded");
            return;
        };
        held_to(&decoded, &pictures, Codec::Hevc, 38.0);
    }

    /// An agent whose Mac codes no HEVC says so before it is asked: the
    /// daemon is told there is no stream of it to open, asks for none, and
    /// the agent codes the next stream, of H.264, by libx264. One whose Mac
    /// codes it opens the stream. The second half passes with a word where
    /// this Mac has no encoder.
    #[test]
    fn an_agent_says_whether_it_codes_hevc_before_it_is_asked() {
        assert_eq!(Hardware::default().codes(), Codes { hevc: false });
        let without = Agent::new(agent(Hardware::default()), KEY.to_vec());
        assert!(
            Stream::open_if_coded(&without, Codec::Hevc, (64, 64))
                .unwrap()
                .is_none()
        );
        let Err(why) = Stream::open(&without, Codec::Hevc, (64, 64)) else {
            panic!("an HEVC stream opened on an agent with no encoder of it");
        };
        let why = format!("{why:#}");
        assert!(why.contains("codes no HEVC at 4:4:4"), "{why}");
        Stream::open(&without, Codec::H264, (64, 64)).unwrap();

        if encoder(Codec::Hevc, "its codes are not tried").is_none() {
            return;
        }
        let hardware = found();
        assert_eq!(hardware.codes(), Codes { hevc: true });
        let with = Agent::new(agent(hardware), KEY.to_vec());
        assert!(
            Stream::open_if_coded(&with, Codec::Hevc, (64, 64))
                .unwrap()
                .is_some()
        );
    }

    /// A picture past what the hardware codes, 8192x5120 being past every
    /// H.264 level, is refused as its stream opens, saying its size, and not
    /// on its first frame. Passes with a word where this Mac has no encoder.
    #[test]
    fn a_macs_agent_refuses_a_picture_too_large_for_its_hardware_as_the_stream_opens() {
        if encoder(Codec::H264, "its sizes are not tried").is_none() {
            return;
        }
        let agent = Agent::new(agent(found()), KEY.to_vec());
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
        coded_by_libx264(&Agent::new(agent(found()), KEY.to_vec()).software());
    }

    /// A region of the tiles is coded by libx264 on the Mac, byte for byte,
    /// for a daemon that prefers the hardware all the same, hardware or
    /// none: VideoToolbox refuses some of the shapes a region can be.
    #[test]
    fn a_macs_agent_codes_the_tiles_regions_by_libx264() {
        let agent = Agent::new(agent(found()), KEY.to_vec()).regions();
        assert!(agent.prefers_hardware());
        coded_by_libx264(&agent);
    }

    /// The stream `agent` codes ([`through`]) is byte for byte the one
    /// libx264 codes on this Mac without it.
    fn coded_by_libx264(agent: &Agent) {
        let (units, _) = through(agent, Codec::H264);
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
