//! Minimal anti-aliased vector drawing helper backed by Windows' built-in `gdiplus.dll`.
//! Zero external crate overhead — gives crisp DPI-aware rounded cards, switches, glyphs, and icons.

use std::ffi::c_void;
use std::ptr;

#[repr(C)]
struct GdiplusStartupInput {
    gdiplus_version: u32,
    debug_event_callback: *const c_void,
    suppress_background_thread: i32,
    suppress_external_codecs: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PointF {
    pub x: f32,
    pub y: f32,
}

#[link(name = "gdiplus")]
extern "system" {
    fn GdiplusStartup(
        token: *mut usize,
        input: *const GdiplusStartupInput,
        output: *mut c_void,
    ) -> i32;
    fn GdiplusShutdown(token: usize);

    fn GdipCreateFromHDC(hdc: *mut c_void, graphics: *mut *mut c_void) -> i32;
    fn GdipDeleteGraphics(graphics: *mut c_void) -> i32;
    fn GdipSetSmoothingMode(graphics: *mut c_void, mode: i32) -> i32;
    fn GdipSetInterpolationMode(graphics: *mut c_void, mode: i32) -> i32;
    fn GdipSetClipPath(graphics: *mut c_void, path: *mut c_void, combine_mode: i32) -> i32;
    fn GdipResetClip(graphics: *mut c_void) -> i32;

    fn GdipCreateSolidFill(color: u32, brush: *mut *mut c_void) -> i32;
    fn GdipDeleteBrush(brush: *mut c_void) -> i32;

    fn GdipCreatePen1(color: u32, width: f32, unit: i32, pen: *mut *mut c_void) -> i32;
    fn GdipSetPenStartCap(pen: *mut c_void, cap: i32) -> i32;
    fn GdipSetPenEndCap(pen: *mut c_void, cap: i32) -> i32;
    fn GdipSetPenLineJoin(pen: *mut c_void, join: i32) -> i32;
    fn GdipDeletePen(pen: *mut c_void) -> i32;

    fn GdipCreatePath(brush_mode: i32, path: *mut *mut c_void) -> i32;
    fn GdipDeletePath(path: *mut c_void) -> i32;
    fn GdipAddPathArc(
        path: *mut c_void,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        start: f32,
        sweep: f32,
    ) -> i32;
    fn GdipClosePathFigure(path: *mut c_void) -> i32;
    fn GdipFillPath(graphics: *mut c_void, brush: *mut c_void, path: *mut c_void) -> i32;
    fn GdipDrawPath(graphics: *mut c_void, pen: *mut c_void, path: *mut c_void) -> i32;

    fn GdipFillRectangle(
        graphics: *mut c_void,
        brush: *mut c_void,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) -> i32;
    fn GdipFillEllipse(
        graphics: *mut c_void,
        brush: *mut c_void,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) -> i32;
    fn GdipDrawArc(
        graphics: *mut c_void,
        pen: *mut c_void,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        start: f32,
        sweep: f32,
    ) -> i32;
    fn GdipDrawLines(
        graphics: *mut c_void,
        pen: *mut c_void,
        points: *const PointF,
        count: i32,
    ) -> i32;

    fn GdipCreateBitmapFromScan0(
        width: i32,
        height: i32,
        stride: i32,
        format: i32,
        scan0: *mut u8,
        bitmap: *mut *mut c_void,
    ) -> i32;
    fn GdipDisposeImage(image: *mut c_void) -> i32;
    fn GdipDrawImageRect(
        graphics: *mut c_void,
        image: *mut c_void,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) -> i32;
}

const SMOOTHING_MODE_ANTIALIAS: i32 = 4;
const INTERPOLATION_HIGH_QUALITY_BICUBIC: i32 = 7;
const UNIT_PIXEL: i32 = 2;
const LINE_CAP_ROUND: i32 = 2;
const LINE_JOIN_ROUND: i32 = 2;
const COMBINE_MODE_REPLACE: i32 = 0;
/// `PixelFormat32bppPARGB` (premultiplied BGRA in little-endian memory)
const PIXEL_FORMAT_32BPP_PARGB: i32 = 0x000E_200B;

/// Construct ARGB color for GDI+.
pub const fn argb(a: u8, r: u8, g: u8, b: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

/// Blend `over` (opaque RGB) on top of `base` (opaque RGB) with weight `pct` in 0..=100.
pub const fn mix_rgb(base: u32, over: u32, pct: u32) -> u32 {
    let inv = 100 - pct;
    let r = (((base >> 16) & 0xff) * inv + ((over >> 16) & 0xff) * pct) / 100;
    let g = (((base >> 8) & 0xff) * inv + ((over >> 8) & 0xff) * pct) / 100;
    let b = ((base & 0xff) * inv + (over & 0xff) * pct) / 100;
    argb(255, r as u8, g as u8, b as u8)
}

/// Override alpha channel of an ARGB color.
pub const fn with_alpha(col: u32, a: u8) -> u32 {
    (col & 0x00ff_ffff) | ((a as u32) << 24)
}

/// Convert ARGB color to Win32 COLORREF (0x00BBGGRR) for ClearType text rendering.
pub const fn to_colorref(argb_col: u32) -> u32 {
    let r = (argb_col >> 16) & 0xff;
    let g = (argb_col >> 8) & 0xff;
    let b = argb_col & 0xff;
    r | (g << 8) | (b << 16)
}

pub struct GdiPlusGuard {
    token: usize,
}

impl GdiPlusGuard {
    pub fn start() -> Self {
        let mut token = 0usize;
        let input = GdiplusStartupInput {
            gdiplus_version: 1,
            debug_event_callback: ptr::null(),
            suppress_background_thread: 0,
            suppress_external_codecs: 0,
        };
        unsafe {
            GdiplusStartup(&mut token, &input, ptr::null_mut());
        }
        Self { token }
    }
}

impl Drop for GdiPlusGuard {
    fn drop(&mut self) {
        if self.token != 0 {
            unsafe { GdiplusShutdown(self.token) };
        }
    }
}

pub struct Canvas {
    g: *mut c_void,
}

impl Canvas {
    pub unsafe fn from_hdc(hdc: *mut c_void) -> Option<Self> {
        let mut g = ptr::null_mut();
        if GdipCreateFromHDC(hdc, &mut g) == 0 && !g.is_null() {
            GdipSetSmoothingMode(g, SMOOTHING_MODE_ANTIALIAS);
            GdipSetInterpolationMode(g, INTERPOLATION_HIGH_QUALITY_BICUBIC);
            Some(Self { g })
        } else {
            None
        }
    }

    unsafe fn make_round_rect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> *mut c_void {
        let mut path = ptr::null_mut();
        GdipCreatePath(0, &mut path);
        let r = radius.min(w * 0.5).min(h * 0.5).max(0.5);
        let d = r * 2.0;
        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
        path
    }

    pub unsafe fn round_rect(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        fill: Option<u32>,
        stroke: Option<(u32, f32)>,
    ) {
        let path = Self::make_round_rect_path(x, y, w, h, radius);
        if path.is_null() {
            return;
        }
        if let Some(col) = fill {
            let mut brush = ptr::null_mut();
            if GdipCreateSolidFill(col, &mut brush) == 0 && !brush.is_null() {
                GdipFillPath(self.g, brush, path);
                GdipDeleteBrush(brush);
            }
        }
        if let Some((col, width)) = stroke {
            let mut pen = ptr::null_mut();
            if GdipCreatePen1(col, width, UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
                GdipDrawPath(self.g, pen, path);
                GdipDeletePen(pen);
            }
        }
        GdipDeletePath(path);
    }

    pub unsafe fn fill_rect_argb(&self, x: f32, y: f32, w: f32, h: f32, color: u32) {
        let mut brush = ptr::null_mut();
        if GdipCreateSolidFill(color, &mut brush) == 0 && !brush.is_null() {
            GdipFillRectangle(self.g, brush, x, y, w, h);
            GdipDeleteBrush(brush);
        }
    }

    pub unsafe fn clip_round_rect(&self, x: f32, y: f32, w: f32, h: f32, radius: f32) {
        let path = Self::make_round_rect_path(x, y, w, h, radius);
        if !path.is_null() {
            GdipSetClipPath(self.g, path, COMBINE_MODE_REPLACE);
            GdipDeletePath(path);
        }
    }

    pub unsafe fn reset_clip(&self) {
        GdipResetClip(self.g);
    }

    pub unsafe fn fill_circle(&self, cx: f32, cy: f32, r: f32, color: u32) {
        let mut brush = ptr::null_mut();
        if GdipCreateSolidFill(color, &mut brush) == 0 && !brush.is_null() {
            GdipFillEllipse(self.g, brush, cx - r, cy - r, r * 2.0, r * 2.0);
            GdipDeleteBrush(brush);
        }
    }

    pub unsafe fn stroke_arc(
        &self,
        cx: f32,
        cy: f32,
        r: f32,
        start_deg: f32,
        sweep_deg: f32,
        color: u32,
        width: f32,
    ) {
        let mut pen = ptr::null_mut();
        if GdipCreatePen1(color, width, UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
            GdipSetPenStartCap(pen, LINE_CAP_ROUND);
            GdipSetPenEndCap(pen, LINE_CAP_ROUND);
            GdipDrawArc(
                self.g,
                pen,
                cx - r,
                cy - r,
                r * 2.0,
                r * 2.0,
                start_deg,
                sweep_deg,
            );
            GdipDeletePen(pen);
        }
    }

    pub unsafe fn stroke_polyline(&self, pts: &[PointF], color: u32, width: f32) {
        if pts.len() < 2 {
            return;
        }
        let mut pen = ptr::null_mut();
        if GdipCreatePen1(color, width, UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
            GdipSetPenStartCap(pen, LINE_CAP_ROUND);
            GdipSetPenEndCap(pen, LINE_CAP_ROUND);
            GdipSetPenLineJoin(pen, LINE_JOIN_ROUND);
            GdipDrawLines(self.g, pen, pts.as_ptr(), pts.len() as i32);
            GdipDeletePen(pen);
        }
    }

    pub unsafe fn draw_pargb_bitmap(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        src_w: i32,
        src_h: i32,
        pargb_bytes: &[u8],
    ) {
        let expected = (src_w as usize)
            .saturating_mul(src_h as usize)
            .saturating_mul(4);
        if src_w <= 0 || src_h <= 0 || pargb_bytes.len() < expected {
            return;
        }
        // GdipCreateBitmapFromScan0 takes a mutable pointer even though GDI+ only reads it.
        // Copy into a short-lived local Vec so we never cast an immutable static to *mut u8.
        let mut buf = pargb_bytes[..expected].to_vec();
        let mut bmp = ptr::null_mut();
        let status = GdipCreateBitmapFromScan0(
            src_w,
            src_h,
            src_w * 4,
            PIXEL_FORMAT_32BPP_PARGB,
            buf.as_mut_ptr(),
            &mut bmp,
        );
        if status == 0 && !bmp.is_null() {
            GdipDrawImageRect(self.g, bmp, x, y, w, h);
            GdipDisposeImage(bmp);
        }
    }

    /// Render a single-channel alpha mask tinted with `color_argb` (premultiplied BGRA).
    pub unsafe fn draw_tinted_alpha_mask(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        src_w: i32,
        src_h: i32,
        alpha_mask: &[u8],
        color_argb: u32,
    ) {
        let count = (src_w as usize).saturating_mul(src_h as usize);
        if src_w <= 0 || src_h <= 0 || alpha_mask.len() < count {
            return;
        }
        let ca = (color_argb >> 24) & 0xFF;
        let cr = (color_argb >> 16) & 0xFF;
        let cg = (color_argb >> 8) & 0xFF;
        let cb = color_argb & 0xFF;

        let mut pargb = Vec::with_capacity(count * 4);
        for &m in &alpha_mask[..count] {
            let a = (m as u32 * ca + 127) / 255;
            let b = (cb * a + 127) / 255;
            let g = (cg * a + 127) / 255;
            let r = (cr * a + 127) / 255;
            pargb.push(b as u8);
            pargb.push(g as u8);
            pargb.push(r as u8);
            pargb.push(a as u8);
        }
        self.draw_pargb_bitmap(x, y, w, h, src_w, src_h, &pargb);
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        if !self.g.is_null() {
            unsafe { GdipDeleteGraphics(self.g) };
        }
    }
}
