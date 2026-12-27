//! Drawing with GDI+ into a bitmap in memory (no GPU and no browser).
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Gdi::*, GdiPlus::*};
use windows::Win32::System::Com::{IStream, STREAM_SEEK_SET};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::*;

const PARGB: i32 = 0x000E200B;
const PNG: windows::core::GUID = windows::core::GUID::from_u128(0x557CF406_1A04_11D3_9A73_0000F81EF32E);

/// (PNG file, width, height, thumbnail that fits in tw x th); the bitmap stays with its owner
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

/// An image file scaled to fit in w x h; `cover` fills the whole area and crops instead
pub fn picture(path: &str, w: i32, h: i32, cover: bool) -> Option<(i32, i32, Vec<u8>)> {
    if std::fs::metadata(path).ok()?.len() > 50 << 20 {
        return None;
    }
    unsafe {
        let mut i = std::ptr::null_mut();
        if GdipLoadImageFromFile(&HSTRING::from(path), &mut i) != Ok {
            return None;
        }
        let (mut iw, mut ih) = (0, 0);
        GdipGetImageWidth(i, &mut iw);
        GdipGetImageHeight(i, &mut ih);
        let (iw, ih, wf, hf) = (iw.max(1) as f32, ih.max(1) as f32, w as f32, h as f32);
        let k = if cover { (wf / iw).max(hf / ih) } else { (wf / iw).min(hf / ih) };
        let c = Canvas::new(w, h);
        GdipDrawImageRect(c.g, i, (wf - iw * k) / 2.0, (hf - ih * k) / 2.0, iw * k, ih * k);
        GdipDisposeImage(i);
        Some((w, h, c.bytes()))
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
    /// text font and its scale; only the dock and what belongs to it change them
    face: std::cell::RefCell<HSTRING>,
    scale: std::cell::Cell<f32>,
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
            Self { w, h, dc, bmp, old, bits: bits as _, image, g, face: Default::default(), scale: std::cell::Cell::new(1.0) }
        }
    }
    /// The user's font for everything written from now on
    pub fn font(&self, s: &crate::config::Style) {
        *self.face.borrow_mut() = HSTRING::from(&s.font);
        self.scale.set(s.text_size as f32 / 100.0);
    }
    /// As `fill`, but from one color to another: down or across
    #[allow(clippy::too_many_arguments)]
    pub fn gradient(&self, x: f32, y: f32, w: f32, h: f32, r: f32, from: u32, to: u32, across: bool) {
        unsafe {
            let p = Self::rounded(x, y, w, h, r);
            let mut b = std::ptr::null_mut();
            // a little larger, because the brush repeats and its edge would show the other color
            let area = RectF { X: x - 1.0, Y: y - 1.0, Width: w + 2.0, Height: h + 2.0 };
            GdipCreateLineBrushFromRect(&area, from, to, if across { LinearGradientModeHorizontal } else { LinearGradientModeVertical }, WrapModeTileFlipXY, &mut b);
            GdipFillPath(self.g, b as _, p);
            GdipDeleteBrush(b as _);
            GdipDeletePath(p);
        }
    }
    /// A soft shadow around a rounded rectangle; nothing is drawn under it, so a transparent dock stays clean
    pub fn shadow(&self, x: f32, y: f32, w: f32, h: f32, r: f32, size: f32) {
        let n = size.ceil() as i32;
        for i in 0..n {
            let d = i as f32 + 0.5;
            let fade = 1.0 - d / size.max(1.0);
            self.outline(x - d, y - d, w + 2.0 * d, h + 2.0 * d, r + d, ((90.0 * fade * fade) as u32) << 24, 1.4);
        }
    }
    /// A line chart of values 0-1 with a light area below it
    pub fn chart(&self, v: &[f32], x: f32, y: f32, w: f32, h: f32, width: f32, argb: u32) {
        if v.len() < 2 {
            return;
        }
        let mut p: Vec<PointF> = v.iter().enumerate().map(|(i, a)| PointF { X: x + w * i as f32 / (v.len() - 1) as f32, Y: y + h * (1.0 - a.clamp(0.0, 1.0)) }).collect();
        unsafe {
            let (mut pen, mut b) = (std::ptr::null_mut(), std::ptr::null_mut());
            GdipCreatePen1(argb, width, UnitPixel, &mut pen);
            GdipDrawLines(self.g, pen, p.as_ptr(), p.len() as i32);
            GdipDeletePen(pen);
            p.extend([PointF { X: x + w, Y: y + h }, PointF { X: x, Y: y + h }]);
            GdipCreateSolidFill(argb & 0xffffff | 0x30000000, &mut b);
            GdipFillPolygon(self.g, b as _, p.as_ptr(), p.len() as i32, FillModeAlternate);
            GdipDeleteBrush(b as _);
        }
    }
    /// Makes the whole picture more transparent
    pub fn fade(&self, percent: u32) {
        unsafe {
            GdipFlush(self.g, FlushIntentionSync);
            std::slice::from_raw_parts_mut(self.bits, (self.w * self.h * 4) as usize).iter_mut().for_each(|b| *b = (*b as u32 * percent.min(100) / 100) as u8);
        }
    }
    pub fn from_picture((w, h, px): (i32, i32, Vec<u8>)) -> Self {
        let c = Self::new(w, h);
        c.image_rect(&Image::new((w, h, px)), 0.0, 0.0, w as f32, h as f32);
        c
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
    /// Another bitmap scaled to a rectangle and cropped to `clip`
    pub fn canvas(&self, o: &Canvas, x: f32, y: f32, k: f32, clip: (f32, f32, f32, f32)) {
        unsafe {
            GdipFlush(o.g, FlushIntentionSync);
            GdipSetClipRect(self.g, clip.0, clip.1, clip.2, clip.3, CombineModeReplace);
            GdipDrawImageRect(self.g, o.image as _, x, y, o.w as f32 * k, o.h as f32 * k);
            GdipResetClip(self.g);
        }
    }
    /// A rounded rectangle filled with a bitmap fitted to its width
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
    /// A circle with rainbow colors: "choose your own"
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
    /// One line of text centered in a rectangle; `draw = false` only measures the width.
    pub fn text(&self, s: &str, x: f32, y: f32, w: f32, h: f32, size: f32, bold: bool, argb: u32, draw: bool) -> f32 {
        self.string(s, x, y, w, h, size * self.scale.get(), bold, argb, draw, StringAlignmentCenter, self.face())
    }
    /// Text aligned to the left
    pub fn label(&self, s: &str, x: f32, y: f32, w: f32, h: f32, size: f32, bold: bool, argb: u32) {
        self.string(s, x, y, w, h, size * self.scale.get(), bold, argb, true, StringAlignmentNear, self.face());
    }
    fn face(&self) -> PCWSTR {
        let f = self.face.borrow();
        // the text stays in `self` until the next change of the font
        if f.is_empty() { w!("Segoe UI") } else { PCWSTR(f.as_ptr()) }
    }
    /// A symbol from the Windows icon font
    pub fn glyph(&self, s: &str, x: f32, y: f32, w: f32, h: f32, size: f32, argb: u32) {
        self.string(s, x, y, w, h, size, false, argb, true, StringAlignmentCenter, w!("Segoe Fluent Icons"));
    }
    fn string(&self, s: &str, x: f32, y: f32, w: f32, h: f32, size: f32, bold: bool, argb: u32, draw: bool, align: StringAlignment, face: PCWSTR) -> f32 {
        let s = HSTRING::from(s);
        unsafe {
            let (mut fam, mut font, mut fmt, mut brush) = (std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
            // a font from someone else's style may not be installed here
            if GdipCreateFontFamilyFromName(face, std::ptr::null_mut(), &mut fam) != Ok {
                let icons = face.to_string().is_ok_and(|f| f.contains("Icons"));
                GdipCreateFontFamilyFromName(if icons { w!("Segoe MDL2 Assets") } else { w!("Segoe UI") }, std::ptr::null_mut(), &mut fam);
            }
            GdipCreateFont(fam, size, if bold { 1 } else { 0 }, UnitPixel, &mut font);
            GdipCreateStringFormat(0x1000, 0, &mut fmt); // no wrapping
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
    /// As above, but without the part outside `clip`, so that a hiding dock doesn't slide onto the next monitor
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
            let hwnd = WindowFromDC(dc);
            if !hwnd.is_invalid() {
                SHOWN.with_borrow_mut(|v| {
                    v.retain(|s| s.0 != hwnd && s.1 != self.dc);
                    v.push((hwnd, self.dc, self.w, self.h));
                });
            }
        }
    }
    /// A copy of the screen from the given point
    pub fn grab(&self, x: i32, y: i32) {
        unsafe {
            let dc = GetDC(None);
            let _ = BitBlt(self.dc, 0, 0, self.w, self.h, Some(dc), x, y, SRCCOPY | CAPTUREBLT);
            ReleaseDC(None, dc);
            let _ = GdiFlush();
        }
        // the screen has no transparency, and GDI leaves that channel empty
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
    /// A darkened copy
    pub fn dimmed(&self) -> Canvas {
        let c = Canvas::new(self.w, self.h);
        for (d, p) in c.pixels().iter_mut().zip(self.pixels().iter()) {
            *d = 0xff000000 | ((p >> 1) & 0x7f7f7f);
        }
        c
    }
    /// Enlarges n x n pixels of another bitmap without smoothing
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
    /// An image from a file in the top left corner (only for testing the tools)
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
/// The last picture of a window. Windows sometimes asks for painting during another operation, while the window's state
/// is busy; skipping that paint would leave the window white.
pub fn blit_last(hwnd: HWND, dc: HDC) {
    SHOWN.with_borrow(|v| {
        if let Some(&(_, from, w, h)) = v.iter().find(|s| s.0 == hwnd) {
            unsafe { let _ = BitBlt(dc, 0, 0, w, h, Some(from), 0, 0, SRCCOPY); }
        }
    });
}

thread_local!(static SHOWN: std::cell::RefCell<Vec<(HWND, HDC, i32, i32)>> = const { std::cell::RefCell::new(vec![]) });

impl Drop for Canvas {
    fn drop(&mut self) {
        let _ = SHOWN.try_with(|v| v.borrow_mut().retain(|s| s.1 != self.dc));
        unsafe {
            GdipDeleteGraphics(self.g);
            GdipDisposeImage(self.image as _);
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}
