//! PNG with Windows Imaging Component (render job frames): 32-bit BGRA with straight
//! alpha in, an 8-bit RGBA sRGB PNG out. The same pixels always give the same bytes (WIC writes
//! no time or other varying metadata), which the render's tests rely on.
//!
//! One [`Png`] per thread (WIC's factory is created on the calling thread's COM apartment). Its
//! buffer is sized for the worst case of the largest picture it has encoded (raw size plus zlib's
//! stored-block overhead), allocated once and reused.

use windows::core::GUID;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::IPropertyBag2;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, STREAM_SEEK_CUR,
};

use super::FrameError;

fn wic(e: windows::core::Error) -> FrameError {
    FrameError::Gpu(format!("PNG: {e}"))
}

pub struct Png {
    factory: IWICImagingFactory,
    buf: Vec<u8>,
}

// SAFETY: the factory is created in the multithreaded apartment (WIC's factory is free-threaded
// there) and a `Png` is used by one thread at a time (`&mut self`).
unsafe impl Send for Png {}

impl Png {
    pub fn new() -> Result<Self, FrameError> {
        // SAFETY: COM on this thread (an apartment that's already set up is fine: S_FALSE).
        let factory = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(wic)?
        };
        Ok(Self {
            factory,
            buf: Vec::new(),
        })
    }

    /// Encodes a w×h BGRA picture with straight alpha (`stride` bytes per row).
    // WIC writes the picture into the buffer it is given: it must be borrowed mutably.
    #[allow(clippy::unnecessary_mut_passed)]
    pub fn encode(
        &mut self,
        w: u32,
        h: u32,
        stride: u32,
        bgra: &[u8],
    ) -> Result<Vec<u8>, FrameError> {
        let rows = stride as usize * h as usize;
        if w == 0 || h == 0 || stride < w * 4 || bgra.len() < rows {
            return Err(FrameError::Gpu("PNG: short picture".into()));
        }
        // Raw RGBA plus a filter byte per row, zlib's 5 bytes per 64 KB stored block, and the
        // chunks around it.
        let need = (w as usize * 4 + 1) * h as usize;
        let need = need + need / 65_535 * 5 + 64 * 1024;
        if self.buf.len() < need {
            self.buf = vec![0; need];
        }
        let len = unsafe {
            let stream = self.factory.CreateStream().map_err(wic)?;
            stream.InitializeFromMemory(&mut self.buf).map_err(wic)?;
            let encoder = self
                .factory
                .CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())
                .map_err(wic)?;
            encoder
                .Initialize(&stream, WICBitmapEncoderNoCache)
                .map_err(wic)?;
            let mut frame: Option<IWICBitmapFrameEncode> = None;
            let mut bag: Option<IPropertyBag2> = None;
            encoder.CreateNewFrame(&mut frame, &mut bag).map_err(wic)?;
            let frame = frame.ok_or_else(|| FrameError::Gpu("PNG: no frame".into()))?;
            frame.Initialize(bag.as_ref()).map_err(wic)?;
            frame.SetSize(w, h).map_err(wic)?;
            let mut format: GUID = GUID_WICPixelFormat32bppBGRA;
            frame.SetPixelFormat(&mut format).map_err(wic)?;
            if format != GUID_WICPixelFormat32bppBGRA {
                return Err(FrameError::Gpu("PNG: pixel format refused".into()));
            }
            frame.WritePixels(h, stride, &bgra[..rows]).map_err(wic)?;
            frame.Commit().map_err(wic)?;
            encoder.Commit().map_err(wic)?;
            let mut pos = 0u64;
            stream
                .Seek(0, STREAM_SEEK_CUR, Some(&mut pos))
                .map_err(wic)?;
            pos as usize
        };
        if len < 8 || len >= self.buf.len() {
            return Err(FrameError::Gpu("PNG: buffer full".into()));
        }
        Ok(self.buf[..len].to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Decodes with WIC: (width, height, pixels in WIC's memory order, straight BGRA).
    fn decode(png: &[u8]) -> (u32, u32, Vec<u8>) {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let f: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
            let s = f.CreateStream().unwrap();
            let copy = png.to_vec();
            s.InitializeFromMemory(&copy).unwrap();
            let d = f
                .CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
                .unwrap();
            let fr = d.GetFrame(0).unwrap();
            let pf = fr.GetPixelFormat().unwrap();
            assert_eq!(
                pf, GUID_WICPixelFormat32bppBGRA,
                "8 bits a channel, straight alpha"
            );
            let (mut w, mut h) = (0, 0);
            fr.GetSize(&mut w, &mut h).unwrap();
            let mut px = vec![0u8; (w * h * 4) as usize];
            fr.CopyPixels(std::ptr::null(), w * 4, &mut px).unwrap();
            (w, h, px)
        }
    }

    fn picture(w: u32, h: u32) -> Vec<u8> {
        // Transparent, with a half-transparent white box (straight: 255, 255, 255, 128) and an
        // opaque blue pixel row.
        let mut px = vec![0u8; (w * h * 4) as usize];
        for y in 4..12 {
            for x in 8..24 {
                let i = ((y * w + x) * 4) as usize;
                px[i..i + 4].copy_from_slice(&[255, 255, 255, 128]);
            }
        }
        for x in 0..w {
            let i = ((20 * w + x) * 4) as usize;
            px[i..i + 4].copy_from_slice(&[255, 0, 0, 255]);
        }
        px
    }

    #[test]
    fn writes_straight_rgba_that_decodes_back_exactly() {
        let (w, h) = (64u32, 36u32);
        let px = picture(w, h);
        let out = Png::new().unwrap().encode(w, h, w * 4, &px).unwrap();
        assert_eq!(&out[..8], b"\x89PNG\r\n\x1a\n");
        // IHDR: 8 bits a channel, color type 6 (RGBA).
        assert_eq!(&out[12..16], b"IHDR");
        assert_eq!((out[24], out[25]), (8, 6), "an 8-bit RGBA PNG");
        let (dw, dh, bgra) = decode(&out);
        assert_eq!((dw, dh), (w, h));
        let at = |x: u32, y: u32| {
            let i = ((y * w + x) * 4) as usize;
            [bgra[i], bgra[i + 1], bgra[i + 2], bgra[i + 3]]
        };
        assert_eq!(at(0, 0), [0, 0, 0, 0]);
        assert_eq!(
            at(10, 5),
            [255, 255, 255, 128],
            "straight, not premultiplied"
        );
        assert_eq!(at(3, 20), [255, 0, 0, 255], "blue stays blue");
    }

    #[test]
    fn the_same_pixels_give_the_same_bytes() {
        let (w, h) = (320u32, 180u32);
        let px = picture(w, h);
        let mut p = Png::new().unwrap();
        let a = p.encode(w, h, w * 4, &px).unwrap();
        let b = p.encode(w, h, w * 4, &px).unwrap();
        let c = Png::new().unwrap().encode(w, h, w * 4, &px).unwrap();
        assert_eq!(a, b);
        assert_eq!(a, c);
        assert!(
            a.len() < 4096,
            "a mostly transparent frame stays small ({} bytes)",
            a.len()
        );
    }

    #[test]
    fn noise_fits_the_buffer() {
        let (w, h) = (256u32, 128u32);
        let px: Vec<u8> = (0..w * h * 4)
            .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
            .collect();
        let out = Png::new().unwrap().encode(w, h, w * 4, &px).unwrap();
        let (_, _, bgra) = decode(&out);
        assert!(bgra == px, "lossless");
    }
}
