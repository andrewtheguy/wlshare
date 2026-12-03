//! The encoders an agent opens its streams by, as the daemon would open its
//! own: H.264 by the hardware where the agent has some and the daemon
//! prefers it ([`Coding::hardware`]), else by libx264, set for what the
//! pictures' luma holds; VP9 at 4:4:4 by libvpx; and HEVC at 4:4:4 by the
//! mock that stands in the place of the hardware encoder of it.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use crate::agent::link::{Codec, Coding};
use crate::agent::serve::{Open, Streams};
use crate::h264::{Backend, vaapi, x264};
use crate::{hevc, vp9};

/// What opens the streams of an agent whose hardware H.264 encoder is
/// `hardware`, its render node and whether the low-power encoder is the one
/// that works ([`vaapi::find`]), none where it has none. A display for the
/// daemon the agent is coding for, opened as it takes its first H.264
/// stream by the hardware and closed with its last stream: its streams
/// share it, as a session's share theirs, and none waits on the driver
/// being loaded again. A stream by libx264 or libvpx opens none, nor one in
/// HEVC at 4:4:4.
pub fn encoders(hardware: Option<(PathBuf, bool)>) -> Arc<Open> {
    Arc::new(move || {
        let hardware = hardware.clone();
        let display = Mutex::new(None::<Arc<vaapi::Display>>);
        Ok(Arc::new(move |codec, coding: Coding, coded| {
            Ok(match (codec, &hardware) {
                (Codec::H264, Some((device, low_power))) if coding.hardware => {
                    let display = {
                        let mut display = display.lock().unwrap_or_else(PoisonError::into_inner);
                        match &*display {
                            Some(opened) => opened.clone(),
                            None => display
                                .insert(Arc::new(vaapi::Display::open(device)?))
                                .clone(),
                        }
                    };
                    Box::new(vaapi::Stream::open(display, *low_power, coded)?) as Box<dyn Backend>
                }
                (Codec::H264, _) => Box::new(x264::Stream::open(coded, coding.samples)?),
                (Codec::Vp9, _) => Box::new(vp9::Stream::open(coded, vp9::threads())?),
                (Codec::Hevc, _) => Box::new(hevc::Mock::open(coded)?),
            })
        }) as Arc<Streams>)
    })
}
