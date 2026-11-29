use super::*;

#[test]
fn a_frame_header_is_the_length() {
    assert_eq!(frame_header(0x0102_0304), [1, 2, 3, 4]);
    assert_eq!(
        parse_frame_header(&frame_header(0x0102_0304)),
        Ok(0x0102_0304)
    );
    let over = crate::MAX_BODY as u32 + 1;
    assert_eq!(
        parse_frame_header(&frame_header(over)),
        Err(VideoFrameError::TooLong(over as usize))
    );
}

#[test]
fn the_list_names_the_stream_s_codec() {
    let (video, vp9) = (crate::ENCODING_VIDEO, crate::ENCODING_VP9);
    assert_eq!(Codec::listed(&[video, 16]), Some(Codec::H264));
    assert_eq!(Codec::listed(&[16, vp9, video]), Some(Codec::Vp9));
    // Beside nothing it asks for nothing, as the tiles' own are.
    assert_eq!(Codec::listed(&[16, vp9]), None);
    assert_eq!(Codec::listed(&[crate::ENCODING_TILES, vp9]), None);
    assert_eq!(Codec::H264.encodings(), [video]);
    assert_eq!(Codec::Vp9.encodings(), [video, vp9]);
    for codec in [Codec::H264, Codec::Vp9] {
        assert_eq!(Codec::listed(&codec.encodings()), Some(codec));
    }
}
