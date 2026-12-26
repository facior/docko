//! Rysowanie przez GDI+ do bitmapy w pamięci (bez GPU i bez przeglądarki).
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Gdi::*, GdiPlus::*};
use windows::Win32::System::Com::{IStream, STREAM_SEEK_SET};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::*;

const PARGB: i32 = 0x000E200B;
const PNG: windows::core::GUID = windows::core::GUID::from_u128(0x557CF406_1A04_11D3_9A73_0000F81EF32E);

/// (plik PNG, szerokość, wysokość, miniatura mieszcząca się w tw x th); bitmapa zostaje u właściciela
pub fn to_png(b: HBITMAP, tw: i32, th: i32) -> Option<(Vec<u8>, i32, i32, (i32, i32, Vec<u8>))> {
    unsafe {
        let mut i = std::ptr::null_mut();
        if GdipCreateBitmapFromHBITMAP(b, HPALETTE::default(), &mut i) != Ok {
            return None;
        }
        let (mut w, mut h) = (0, 0);
        GdipGetImageWidth(i as _, &mut w);
        GdipGetImageHeight(i as _, &mut h);
        let save = || -> Option<Vec<u8>> {
            let s: IStream = SHCreateMemStream(None)?;
            if GdipSaveImageToStream(i as _, &s, &PNG, std::ptr::null()) != Ok {
                return None;
            }
            let mut n = 0u64;
            s.Seek(0, windows::Win32::System::Com::STREAM_SEEK_END, Some(&mut n)).ok()?;
            s.Seek(0, STREAM_SEEK_SET, None).ok()?;
            let (mut v, mut got) = (vec![0u8; n as usize], 0u32);
            s.Read(v.as_mut_ptr() as _, n as u32, Some(&mut got)).ok().ok()?;
            (got as u64 == n && n > 0).then_some(v)
        };
        let png = save();
        let k = (tw as f32 / w.max(1) as f32).min(th as f32 / h.max(1) as f32).min(1.0);
        let c = Canvas::new(((w as f32 * k) as i32).max(1), ((h as f32 * k) as i32).max(1));
        GdipDrawImageRect(c.g, i as _, 0.0, 0.0, c.w as f32, c.h as f32);
        GdipDisposeImage(i as _);
        Some((png?, w as i32, h as i32, (c.w, c.h, c.bytes())))
    }
}

pub fn from_png(b: &[u8]) -> Option<HBITMAP> {
    unsafe {
        let s = SHCreateMemStream(Some(b))?;
        let (mut i, mut out) = (std::ptr::null_mut(), HBITMAP::default());
        if GdipCreateBitmapFromStream(&s, &mut i) != Ok {
            return None;
        }
        let ok = GdipCreateHBITMAPFromBitmap(i, &mut out, 0xffffffff) == Ok;
        GdipDisposeImage(i as _);
        ok.then_some(out)
    }
}

pub fn init() {
    unsafe {
        let mut token = 0;
        let input = GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
        GdiplusStartup(&mut token, &input, std::ptr::null_mut());
    }
}

pub struct Image {
    ptr: *mut GpBitmap,
    _px: Vec<u8>,
}
impl Image {
    pub fn new((w, h, px): (i32, i32, Vec<u8>)) -> Self {
        let mut ptr = std::ptr::null_mut();
        unsafe { GdipCreateBitmapFromScan0(w, h, w * 4, PARGB, Some(px.as_ptr()), &mut ptr) };
        Self { ptr, _px: px }
    }
}
impl Drop for Image {
    fn drop(&mut self) {
        unsafe { GdipDisposeImage(self.ptr as _) };
    }
}

pub struct Canvas {
    pub w: i32,
    pub h: i32,
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    image: *mut GpBitmap,
    g: *mut GpGraphics,
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Self {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut info = BITMAPINFO::default();
            info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).expect("bitmapa docka");
            let old = SelectObject(dc, bmp.into());
            let (mut image, mut g) = (std::ptr::null_mut(), std::ptr::null_mut());
            GdipCreateBitmapFromScan0(w, h, w * 4, PARGB, Some(bits as *const u8), &mut image);
            GdipGetImageGraphicsContext(image as _, &mut g);
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetInterpolationMode(g, InterpolationModeHighQualityBicubic);
            GdipSetPixelOffsetMode(g, PixelOffsetModeHighQuality);
            GdipSetTextRenderingHint(g, TextRenderingHintAntiAliasGridFit);
            Self { w, h, dc, bmp, old, bits: bits as _, image, g }
        }
    }
    pub fn clear(&self) {
        unsafe { std::ptr::write_bytes(self.bits, 0, (self.w * self.h * 4) as usize) };
    }
    fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> *mut GpPath {
        let d = (r * 2.0).min(w).min(h).max(0.1);
        let mut p = std::ptr::null_mut();
        unsafe {
            GdipCreatePath(FillModeAlternate, &mut p);
            for (ax, ay, a) in [(x, y, 180.0), (x + w - d, y, 270.0), (x + w - d, y + h - d, 0.0), (x, y + h - d, 90.0)] {
                GdipAddPathArc(p, ax, ay, d, d, a, 90.0);
            }
            GdipClosePathFigure(p);
        }
        p
    }
    pub fn fill(&self, x: f32, y: f32, w: f32, h: f32, r: f32, argb: u32) {
        unsafe {
            let p = Self::rounded(x, y, w, h, r);
            let mut b = std::ptr::null_mut();
            GdipCreateSolidFill(argb, &mut b);
            GdipFillPath(self.g, b as _, p);
            GdipDeleteBrush(b as _);
            GdipDeletePath(p);
        }
    }
    pub fn outline(&self, x: f32, y: f32, w: f32, h: f32, r: f32, argb: u32, width: f32) {
        unsafe {
            let p = Self::rounded(x, y, w, h, r);
            let mut pen = std::ptr::null_mut();
            GdipCreatePen1(argb, width, UnitPixel, &mut pen);
            GdipDrawPath(self.g, pen, p);
            GdipDeletePen(pen);
            GdipDeletePath(p);
        }
    }
    pub fn image(&self, i: &Image, x: f32, y: f32, size: f32) {
        unsafe { GdipDrawImageRect(self.g, i.ptr as _, x, y, size, size) };
    }
    pub fn image_rect(&self, i: &Image, x: f32, y: f32, w: f32, h: f32) {
        unsafe { GdipDrawImageRect(self.g, i.ptr as _, x, y, w, h) };
    }
    /// Inna bitmapa przeskalowana do prostokąta, przycięta do `clip`
    pub fn canvas(&self, o: &Canvas, x: f32, y: f32, k: f32, clip: (f32, f32, f32, f32)) {
        unsafe {
            GdipFlush(o.g, FlushIntentionSync);
            GdipSetClipRect(self.g, clip.0, clip.1, clip.2, clip.3, CombineModeReplace);
            GdipDrawImageRect(self.g, o.image as _, x, y, o.w as f32 * k, o.h as f32 * k);
            GdipResetClip(self.g);
        }
    }
    /// Zaokrąglony prostokąt wypełniony bitmapą dopasowaną do szerokości
    pub fn texture(&self, o: &Canvas, x: f32, y: f32, w: f32, h: f32, r: f32) {
        unsafe {
            GdipFlush(o.g, FlushIntentionSync);
            let k = (w / o.w as f32).max(h / o.h as f32);
            let mut b = std::ptr::null_mut();
            GdipCreateTexture(o.image as _, WrapModeTileFlipXY, &mut b);
            GdipTranslateTextureTransform(b, x, y, MatrixOrderPrepend);
            GdipScaleTextureTransform(b, k, k, MatrixOrderPrepend);
            let p = Self::rounded(x, y, w, h, r);
            GdipFillPath(self.g, b as _, p);
            GdipDeletePath(p);
            GdipDeleteBrush(b as _);
        }
    }
    /// Kółko z kolorami tęczy: „wybierz własny”
    pub fn wheel(&self, x: f32, y: f32, r: f32) {
        for (i, col) in [0xffff6b6b, 0xffffc14d, 0xff7ed67e, 0xff4fc4d9, 0xff6f8cff, 0xffd67eea].into_iter().enumerate() {
            unsafe {
                let mut b = std::ptr::null_mut();
                GdipCreateSolidFill(col, &mut b);
                GdipFillPie(self.g, b as _, x - r, y - r, 2.0 * r, 2.0 * r, i as f32 * 60.0 - 0.5, 61.0);
                GdipDeleteBrush(b as _);
            }
        }
    }
    /// Jednoliniowy tekst wyśrodkowany w prostokącie; `draw = false` tylko mierzy szerokość.
    pub fn text(&self, s: &str, x: f32, y: f32, w: f32, h: f32, size: f32, bold: bool, argb: u32, draw: bool) -> f32 {
        self.string(s, x, y, w, h, size, bold, argb, draw, StringAlignmentCenter, w!("Segoe UI"))
    }
    /// Tekst od lewej
    pub fn label(&self, s: &str, x: f32, y: f32, w: f32, h: f32, size: f32, bold: bool, argb: u32) {
        self.string(s, x, y, w, h, size, bold, argb, true, StringAlignmentNear, w!("Segoe UI"));
    }
    /// Symbol z czcionki ikon Windows
    pub fn glyph(&self, s: &str, x: f32, y: f32, w: f32, h: f32, size: f32, argb: u32) {
        self.string(s, x, y, w, h, size, false, argb, true, StringAlignmentCenter, w!("Segoe Fluent Icons"));
    }
    fn string(&self, s: &str, x: f32, y: f32, w: f32, h: f32, size: f32, bold: bool, argb: u32, draw: bool, align: StringAlignment, face: PCWSTR) -> f32 {
        let s = HSTRING::from(s);
        unsafe {
            let (mut fam, mut font, mut fmt, mut brush) = (std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
            GdipCreateFontFamilyFromName(face, std::ptr::null_mut(), &mut fam);
            GdipCreateFont(fam, size, if bold { 1 } else { 0 }, UnitPixel, &mut font);
            GdipCreateStringFormat(0x1000, 0, &mut fmt); // bez zawijania
            GdipSetStringFormatAlign(fmt, align);
            GdipSetStringFormatLineAlign(fmt, StringAlignmentCenter);
            GdipSetStringFormatTrimming(fmt, StringTrimmingEllipsisCharacter);
            let r = RectF { X: x, Y: y, Width: w, Height: h };
            let mut size = RectF::default();
            if draw {
                GdipCreateSolidFill(argb, &mut brush);
                GdipDrawString(self.g, &s, s.len() as i32, font, &r, fmt, brush as _);
                GdipDeleteBrush(brush as _);
            } else {
                GdipMeasureString(self.g, &s, s.len() as i32, font, &r, fmt, &mut size, std::ptr::null_mut(), std::ptr::null_mut());
            }
            GdipDeleteStringFormat(fmt);
            GdipDeleteFont(font);
            GdipDeleteFontFamily(fam);
            size.Width
        }
    }
    pub fn show(&self, hwnd: HWND, x: i32, y: i32) {
        self.show_in(hwnd, x, y, None);
    }
    /// Jak wyżej, ale bez części wystającej poza `clip`, żeby chowający się dock nie wjechał na sąsiedni monitor
    pub fn show_in(&self, hwnd: HWND, x: i32, y: i32, clip: Option<RECT>) {
        let c = clip.unwrap_or(RECT { left: x, top: y, right: x + self.w, bottom: y + self.h });
        let from = POINT { x: (c.left - x).clamp(0, self.w - 1), y: (c.top - y).clamp(0, self.h - 1) };
        let size = SIZE { cx: (c.right - x).min(self.w).max(from.x + 1) - from.x, cy: (c.bottom - y).min(self.h).max(from.y + 1) - from.y };
        unsafe {
            GdipFlush(self.g, FlushIntentionSync);
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
            let _ = UpdateLayeredWindow(hwnd, None, Some(&POINT { x: x + from.x, y: y + from.y }), Some(&size), Some(self.dc), Some(&from), COLORREF(0), Some(&blend), ULW_ALPHA);
        }
    }
    pub fn blit(&self, dc: HDC) {
        unsafe {
            GdipFlush(self.g, FlushIntentionSync);
            let _ = BitBlt(dc, 0, 0, self.w, self.h, Some(self.dc), 0, 0, SRCCOPY);
        }
    }
    /// Kopia ekranu od podanego punktu
    pub fn grab(&self, x: i32, y: i32) {
        unsafe {
            let dc = GetDC(None);
            let _ = BitBlt(self.dc, 0, 0, self.w, self.h, Some(dc), x, y, SRCCOPY | CAPTUREBLT);
            ReleaseDC(None, dc);
            let _ = GdiFlush();
        }
        // ekran nie ma przezroczystości, a GDI zostawia ją pustą
        self.pixels().iter_mut().for_each(|p| *p |= 0xff000000);
    }
    #[allow(clippy::mut_from_ref)]
    fn pixels(&self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.bits as *mut u32, (self.w * self.h) as usize) }
    }
    pub fn pixel(&self, x: i32, y: i32) -> u32 {
        if x < 0 || y < 0 || x >= self.w || y >= self.h { 0xff000000 } else { self.pixels()[(y * self.w + x) as usize] }
    }
    pub fn bytes(&self) -> Vec<u8> {
        unsafe {
            GdipFlush(self.g, FlushIntentionSync);
            std::slice::from_raw_parts(self.bits, (self.w * self.h * 4) as usize).to_vec()
        }
    }
    /// Przyciemniona kopia
    pub fn dimmed(&self) -> Canvas {
        let c = Canvas::new(self.w, self.h);
        for (d, p) in c.pixels().iter_mut().zip(self.pixels().iter()) {
            *d = 0xff000000 | ((p >> 1) & 0x7f7f7f);
        }
        c
    }
    /// Powiększa n x n pikseli innej bitmapy bez wygładzania
    pub fn zoom(&self, o: &Canvas, sx: i32, sy: i32, n: i32, cell: i32, x: i32, y: i32) {
        unsafe { GdipFlush(self.g, FlushIntentionSync) };
        let px = self.pixels();
        for j in 0..n * cell {
            for i in 0..n * cell {
                px[((y + j) * self.w + x + i) as usize] = 0xff000000 | o.pixel(sx + i / cell, sy + j / cell);
            }
        }
    }
    pub fn blit_part(&self, dc: HDC, r: RECT) {
        unsafe { let _ = BitBlt(dc, r.left, r.top, r.right - r.left, r.bottom - r.top, Some(self.dc), r.left, r.top, SRCCOPY); }
    }
    /// Obraz z pliku w lewym górnym rogu (tylko do testów narzędzi)
    pub fn load(&self, path: &str) {
        unsafe {
            let mut i = std::ptr::null_mut();
            if GdipLoadImageFromFile(&HSTRING::from(path), &mut i) == Ok {
                let (mut w, mut h) = (0, 0);
                GdipGetImageWidth(i, &mut w);
                GdipGetImageHeight(i, &mut h);
                GdipDrawImageRect(self.g, i, 0.0, 0.0, w as f32, h as f32);
                GdipFlush(self.g, FlushIntentionSync);
                GdipDisposeImage(i);
            }
        }
    }
    pub fn save_png(&self, path: &str) {
        unsafe { GdipSaveImageToFile(self.image as _, &HSTRING::from(path), &PNG, std::ptr::null()) };
    }
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            GdipDeleteGraphics(self.g);
            GdipDisposeImage(self.image as _);
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}
