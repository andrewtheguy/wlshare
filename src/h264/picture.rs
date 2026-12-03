//! A stream's picture in front of its encoder, the video's or a region's,
//! the planes its encoder takes ([`Planes`]), converted from the framebuffer
//! where it changed, BT.601 at studio swing, NV12 for H.264 and 4:4:4 for
//! HEVC at 4:4:4 on an encoding agent on a Mac; and the encoder, local or an
//! agent's ([`Backend`]), each frame at the quantizer its codec has for the
//! dial.

use wlshare_core::h264::{Backend, Format, Planes};
use wlshare_proto::video::Codec;

use crate::rfb::{CoderError, Rect, VideoStream};

/// One stream: the picture, its encoder, the quantizer of its codec at a
/// dial, and the codec.
pub(crate) struct Stream {
    picture: Picture,
    backend: Box<dyn Backend>,
    quantizer: fn(u8) -> u8,
    codec: Codec,
}

impl Stream {
    /// A stream in `codec` over a `width`×`height` picture coded by
    /// `backend`, in its planes, every frame at the quantizer `quantizer`
    /// gives for its dial.
    pub(crate) fn new(
        width: u16,
        height: u16,
        mut backend: Box<dyn Backend>,
        quantizer: fn(u8) -> u8,
        codec: Codec,
    ) -> Self {
        let planes = backend.planes(width, height);
        Self {
            picture: Picture::new(width, height, planes),
            backend,
            quantizer,
            codec,
        }
    }
}

impl VideoStream for Stream {
    fn codec(&self) -> Codec {
        self.codec
    }

    fn read_bgrx(
        &mut self,
        pixels: &[u8],
        stride: usize,
        changed: Option<&[Rect]>,
    ) -> Result<(), CoderError> {
        self.picture
            .read_bgrx(pixels, stride, changed)
            .map_err(|e| format!("{e:#}").into())
    }

    fn refine(&mut self) {
        self.picture.planes.refine = true;
    }

    fn encode(
        &mut self,
        keyframe: bool,
        quality: u8,
        out: &mut Vec<u8>,
    ) -> Result<bool, CoderError> {
        let coded: anyhow::Result<bool> = (|| {
            anyhow::ensure!(
                self.picture.filled,
                "a stream was asked for a frame before any picture was read into it"
            );
            let quantizer = (self.quantizer)(quality);
            let made = self
                .backend
                .frame(&mut self.picture.planes, keyframe, quantizer, out)?;
            if made {
                self.picture.planes.coded_frame();
            }
            Ok(made)
        })();
        coded.map_err(|e| format!("{e:#}").into())
    }
}

/// A stream's picture: its planes, converted from the framebuffer where it
/// changed.
struct Picture {
    size: (u16, u16),
    planes: Planes,
    /// The bottom rows of a conversion, copied: `B, G, R, X`.
    rows: Vec<u8>,
    /// At 4:4:4, the bottom row's three planes.
    line: [Vec<u8>; 3],
    /// The planes hold a picture: one was read whole.
    filled: bool,
}

impl Picture {
    /// The picture over `planes`, its encoder's.
    fn new(width: u16, height: u16, planes: Planes) -> Self {
        Self {
            size: (width, height),
            planes,
            rows: Vec::new(),
            line: Default::default(),
            filled: false,
        }
    }

    /// Read `changed` of `pixels` into the planes, or the whole picture where
    /// it is `None` or none has been read yet.
    fn read_bgrx(
        &mut self,
        pixels: &[u8],
        stride: usize,
        changed: Option<&[Rect]>,
    ) -> anyhow::Result<()> {
        let (w, h) = (usize::from(self.size.0), usize::from(self.size.1));
        anyhow::ensure!(
            stride >= w * 4 && pixels.len() >= (h - 1) * stride + w * 4,
            "a {w}x{h} picture at a stride of {stride} does not fit in {} bytes",
            pixels.len()
        );
        let whole = [Rect {
            x: 0,
            y: 0,
            width: self.size.0,
            height: self.size.1,
        }];
        let rects = match changed.filter(|_| self.filled) {
            Some(rects) => rects,
            None => {
                self.filled = true;
                &whole[..]
            }
        };
        for rect in rects {
            match self.planes.format {
                Format::Nv12 => self.nv12(pixels, stride, *rect)?,
                Format::I444 => self.i444(pixels, stride, *rect)?,
            }
        }
        Ok(())
    }

    /// Convert `rect` of `pixels` into the NV12 planes: `B, G, R, X` rows
    /// `stride` apart, the rectangle widened to whole 2×2 blocks within the
    /// picture, and on to the coded picture's even height at the bottom.
    ///
    /// The converter takes its rows a pair at a time, each pair a whole
    /// stride of every plane long, and an odd height's last row as the end of
    /// each plane's slice; so every pair but the last is converted where it
    /// lies, with slices of exactly its pairs, and the last from a copy of its
    /// two rows — the picture's last row twice where its height is odd, so
    /// the row's chroma is its own.
    fn nv12(&mut self, pixels: &[u8], stride: usize, rect: Rect) -> anyhow::Result<()> {
        let (w, h) = (usize::from(self.size.0), usize::from(self.size.1));
        let (left, top) = (usize::from(rect.x) & !1, usize::from(rect.y) & !1);
        let right = (usize::from(rect.x) + usize::from(rect.width))
            .next_multiple_of(2)
            .min(w);
        let bottom = (usize::from(rect.y) + usize::from(rect.height))
            .next_multiple_of(2)
            .min(h.next_multiple_of(2));
        if left >= right || top >= bottom {
            return Ok(());
        }
        let rw = right - left;
        self.planes.touch((left, top), (right, bottom));
        let ps = self.planes.stride;
        let last = bottom - 2;
        if last > top {
            let rgba = &pixels[top * stride + left * 4..last * stride + left * 4];
            nv12(
                &mut self.planes.y[top * ps + left..last * ps + left],
                &mut self.planes.uv[top / 2 * ps + left..last / 2 * ps + left],
                ps,
                rgba,
                stride,
                rw,
                last - top,
            )?;
        }
        let mut pair = std::mem::take(&mut self.rows);
        pair.clear();
        for row in [last, (last + 1).min(h - 1)] {
            pair.extend_from_slice(&pixels[row * stride + left * 4..row * stride + right * 4]);
        }
        let converted = nv12(
            &mut self.planes.y[last * ps + left..bottom * ps + left],
            &mut self.planes.uv[last / 2 * ps + left..bottom / 2 * ps + left],
            ps,
            &pair,
            rw * 4,
            rw,
            2,
        );
        self.rows = pair;
        converted
    }

    /// Convert `rect` of `pixels` into the 4:4:4 planes, clipped to the
    /// picture.
    ///
    /// The converter takes each plane's rows a whole stride long, and the
    /// last as the end of its slice; so every row but the last is converted
    /// where it lies, with slices of exactly those rows, and the last from a
    /// copy of it.
    fn i444(&mut self, pixels: &[u8], stride: usize, rect: Rect) -> anyhow::Result<()> {
        let (w, h) = (usize::from(self.size.0), usize::from(self.size.1));
        let (left, top) = (usize::from(rect.x).min(w), usize::from(rect.y).min(h));
        let right = (left + usize::from(rect.width)).min(w);
        let bottom = (top + usize::from(rect.height)).min(h);
        if left >= right || top >= bottom {
            return Ok(());
        }
        self.planes.touch((left, top), (right, bottom));
        let ps = self.planes.stride;
        let (width, last) = (right - left, bottom - 1);
        let [y, u, v] = <[&mut [u8]; 3]>::try_from(self.planes.split_mut())
            .map_err(|_| anyhow::anyhow!("planes at 4:4:4 that are not three"))?;
        if last > top {
            let span = top * ps + left..last * ps + left;
            i444(
                [&mut y[span.clone()], &mut u[span.clone()], &mut v[span]],
                ps,
                &pixels[top * stride + left * 4..last * stride + left * 4],
                stride,
                (width, last - top),
            )?;
        }
        self.rows.clear();
        self.rows
            .extend_from_slice(&pixels[last * stride + left * 4..last * stride + right * 4]);
        for plane in &mut self.line {
            plane.resize(width, 0);
        }
        let [line_y, line_u, line_v] = &mut self.line;
        i444(
            [line_y, line_u, line_v],
            width,
            &self.rows,
            width * 4,
            (width, 1),
        )?;
        let span = last * ps + left..last * ps + right;
        for (plane, line) in [y, u, v].into_iter().zip(&self.line) {
            plane[span.clone()].copy_from_slice(line);
        }
        Ok(())
    }
}

/// Convert `height` rows of `width` pixels, `B, G, R, X` rows `rgba_stride`
/// apart, into NV12 planes `stride` apart: BT.601 at studio swing. `height` is
/// even, and each slice is exactly its rows.
fn nv12(
    y: &mut [u8],
    uv: &mut [u8],
    stride: usize,
    rgba: &[u8],
    rgba_stride: usize,
    width: usize,
    height: usize,
) -> anyhow::Result<()> {
    use yuv::{
        BufferStoreMut, YuvBiPlanarImageMut, YuvConversionMode, YuvRange, YuvStandardMatrix,
    };
    let mut image = YuvBiPlanarImageMut {
        y_plane: BufferStoreMut::Borrowed(y),
        y_stride: stride as u32,
        uv_plane: BufferStoreMut::Borrowed(uv),
        uv_stride: stride as u32,
        width: width as u32,
        height: height as u32,
    };
    yuv::bgra_to_yuv_nv12(
        &mut image,
        rgba,
        rgba_stride as u32,
        YuvRange::Limited,
        YuvStandardMatrix::Bt601,
        YuvConversionMode::Professional,
    )
    .map_err(|e| anyhow::anyhow!("converting a {width}x{height} rectangle to NV12: {e}"))
}

/// Convert `height` rows of `width` pixels, `B, G, R, X` rows `rgba_stride`
/// apart, into the three planes of a 4:4:4 picture `stride` apart: BT.601 at
/// studio swing. Each slice is exactly its rows.
fn i444(
    [y, u, v]: [&mut [u8]; 3],
    stride: usize,
    rgba: &[u8],
    rgba_stride: usize,
    (width, height): (usize, usize),
) -> anyhow::Result<()> {
    use yuv::{BufferStoreMut, YuvConversionMode, YuvPlanarImageMut, YuvRange, YuvStandardMatrix};
    let mut image = YuvPlanarImageMut {
        y_plane: BufferStoreMut::Borrowed(y),
        y_stride: stride as u32,
        u_plane: BufferStoreMut::Borrowed(u),
        u_stride: stride as u32,
        v_plane: BufferStoreMut::Borrowed(v),
        v_stride: stride as u32,
        width: width as u32,
        height: height as u32,
    };
    yuv::bgra_to_yuv444(
        &mut image,
        rgba,
        rgba_stride as u32,
        YuvRange::Limited,
        YuvStandardMatrix::Bt601,
        YuvConversionMode::Professional,
    )
    .map_err(|e| anyhow::anyhow!("converting a {width}x{height} rectangle to 4:4:4: {e}"))
}
