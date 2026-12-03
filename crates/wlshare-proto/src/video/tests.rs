use super::*;

#[test]
fn a_frame_header_is_the_codec_and_the_length() {
    assert_eq!(frame_header(Codec::H264, 0x0102_0304), [0, 1, 2, 3, 4]);
    assert_eq!(frame_header(Codec::H264Planes, 7), [1, 0, 0, 0, 7]);
    assert_eq!(frame_header(Codec::Hevc, 7), [2, 0, 0, 0, 7]);
    for codec in [Codec::H264, Codec::H264Planes, Codec::Hevc] {
        assert_eq!(
            parse_frame_header(&frame_header(codec, 0x0102_0304)),
            Ok((codec, 0x0102_0304))
        );
    }
    let over = crate::MAX_BODY as u32 + 1;
    assert_eq!(
        parse_frame_header(&frame_header(Codec::Hevc, over)),
        Err(VideoFrameError::TooLong(over as usize))
    );
    assert_eq!(
        parse_frame_header(&[3, 0, 0, 0, 1]),
        Err(VideoFrameError::NoCodec(3))
    );
}

#[test]
fn the_list_names_the_picture_and_the_codecs_it_takes() {
    let (video, full, hevc) = (
        crate::ENCODING_VIDEO,
        crate::ENCODING_444,
        crate::ENCODING_HEVC_444,
    );
    assert_eq!(full.to_be_bytes(), *b"WLS4");
    assert_eq!(hevc.to_be_bytes(), *b"WLH4");
    assert!(crate::private(hevc));
    assert_eq!(Picture::listed(&[video, 16]), Some(Picture::Yuv420));
    assert_eq!(
        Picture::listed(&[full, 16, video]),
        Some(Picture::Yuv444 { hevc: false })
    );
    assert_eq!(
        Picture::listed(&[hevc, full, 16, video]),
        Some(Picture::Yuv444 { hevc: true })
    );
    // HEVC beside no 4:4:4 says nothing.
    assert_eq!(Picture::listed(&[video, hevc]), Some(Picture::Yuv420));
    // Beside nothing it asks for nothing, as the tiles' own are.
    assert_eq!(Picture::listed(&[16, full, hevc]), None);
    assert_eq!(Picture::listed(&[crate::ENCODING_TILES, full]), None);
    assert_eq!(Picture::Yuv420.encodings(), [video]);
    assert_eq!(Picture::Yuv444 { hevc: false }.encodings(), [video, full]);
    assert_eq!(
        Picture::Yuv444 { hevc: true }.encodings(),
        [video, full, hevc]
    );
    let pictures = [
        Picture::Yuv420,
        Picture::Yuv444 { hevc: false },
        Picture::Yuv444 { hevc: true },
    ];
    for picture in pictures {
        assert_eq!(Picture::listed(&picture.encodings()), Some(picture));
    }
    let takes = |picture: Picture| {
        [Codec::H264, Codec::H264Planes, Codec::Hevc].map(|codec| picture.takes(codec))
    };
    assert_eq!(takes(pictures[0]), [true, false, false]);
    assert_eq!(takes(pictures[1]), [false, true, false]);
    assert_eq!(takes(pictures[2]), [false, true, true]);
}

/// A pixel's samples as the layout's text has them, in floating point: the
/// standard's luma and colour differences, at the swings it names.
fn samples_of(b: u8, g: u8, r: u8) -> [f64; 3] {
    let (b, g, r) = (f64::from(b), f64::from(g), f64::from(r));
    let luma = 0.299 * r + 0.587 * g + 0.114 * b;
    [
        16.0 + luma * 219.0 / 255.0,
        128.0 + (b - luma) / 1.772 * 214.0 / 255.0,
        128.0 + (r - luma) / 1.402 * 214.0 / 255.0,
    ]
}

/// A pixel back from its samples, by the layout's text.
fn pixel_of([y, u, v]: [u8; 3]) -> [f64; 3] {
    let (y, u, v) = (
        (f64::from(y) - 16.0) / 219.0,
        (f64::from(u) - 128.0) / 214.0,
        (f64::from(v) - 128.0) / 214.0,
    );
    [
        255.0 * (y + 1.772 * u),
        255.0 * (y - 0.344136 * u - 0.714136 * v),
        255.0 * (y + 1.402 * v),
    ]
}

#[test]
fn every_sample_of_every_plane_is_within_luma_s_swing() {
    let mut seen = [(u8::MAX, u8::MIN); 3];
    for b in (0..=255).step_by(5) {
        for g in (0..=255).step_by(5) {
            for r in (0..=255).step_by(5) {
                let (b, g, r) = (b as u8, g as u8, r as u8);
                let samples = plane_samples(b, g, r);
                for ((got, want), (least, most)) in
                    samples.into_iter().zip(samples_of(b, g, r)).zip(&mut seen)
                {
                    assert!(
                        (f64::from(got) - want).abs() <= 1.0,
                        "{b},{g},{r}: {samples:?}"
                    );
                    (*least, *most) = ((*least).min(got), (*most).max(got));
                }
                // And the pixel comes back, as near as eight bits a sample
                // have it.
                for (got, want) in pixel_of(samples).into_iter().zip([b, g, r]) {
                    assert!(
                        (got - f64::from(want)).abs() <= 3.0,
                        "{b},{g},{r} came back {got:.1} for {want}"
                    );
                }
            }
        }
    }
    assert_eq!(seen, [(16, 235), (21, 235), (21, 235)]);
}

#[test]
fn a_grey_pixel_has_no_colour_in_its_planes() {
    for grey in 0..=255 {
        let [_, u, v] = plane_samples(grey, grey, grey);
        assert_eq!((u, v), (128, 128), "grey {grey}");
    }
    assert_eq!(plane_samples(0, 0, 0)[0], 16);
    assert_eq!(plane_samples(255, 255, 255)[0], 235);
}

/// A frame of three planes as the layout words it, built here a byte at a
/// time.
fn planes_frame(units: [&[u8]; 3]) -> Vec<u8> {
    let mut frame = Vec::new();
    for unit in units {
        for shift in [24, 16, 8, 0] {
            frame.push((unit.len() >> shift) as u8);
        }
    }
    for unit in units {
        frame.extend_from_slice(unit);
    }
    frame
}

#[test]
fn a_frame_of_three_planes_is_their_lengths_and_then_each() {
    assert_eq!(
        planes_header([0x0102_0304, 5, 0]),
        [1, 2, 3, 4, 0, 0, 0, 5, 0, 0, 0, 0]
    );
    let (y, u, v) = (
        [9u8, 8, 7].as_slice(),
        [1u8, 2, 3, 4, 5].as_slice(),
        [6u8].as_slice(),
    );
    let mut built = planes_header([3, 5, 1]).to_vec();
    built.extend_from_slice(&[9, 8, 7, 1, 2, 3, 4, 5, 6]);
    assert_eq!(built, planes_frame([y, u, v]));
    assert_eq!(split_planes(&built), Ok([Some(y), Some(u), Some(v)]));
    // A plane nothing changed of is not in the frame.
    assert_eq!(
        split_planes(&planes_frame([y, &[], v])),
        Ok([Some(y), None, Some(v)])
    );
    assert_eq!(
        split_planes(&planes_frame([y, &[], &[]])),
        Ok([Some(y), None, None])
    );
}

#[test]
fn a_frame_of_three_planes_that_is_not_one_is_refused() {
    assert_eq!(split_planes(&[]), Err(VideoFrameError::NoPlanes(0)));
    assert_eq!(split_planes(&[0; 11]), Err(VideoFrameError::NoPlanes(11)));
    assert_eq!(
        split_planes(&planes_frame([&[], &[1, 2], &[3]])),
        Err(VideoFrameError::NoLuma)
    );
    let mut short = planes_frame([&[1, 2], &[3], &[4]]);
    short.pop();
    assert_eq!(
        split_planes(&short),
        Err(VideoFrameError::PlanesNotTheFrame { planes: 4, left: 3 })
    );
    let mut long = planes_frame([&[1, 2], &[], &[]]);
    long.push(0);
    assert_eq!(
        split_planes(&long),
        Err(VideoFrameError::PlanesNotTheFrame { planes: 2, left: 3 })
    );
    // Lengths that would wrap a word's sum are not a frame either.
    assert_eq!(
        split_planes(&planes_header([u32::MAX, u32::MAX, 2])),
        Err(VideoFrameError::PlanesNotTheFrame {
            planes: 2 * u64::from(u32::MAX) + 2,
            left: 0
        })
    );
}
