//! Premultiplied RGBA drawing. GDI supplies Unicode shaping and font fallback.
//! Rasterize text at twice display resolution, then cache coverage, not colors.
use std::{collections::HashMap, mem::size_of, ptr::null_mut, slice};
use tiny_skia::*;
use windows::{
    core::{w, Result},
    Win32::{Foundation::*, Graphics::Gdi::*},
};

pub struct Dib {
    pub dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    data: *mut u8,
    pub width: u32,
    pub height: u32,
}

impl Dib {
    pub fn new(width: u32, height: u32) -> Result<Self> {
        unsafe {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width as i32,
                    biHeight: -(height as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut data = null_mut();
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut data, None, 0)?;
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                let _ = DeleteObject(bitmap);
                return Err(windows::core::Error::from_win32());
            }
            let old = SelectObject(dc, bitmap);
            Ok(Self {
                dc,
                bitmap,
                old,
                data: data.cast(),
                width,
                height,
            })
        }
    }

    pub fn bytes(&mut self) -> &mut [u8] {
        // Top-down 32-bit DIB rows have no padding. The bitmap is owned by self.
        unsafe { slice::from_raw_parts_mut(self.data, (self.width * self.height * 4) as usize) }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.dc);
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq, Hash)]
pub enum Face {
    Body,
    Bold,
    Digits,
}

#[derive(Eq, PartialEq, Hash)]
struct Label {
    text: String,
    size: i32,
    width: u32,
    face: Face,
    center: bool,
}

#[derive(Default)]
pub struct TextCache(HashMap<Label, Vec<u8>>);

fn raster(key: &Label) -> Vec<u8> {
    let h = key.size as u32 * 2;
    let width = key.width as usize;
    let mut mask = vec![0; width * h as usize];
    let Ok(mut dib) = Dib::new(key.width * 2, h * 2) else {
        return mask;
    };
    dib.bytes().fill(0);
    unsafe {
        let (name, weight) = match key.face {
            Face::Body => (w!("Segoe UI"), 400),
            Face::Bold => (w!("Segoe UI Semibold"), 600),
            Face::Digits => (w!("Bahnschrift"), 550),
        };
        let font = CreateFontW(
            -key.size * 2,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET.0.into(),
            0,
            0,
            ANTIALIASED_QUALITY.0.into(),
            0,
            name,
        );
        let old = SelectObject(dib.dc, font);
        SetTextColor(dib.dc, COLORREF(0xffffff));
        SetBkMode(dib.dc, TRANSPARENT);
        let mut r = RECT {
            left: 0,
            top: 0,
            right: dib.width as i32,
            bottom: dib.height as i32,
        };
        let mut flags = DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX | DT_SINGLELINE;
        if key.center {
            flags |= DT_CENTER;
        }
        let mut text: Vec<u16> = key.text.encode_utf16().collect();
        DrawTextW(dib.dc, &mut text, &mut r, flags);
        let _ = GdiFlush();
        SelectObject(dib.dc, old);
        let _ = DeleteObject(font);
    }
    let raw = dib.bytes();
    let pitch = width * 8;
    for (idx, alpha) in mask.iter_mut().enumerate() {
        let i = idx / width * 2 * pitch + idx % width * 8;
        let total = raw[i + 1] as u32
            + raw[i + 5] as u32
            + raw[i + 1 + pitch] as u32
            + raw[i + 5 + pitch] as u32;
        *alpha = (total / 4) as u8;
    }
    mask
}

pub struct Canvas<'a> {
    pub pix: Pixmap,
    pub scale: f32,
    pub cache: &'a mut TextCache,
}

pub fn color(rgb: u32) -> Color {
    Color::from_rgba8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255)
}

pub fn round_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let r = r.min(w / 2.).min(h / 2.);
    let k = 0.5522848 * r;
    let a = x + w;
    let b = y + h;
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(a - r, y);
    p.cubic_to(a - r + k, y, a, y + r - k, a, y + r);
    p.line_to(a, b - r);
    p.cubic_to(a, b - r + k, a - r + k, b, a - r, b);
    p.line_to(x + r, b);
    p.cubic_to(x + r - k, b, x, b - r + k, x, b - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    p.close();
    p.finish().unwrap()
}

impl<'a> Canvas<'a> {
    pub fn new(w: f32, h: f32, scale: f32, cache: &'a mut TextCache) -> Self {
        Self {
            pix: Pixmap::new((w * scale).round() as u32, (h * scale).round() as u32).unwrap(),
            scale,
            cache,
        }
    }
    fn transform(&self) -> Transform {
        Transform::from_scale(self.scale, self.scale)
    }

    pub fn fill(&mut self, path: &Path, rgb: u32) {
        let mut paint = Paint::default();
        paint.set_color(color(rgb));
        self.pix
            .fill_path(path, &paint, FillRule::Winding, self.transform(), None);
    }
    pub fn gradient(&mut self, path: &Path, from: (f32, f32), to: (f32, f32), a: u32, b: u32) {
        let paint = Paint {
            shader: LinearGradient::new(
                Point::from_xy(from.0, from.1),
                Point::from_xy(to.0, to.1),
                vec![
                    GradientStop::new(0., color(a)),
                    GradientStop::new(1., color(b)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            )
            .unwrap(),
            ..Default::default()
        };
        self.pix
            .fill_path(path, &paint, FillRule::Winding, self.transform(), None);
    }
    pub fn stroke(&mut self, path: &Path, width: f32, rgb: u32) {
        let mut paint = Paint::default();
        paint.set_color(color(rgb));
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        };
        self.pix
            .stroke_path(path, &paint, &stroke, self.transform(), None);
    }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, rgb: u32) {
        if w > 0. && h > 0. {
            self.fill(&round_path(x, y, w, h, r), rgb);
        }
    }
    pub fn dot(&mut self, x: f32, y: f32, r: f32, c: u32) {
        self.fill(&PathBuilder::from_circle(x, y, r).unwrap(), c)
    }
    pub fn ring(&mut self, x: f32, y: f32, r: f32, width: f32, c: u32) {
        self.stroke(&PathBuilder::from_circle(x, y, r).unwrap(), width, c)
    }
    pub fn line(&mut self, pts: &[(f32, f32)], width: f32, c: u32) {
        let mut path = PathBuilder::new();
        path.move_to(pts[0].0, pts[0].1);
        for &(x, y) in &pts[1..] {
            path.line_to(x, y);
        }
        self.stroke(&path.finish().unwrap(), width, c);
    }
    pub fn polygon(&mut self, pts: &[(f32, f32)], c: u32) {
        let mut path = PathBuilder::new();
        path.move_to(pts[0].0, pts[0].1);
        for &(x, y) in &pts[1..] {
            path.line_to(x, y);
        }
        path.close();
        self.fill(&path.finish().unwrap(), c);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn label(
        &mut self,
        text: &str,
        x: f32,
        cy: f32,
        w: f32,
        size: f32,
        face: Face,
        c: u32,
        center: bool,
    ) {
        self.label_ink(text, x, cy, w, size, face, center, |_| c)
    }

    /// Vary ink across a cached glyph mask without reshaping text per frame.
    #[allow(clippy::too_many_arguments)]
    pub fn label_ink(
        &mut self,
        text: &str,
        x: f32,
        cy: f32,
        w: f32,
        size: f32,
        face: Face,
        center: bool,
        ink: impl Fn(f32) -> u32,
    ) {
        if text.is_empty() {
            return;
        }
        let key = Label {
            text: text.chars().take(256).collect(),
            width: (w * self.scale).round() as u32,
            size: (size * self.scale).round() as i32,
            face,
            center,
        };
        let x = (x * self.scale).round() as i32;
        let y = (cy * self.scale).round() as i32 - key.size;
        let width = key.width as usize;
        if self.cache.0.len() > 96 {
            self.cache.0.clear()
        }
        let mask = self.cache.0.entry(key).or_insert_with_key(raster);
        let pw = self.pix.width() as i32;
        let ph = self.pix.height() as i32;
        let data = self.pix.data_mut();
        for (j, row) in mask.chunks_exact(width).enumerate() {
            let dy = y + j as i32;
            if !(0..ph).contains(&dy) {
                continue;
            }
            for (i, &v) in row.iter().enumerate() {
                let dx = x + i as i32;
                if v == 0 || !(0..pw).contains(&dx) {
                    continue;
                }
                let offset = ((dy * pw + dx) * 4) as usize;
                let target = &mut data[offset..offset + 4];
                let c = ink(i as f32 / width as f32);
                let rgb = [(c >> 16) as u8, (c >> 8) as u8, c as u8];
                let a = v as u32;
                for k in 0..3 {
                    target[k] =
                        ((rgb[k] as u32 * a + target[k] as u32 * (255 - a) + 127) / 255) as u8;
                }
                target[3] = (a + target[3] as u32 * (255 - a) / 255) as u8;
            }
        }
    }

    pub fn cover(&mut self, cover: &crate::media::Cover, x: f32, y: f32, side: f32, r: f32) {
        let w = cover.width;
        let h = cover.height;
        let mut src = Pixmap::new(w, h).unwrap();
        for (p, s) in src
            .data_mut()
            .chunks_exact_mut(4)
            .zip(cover.rgba.chunks_exact(4))
        {
            let a = s[3] as u32;
            for i in 0..3 {
                p[i] = (s[i] as u32 * a / 255) as u8;
            }
            p[3] = s[3];
        }
        let mut mask = Mask::new(self.pix.width(), self.pix.height()).unwrap();
        mask.fill_path(
            &round_path(x, y, side, side, r),
            FillRule::Winding,
            true,
            self.transform(),
        );
        let k = side / w.min(h) as f32;
        let ox = (x + (side - k * w as f32) / 2.) * self.scale;
        let oy = (y + (side - k * h as f32) / 2.) * self.scale;
        let trans = Transform::from_row(k * self.scale, 0., 0., k * self.scale, ox, oy);
        let paint = PixmapPaint {
            quality: FilterQuality::Bilinear,
            ..Default::default()
        };
        self.pix
            .draw_pixmap(0, 0, src.as_ref(), &paint, trans, Some(&mask));
    }
}
