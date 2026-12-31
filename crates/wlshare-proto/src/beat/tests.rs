use super::*;

#[test]
fn a_beat_is_its_type_alone() {
    assert_eq!(beat(), [0xE7]);
    assert_eq!(parse(&[0xE7, 0xFF]), 1);
}

/// No other private message has the beat's type: a client tells them apart by
/// that byte alone.
#[test]
fn the_beats_type_is_no_other_messages() {
    for other in [
        crate::density::MSG_DENSITY,
        crate::outputs::MSG_OUTPUTS,
        crate::camera::MSG_CAMERA,
        crate::microphone::MSG_MICROPHONE,
        crate::audio::MSG_AUDIO_FRAME,
        crate::audio::MSG_QEMU,
        crate::scroll::MSG_SCROLL,
        crate::tiles::MSG_CACHE_EMPTY,
        crate::clipboard::MSG_CLIPBOARD_ANSWER,
    ] {
        assert_ne!(MSG_BEAT, other);
    }
}
