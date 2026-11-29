//! libvpx's encoder API, as its installed headers declare it: generated when
//! this is built (`build.rs`), with the system's libvpx linked dynamically.
//! An enum is a type around its integer, with a constant for each value
//! (`vpx_codec_err_t::VPX_CODEC_OK`).
//!
//! The daemon's VP9 at 4:4:4 (`src/vp9.rs` at the repository's root) is what
//! calls it, the video of a client that asks for it in that codec.

#![allow(non_camel_case_types, non_snake_case, non_upper_case_globals)]
#![allow(clippy::all)]

include!(concat!(env!("OUT_DIR"), "/vpx.rs"));
