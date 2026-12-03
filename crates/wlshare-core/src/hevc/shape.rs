//! Whether a stream is in the one shape of HEVC the page decodes where its
//! browser's own decoder does not: hevc-wasm's, the shape a High
//! Performance Mac's Screen Sharing sends (`docs/video-performance.md`,
//! HEVC at 4:4:4 in hevc-wasm's shape). A stream of another shape decodes in
//! libavcodec and is refused in the page, so an encoder is held to it as it
//! is found ([`check`]), from the parameter sets of a keyframe it made.
//!
//! The sequence parameter set is read as far as its extension flag, its VUI
//! read past, and the picture parameter set whole: every tool of theirs
//! hevc-wasm refuses by name. What is left of the shape is the slices' and
//! the session's (one slice a picture, no B slice, no temporal motion vector
//! prediction in any slice), which the settings the encoder is opened at
//! give, and its tests hold it to.

/// The most luma samples a picture has under level 6.2, past which hevc-wasm
/// allocates nothing.
const MOST_SAMPLES: u64 = 35_651_584;

/// Whether a `width`×`height` picture is one hevc-wasm decodes: no more
/// luma samples than level 6.2 allows. A larger one is not asked for in
/// HEVC, the picture's three planes coded in its place.
pub fn fits(width: u64, height: u64) -> bool {
    width * height <= MOST_SAMPLES
}

/// The NAL unit types of a sequence and a picture parameter set.
const SPS: u8 = 33;
const PPS: u8 = 34;

/// Whether `unit`, an access unit in Annex B that holds a sequence and a
/// picture parameter set, says a stream of hevc-wasm's shape: `Err` with the
/// first thing that is not, in hevc-wasm's words where it has some.
pub fn check(unit: &[u8]) -> Result<(), String> {
    let (mut sps, mut pps) = (None, None);
    for nal in super::nal_units(unit) {
        match nal.first().map(|header| header >> 1 & 0x3f) {
            Some(SPS) => sps = sps.or(Some(nal)),
            Some(PPS) => pps = pps.or(Some(nal)),
            _ => {}
        }
    }
    let sps = sps.ok_or("no sequence parameter set")?;
    let pps = pps.ok_or("no picture parameter set")?;
    check_sps(&mut Bits::of(sps)?).map_err(|why| format!("the SPS: {why}"))?;
    check_pps(&mut Bits::of(pps)?).map_err(|why| format!("the PPS: {why}"))
}

/// `Err` where `refused`, saying the stream uses `what`.
fn uses(refused: bool, what: &str) -> Result<(), String> {
    if refused {
        Err(format!("the stream uses {what}"))
    } else {
        Ok(())
    }
}

fn check_sps(r: &mut Bits) -> Result<(), String> {
    r.skip(4)?; // sps_video_parameter_set_id
    let sub_layers = r.bits(3)? as usize; // sps_max_sub_layers_minus1
    r.skip(1)?; // sps_temporal_id_nesting_flag
    // profile_tier_level: the general profile's space and tier, then its idc.
    r.skip(3)?;
    let profile = r.bits(5)?;
    // Its compatibility flags, four constraint flags, 43 bits reserved or
    // constrained and one more, and its level.
    r.skip(32 + 4 + 43 + 1 + 8)?;
    let mut present = Vec::new();
    for _ in 0..sub_layers {
        present.push((r.flag()?, r.flag()?));
    }
    if sub_layers > 0 {
        r.skip(2 * (8 - sub_layers))?;
    }
    for (profile, level) in present {
        r.skip(if profile { 88 } else { 0 } + if level { 8 } else { 0 })?;
    }
    if profile != 4 {
        return Err(format!(
            "profile {profile}, not Main 4:4:4's range extensions (4)"
        ));
    }
    r.ue()?; // sps_seq_parameter_set_id
    let chroma = r.ue()?;
    uses(chroma != 3, "a chroma format other than 4:4:4")?;
    uses(r.flag()?, "separate colour planes")?;
    let (width, height) = (r.ue()?, r.ue()?);
    uses(
        !fits(width.into(), height.into()),
        "a picture larger than level 6.2 allows",
    )?;
    if r.flag()? {
        // The conformance window's four offsets.
        for _ in 0..4 {
            r.ue()?;
        }
    }
    uses(r.ue()? != 0 || r.ue()? != 0, "a bit depth other than 8")?;
    r.ue()?; // log2_max_pic_order_cnt_lsb_minus4
    let every = r.flag()?; // sps_sub_layer_ordering_info_present_flag
    for _ in if every { 0 } else { sub_layers }..=sub_layers {
        r.ue()?; // sps_max_dec_pic_buffering_minus1
        uses(r.ue()? != 0, "picture reordering")?;
        r.ue()?; // sps_max_latency_increase_plus1
    }
    let min_cb = r.ue()? + 3;
    let ctb = min_cb + r.ue()?;
    if !(4..=6).contains(&ctb) {
        return Err(format!(
            "coding tree blocks of {0}x{0}",
            1u32 << ctb.min(31)
        ));
    }
    let min_tb = r.ue()? + 2;
    let max_tb = min_tb + r.ue()?;
    if max_tb > 5 {
        return Err(format!("transforms of {0}x{0}", 1u32 << max_tb.min(31)));
    }
    r.ue()?; // max_transform_hierarchy_depth_inter
    r.ue()?; // max_transform_hierarchy_depth_intra
    uses(r.flag()?, "scaling lists")?;
    uses(r.flag()?, "asymmetric motion partitions")?;
    r.skip(1)?; // sample_adaptive_offset_enabled_flag
    uses(r.flag()?, "PCM")?;
    let sets = r.ue()?;
    if sets > 64 {
        return Err(format!("{sets} short-term reference picture sets"));
    }
    let mut deltas = Vec::new();
    for index in 0..sets as usize {
        let count = short_term_set(r, index, &deltas)?;
        deltas.push(count);
    }
    uses(r.flag()?, "long-term reference pictures")?;
    r.skip(1)?; // sps_temporal_mvp_enabled_flag: refused slice by slice
    uses(r.flag()?, "strong intra smoothing")?;
    if r.flag()? {
        skip_vui(r, sub_layers)?;
    }
    uses(r.flag()?, "an SPS extension")
}

/// The SPS's VUI (E.2.1), read past as hevc-wasm reads it: nothing in it is
/// refused, but the extension flag is after it.
fn skip_vui(r: &mut Bits, sub_layers: usize) -> Result<(), String> {
    if r.flag()? && r.bits(8)? == 255 {
        r.skip(32)?; // sar_width, sar_height
    }
    if r.flag()? {
        r.skip(1)?; // overscan_appropriate_flag
    }
    if r.flag()? {
        // video_format and video_full_range_flag, then the colour description.
        r.skip(4)?;
        if r.flag()? {
            r.skip(24)?;
        }
    }
    if r.flag()? {
        r.ue()?; // chroma_sample_loc_type_top_field
        r.ue()?; // chroma_sample_loc_type_bottom_field
    }
    r.skip(3)?; // neutral_chroma, field_seq and frame_field_info_present flags
    if r.flag()? {
        for _ in 0..4 {
            r.ue()?; // the default display window's offsets
        }
    }
    if r.flag()? {
        r.skip(64)?; // vui_num_units_in_tick, vui_time_scale
        if r.flag()? {
            r.ue()?; // vui_num_ticks_poc_diff_one_minus1
        }
        if r.flag()? {
            skip_hrd(r, sub_layers)?;
        }
    }
    if r.flag()? {
        // The bitstream restriction: three flags and five codes.
        r.skip(3)?;
        for _ in 0..5 {
            r.ue()?;
        }
    }
    Ok(())
}

/// The VUI's hypothetical reference decoder parameters (E.2.2), read past.
fn skip_hrd(r: &mut Bits, sub_layers: usize) -> Result<(), String> {
    let (nal, vcl) = (r.flag()?, r.flag()?);
    let mut sub_pic = false;
    if nal || vcl {
        sub_pic = r.flag()?;
        if sub_pic {
            r.skip(8 + 5 + 1 + 5)?;
        }
        r.skip(8)?; // bit_rate_scale, cpb_size_scale
        if sub_pic {
            r.skip(4)?; // cpb_size_du_scale
        }
        r.skip(15)?; // the three length fields
    }
    for _ in 0..=sub_layers {
        let fixed = r.flag()? || r.flag()?;
        let mut low_delay = false;
        if fixed {
            r.ue()?; // elemental_duration_in_tc_minus1
        } else {
            low_delay = r.flag()?;
        }
        let count = if low_delay { 1 } else { r.ue()? + 1 };
        if count > 32 {
            return Err(format!("{count} coded picture buffers"));
        }
        for _ in 0..u32::from(nal) + u32::from(vcl) {
            for _ in 0..count {
                r.ue()?; // bit_rate_value_minus1
                r.ue()?; // cpb_size_value_minus1
                if sub_pic {
                    r.ue()?; // cpb_size_du_value_minus1
                    r.ue()?; // bit_rate_du_value_minus1
                }
                r.skip(1)?; // cbr_flag
            }
        }
    }
    Ok(())
}

/// A short-term reference picture set of the SPS, the `index`th, read past:
/// how many pictures it has (`NumDeltaPocs`), which a set after it
/// predicted from it reads by. `counts` is every set's before it.
fn short_term_set(r: &mut Bits, index: usize, counts: &[u32]) -> Result<u32, String> {
    if index > 0 && r.flag()? {
        // Predicted from the set before: a sign and a distance, then for
        // each of its pictures and one more, whether it is used, or kept.
        r.skip(1)?;
        r.ue()?;
        let mut count = 0;
        for _ in 0..=counts[index - 1] {
            let used = r.flag()?;
            if used || r.flag()? {
                count += 1;
            }
        }
        return Ok(count);
    }
    let (before, after) = (r.ue()?, r.ue()?);
    if before + after > 32 {
        return Err(format!(
            "a reference picture set of {before} and {after} pictures"
        ));
    }
    for _ in 0..before + after {
        r.ue()?; // delta_poc_s0_minus1 or delta_poc_s1_minus1
        r.skip(1)?; // used_by_curr_pic_s0_flag or _s1_
    }
    Ok(before + after)
}

fn check_pps(r: &mut Bits) -> Result<(), String> {
    r.ue()?; // pps_pic_parameter_set_id
    r.ue()?; // pps_seq_parameter_set_id
    uses(r.flag()?, "dependent slice segments")?;
    uses(r.flag()?, "pic_output_flag")?;
    r.skip(3)?; // num_extra_slice_header_bits
    uses(r.flag()?, "sign data hiding")?;
    uses(r.flag()?, "cabac_init_flag")?;
    r.ue()?; // num_ref_idx_l0_default_active_minus1
    r.ue()?; // num_ref_idx_l1_default_active_minus1
    r.se()?; // init_qp_minus26
    uses(r.flag()?, "constrained intra prediction")?;
    uses(r.flag()?, "transform skip")?;
    if r.flag()? {
        r.ue()?; // diff_cu_qp_delta_depth
    }
    r.se()?; // pps_cb_qp_offset
    r.se()?; // pps_cr_qp_offset
    r.skip(1)?; // pps_slice_chroma_qp_offsets_present_flag
    uses(r.flag()?, "weighted prediction")?;
    r.skip(1)?; // weighted_bipred_flag: B slices', and there are none
    uses(r.flag()?, "transquant bypass")?;
    uses(r.flag()?, "tiles")?;
    uses(
        !r.flag()?,
        "no wavefront (entropy_coding_sync_enabled_flag)",
    )?;
    r.skip(1)?; // pps_loop_filter_across_slices_enabled_flag
    if r.flag()? {
        // The deblocking filter's control: whether a slice overrides it,
        // and whether it is off, its offsets where it is not.
        r.skip(1)?;
        if !r.flag()? {
            r.se()?;
            r.se()?;
        }
    }
    uses(r.flag()?, "scaling lists")?;
    uses(r.flag()?, "reference list modification")?;
    r.ue()?; // log2_parallel_merge_level_minus2
    r.skip(1)?; // slice_segment_header_extension_present_flag
    uses(r.flag()?, "a PPS extension")
}

/// A parameter set's bits after its two-byte NAL unit header, its
/// emulation prevention bytes taken out, read from the most significant.
struct Bits {
    bytes: Vec<u8>,
    at: usize,
}

impl Bits {
    fn of(nal: &[u8]) -> Result<Self, String> {
        let body = nal.get(2..).ok_or("a NAL unit cut short of its header")?;
        let mut bytes = Vec::with_capacity(body.len());
        let mut zeros = 0;
        for &byte in body {
            if zeros >= 2 && byte == 3 {
                zeros = 0;
                continue;
            }
            zeros = if byte == 0 { zeros + 1 } else { 0 };
            bytes.push(byte);
        }
        Ok(Self { bytes, at: 0 })
    }

    fn bit(&mut self) -> Result<u32, String> {
        let byte = self
            .bytes
            .get(self.at / 8)
            .ok_or("a parameter set cut short")?;
        let bit = byte >> (7 - self.at % 8) & 1;
        self.at += 1;
        Ok(u32::from(bit))
    }

    fn flag(&mut self) -> Result<bool, String> {
        Ok(self.bit()? == 1)
    }

    fn bits(&mut self, n: usize) -> Result<u32, String> {
        (0..n).try_fold(0, |value, _| Ok(value << 1 | self.bit()?))
    }

    fn skip(&mut self, n: usize) -> Result<(), String> {
        if self.at + n > self.bytes.len() * 8 {
            return Err("a parameter set cut short".into());
        }
        self.at += n;
        Ok(())
    }

    /// An unsigned Exp-Golomb code, at most 32 bits of value.
    fn ue(&mut self) -> Result<u32, String> {
        let mut zeros = 0;
        while self.bit()? == 0 {
            zeros += 1;
            if zeros > 31 {
                return Err("an Exp-Golomb code past 32 bits".into());
            }
        }
        Ok(((1u64 << zeros) - 1 + u64::from(self.bits(zeros)?)) as u32)
    }

    /// A signed Exp-Golomb code.
    fn se(&mut self) -> Result<i64, String> {
        let k = i64::from(self.ue()?);
        Ok(if k % 2 == 1 { (k + 1) / 2 } else { -k / 2 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An access unit of the parameter sets given in hexadecimal, each
    /// behind a start code.
    fn unit(sets: &[&str]) -> Vec<u8> {
        let mut unit = Vec::new();
        for set in sets {
            unit.extend_from_slice(&[0, 0, 0, 1]);
            unit.extend(
                (0..set.len())
                    .step_by(2)
                    .map(|at| u8::from_str_radix(&set[at..at + 2], 16).unwrap()),
            );
        }
        unit
    }

    /// The parameter sets of streams hevc-wasm decodes: a Mac's Screen
    /// Sharing at 1440x900, whose SPS has reference picture sets predicted
    /// from one another; VideoToolbox's in low-latency mode at 1920x1080;
    /// and x265's nearest to the Mac's, hevc-wasm's own test stream.
    const DECODED: [(&str, &str, &str); 3] = [
        (
            "Screen Sharing",
            "420101040800000300be0800000300009690005a101e2c4021dc8a4115cfe27e17f42fac6f5c3fae823d7504eaeac2b575705eaeae8335757506eaeaea83b57575507eaeaeaa810d5d5d554a6e181a0201",
            "4401c072f05b24",
        ),
        (
            "VideoToolbox, low latency",
            "420103040800000300be0800000300007b0000900078100220f89c40ddc8a465cfc27a17d437aa53702020203f840208",
            "4401c072f05b24",
        ),
        (
            "x265, the Mac's shape",
            "4201010408000003009e0800000300003c9001610080b2dd5c8a5180b4040000030004000003007820",
            "4401c07318301890",
        ),
    ];

    /// Every one of them is the shape, and so is a unit with a slice and
    /// a VPS beside its parameter sets.
    #[test]
    fn the_streams_hevc_wasm_decodes_are_the_shape() {
        for (name, sps, pps) in DECODED {
            assert_eq!(check(&unit(&[sps, pps])), Ok(()), "{name}");
        }
        let (_, sps, pps) = DECODED[1];
        assert_eq!(check(&unit(&["40010c01ff", sps, pps, "2601af"])), Ok(()));
    }

    /// The largest picture of 8192 a side level 6.2 allows fits, and one of
    /// 7680x4800, though no side is past the agent's 8192, does not.
    #[test]
    fn a_picture_fits_as_far_as_level_6_2() {
        assert!(fits(8192, 4352));
        assert!(!fits(8192, 4353));
        assert!(!fits(7680, 4800));
    }

    /// Streams hevc-wasm refuses are refused for the same thing, each at
    /// a different place in the sets: VideoToolbox's default session,
    /// NVENC's, and x265's of other shapes, from hevc-wasm's tests.
    #[test]
    fn the_streams_hevc_wasm_refuses_are_refused_for_what_it_says() {
        for (name, sps, pps, why) in [
            (
                "VideoToolbox, its default session",
                "420101040800000300be0800000300007b900078100220f89c40bdc8b2297fe5cfe27f537020202008",
                "4401c072f45364",
                "the SPS: the stream uses scaling lists",
            ),
            (
                "NVENC on a T4",
                "4201010408000003009e08000003000078900078100220f89cb2e94842322ffc602020000003002000000303cc00bbca200016e3600007a12020",
                "4401c093718300cc90",
                "the SPS: the stream uses asymmetric motion partitions",
            ),
            (
                "x265 at 4:2:0",
                "42010101600000030090000003000003001ea01420616592a4932bc05a020000030002000003003c10",
                "4401c172b46240",
                "the SPS: profile 1, not Main 4:4:4's range extensions (4)",
            ),
            (
                "x265 at 4:4:4, its defaults",
                "4201010408000003009e0800000300003c90015101939e7cb2549265780b4040000003004000000782",
                "4401c172860c4624",
                "the SPS: the stream uses strong intra smoothing",
            ),
        ] {
            assert_eq!(check(&unit(&[sps, pps])), Err(why.into()), "{name}");
        }
    }

    /// The SPS is read through its VUI to its extension flag, which hevc-wasm
    /// refuses set: each SPS it decodes, its extension flag set, is refused
    /// for it. The flag is found by the RBSP's own end, not by the reading
    /// under test: it is the SPS's last syntax element where it is clear, so
    /// the bit before the trailing bits' stop bit, the RBSP's last one.
    #[test]
    fn an_sps_with_an_extension_is_refused() {
        for (name, sps, _) in DECODED {
            let mut read = Bits::of(&unit(&[sps])[4..]).unwrap();
            let bytes = read.bytes.clone();
            let last = bytes.iter().rposition(|&byte| byte != 0).unwrap();
            let stop = last * 8 + 7 - bytes[last].trailing_zeros() as usize;
            let flag = stop - 1;
            assert_eq!(bytes[flag / 8] >> (7 - flag % 8) & 1, 0, "{name}: clear");
            assert_eq!(check_sps(&mut read), Ok(()), "{name}");
            assert_eq!(read.at, stop, "{name}: read as far as the flag");
            let mut extended = bytes;
            extended[flag / 8] |= 0x80 >> (flag % 8);
            assert_eq!(
                check_sps(&mut Bits {
                    bytes: extended,
                    at: 0
                }),
                Err("the stream uses an SPS extension".into()),
                "{name}"
            );
        }
    }

    /// The picture parameter set is read too: Screen Sharing's SPS with
    /// x265's PPS at 4:4:4, which has sign data hiding, is refused for it.
    #[test]
    fn a_picture_parameter_set_of_another_shape_is_refused() {
        let (_, sps, _) = DECODED[0];
        assert_eq!(
            check(&unit(&[sps, "4401c172860c4624"])),
            Err("the PPS: the stream uses sign data hiding".into())
        );
    }

    /// A unit with no parameter sets, or one cut short, is no stream of the
    /// shape.
    #[test]
    fn a_unit_without_its_parameter_sets_is_not_the_shape() {
        let (_, sps, pps) = DECODED[1];
        assert_eq!(
            check(&unit(&[pps])),
            Err("no sequence parameter set".into())
        );
        assert_eq!(check(&unit(&[sps])), Err("no picture parameter set".into()));
        assert_eq!(
            check(&unit(&[&sps[..20], pps])),
            Err("the SPS: a parameter set cut short".into())
        );
        assert!(check(&[]).is_err());
    }
}
