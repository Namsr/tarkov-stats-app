//! Native HWND controls keep keyboard, focus and accessibility. Each paint pass binds
//! a reusable Direct2D target to the supplied window or list-row device context.
use super::{BACKGROUND, BORDER, GREEN, MAP_TILE_BYTES, MAP_TILES, MUTED, TEXT};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};
use windows_sys::Win32::{Foundation::RECT, Graphics::Gdi::*};
use winrt::{
    Win32::{
        Foundation as F,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi,
        },
    },
    core::{PCWSTR, Result, w},
};

thread_local! {
    static DPI:Cell<i32>=const{Cell::new(96)};
    static ENGINE:RefCell<Option<Engine>>=const{RefCell::new(None)};
}
pub fn px(v: i32) -> i32 {
    (v as f64 * DPI.get() as f64 / 96.).round() as i32
}
pub fn dip(v: i32) -> i32 {
    (v as f64 * 96. / DPI.get() as f64).round() as i32
}
pub fn set_dpi(dpi: u32) {
    DPI.set(dpi.max(96) as i32);
}
pub fn logical(r: RECT) -> RECT {
    RECT {
        left: dip(r.left),
        top: dip(r.top),
        right: dip(r.right),
        bottom: dip(r.bottom),
    }
}
fn color(c: u32) -> D2D1_COLOR_F {
    let f = |i: u32| ((c >> i) & 255) as f32 / 255.;
    D2D1_COLOR_F {
        r: f(0),
        g: f(8),
        b: f(16),
        a: 1.,
    }
}
const FORMAT: D2D1_PIXEL_FORMAT = D2D1_PIXEL_FORMAT {
    format: DXGI_FORMAT_B8G8R8A8_UNORM,
    alphaMode: D2D1_ALPHA_MODE_IGNORE,
};
struct Engine {
    factory: ID2D1Factory,
    text: IDWriteFactory,
    surfaces: HashMap<Layer, Rc<Surface>>,
    formats: HashMap<(usize, bool), IDWriteTextFormat>,
    layouts: HashMap<(usize, bool, i32, i32, String), IDWriteTextLayout>,
}
#[derive(Clone, Copy, Hash, Eq, PartialEq)]
pub enum Layer {
    Page,
    History,
    Locations,
    Button,
    Day,
    Switch,
    Combo,
}
// Binding a new screen DC for every small control is expensive. Reuse an
// offscreen target per control class and present only the painted rectangle.
struct Buffer {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    w: i32,
    h: i32,
}
impl Buffer {
    fn allocate(screen: HDC, w: i32, h: i32) -> Option<Self> {
        unsafe {
            let dc = CreateCompatibleDC(screen);
            if dc.is_null() {
                return None;
            }
            let bitmap = CreateCompatibleBitmap(screen, w, h);
            if bitmap.is_null() {
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bitmap);
            Some(Self {
                dc,
                bitmap,
                old,
                w,
                h,
            })
        }
    }
}
impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
struct Surface {
    buffer: RefCell<Option<Buffer>>,
    target: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    maps: RefCell<HashMap<usize, ID2D1Bitmap>>,
}
enum TextAnchor {
    Default,
    InkCenter,
    Baseline(i32),
}

pub struct Canvas {
    destination: HDC,
    rect: RECT,
    layer: Layer,
    surface: Rc<Surface>,
    left: i32,
    top: i32,
}
pub fn init() -> Result<()> {
    let engine = Engine {
        factory: unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? },
        text: unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? },
        surfaces: HashMap::new(),
        formats: HashMap::new(),
        layouts: HashMap::new(),
    };
    ENGINE.with(|slot| *slot.borrow_mut() = Some(engine));
    Ok(())
}
pub fn clear_fonts() {
    ENGINE.with(|s| {
        if let Some(e) = s.borrow_mut().as_mut() {
            e.layouts.clear();
            e.formats.clear()
        }
    });
}
impl Engine {
    fn surface(&mut self, layer: Layer) -> Result<Rc<Surface>> {
        if let Some(s) = self.surfaces.get(&layer) {
            return Ok(s.clone());
        }
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: FORMAT,
            ..Default::default()
        };
        unsafe {
            let target = self.factory.CreateDCRenderTarget(&props)?;
            let brush = target.CreateSolidColorBrush(&color(TEXT), None)?;
            let s = Rc::new(Surface {
                target,
                brush,
                maps: Default::default(),
                buffer: RefCell::new(None),
            });
            self.surfaces.insert(layer, s.clone());
            Ok(s)
        }
    }
    fn format(&mut self, font: HFONT, center: bool) -> Result<IDWriteTextFormat> {
        let key = (font as usize, center);
        if let Some(f) = self.formats.get(&key) {
            return Ok(f.clone());
        }
        unsafe {
            let mut lf = LOGFONTW::default();
            GetObjectW(
                font,
                size_of::<LOGFONTW>() as i32,
                (&mut lf as *mut LOGFONTW).cast(),
            );
            let f = self.text.CreateTextFormat(
                PCWSTR(lf.lfFaceName.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT(lf.lfWeight),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                lf.lfHeight.abs().max(12) as f32,
                w!("ru-RU"),
            )?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let trim = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                ..Default::default()
            };
            let ellipsis = self.text.CreateEllipsisTrimmingSign(&f)?;
            f.SetTrimming(&trim, &ellipsis)?;
            if center {
                f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            }
            self.formats.insert(key, f.clone());
            Ok(f)
        }
    }
}
impl Canvas {
    pub fn begin(dc: HDC, r: RECT, layer: Layer) -> Option<Self> {
        if r.right <= r.left || r.bottom <= r.top {
            return None;
        }
        let surface = ENGINE.with(|slot| slot.borrow_mut().as_mut()?.surface(layer).ok())?;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        unsafe {
            let mut slot = surface.buffer.borrow_mut();
            if slot.as_ref().is_none_or(|b| b.w < w || b.h < h) {
                let bw = slot.as_ref().map_or(w, |b| b.w.max(w));
                let bh = slot.as_ref().map_or(h, |b| b.h.max(h));
                let buffer = Buffer::allocate(dc, bw, bh)?;
                let bounds = F::RECT {
                    left: 0,
                    top: 0,
                    right: bw,
                    bottom: bh,
                };
                surface.target.BindDC(Gdi::HDC(buffer.dc), &bounds).ok()?;
                *slot = Some(buffer);
            }
            surface.target.SetDpi(DPI.get() as f32, DPI.get() as f32);
            surface.target.BeginDraw();
        }
        Some(Self {
            layer,
            destination: dc,
            rect: r,
            surface,
            left: dip(r.left),
            top: dip(r.top),
        })
    }
    fn bounds(&self, r: RECT, pad: f32) -> D2D_RECT_F {
        D2D_RECT_F {
            left: (r.left - self.left) as f32 + pad,
            top: (r.top - self.top) as f32 + pad,
            right: (r.right - self.left) as f32 - pad,
            bottom: (r.bottom - self.top) as f32 - pad,
        }
    }
    fn brush(&self, c: u32) -> &ID2D1SolidColorBrush {
        unsafe {
            self.surface.brush.SetColor(&color(c));
        }
        &self.surface.brush
    }
    pub fn day_number(&self, value: &str, r: RECT, font: HFONT, c: u32) {
        self.draw_layout(value, r, font, c, true, TextAnchor::InkCenter);
    }
    pub fn text(&self, value: &str, r: RECT, font: HFONT, c: u32, center: bool) {
        self.draw_layout(value, r, font, c, center, TextAnchor::Default);
    }
    pub fn baseline_text(&self, value: &str, r: RECT, font: HFONT, c: u32, baseline: i32) {
        self.draw_layout(value, r, font, c, false, TextAnchor::Baseline(baseline));
    }
    fn draw_layout(
        &self,
        value: &str,
        r: RECT,
        font: HFONT,
        c: u32,
        center: bool,
        anchor: TextAnchor,
    ) {
        if r.right <= r.left || value.is_empty() {
            return;
        }
        let layout = ENGINE.with(|slot| {
            let mut slot = slot.borrow_mut();
            let e = slot.as_mut()?;
            let key = (
                font as usize,
                center,
                r.right - r.left,
                r.bottom - r.top,
                value.to_owned(),
            );
            if let Some(layout) = e.layouts.get(&key) {
                return Some(layout.clone());
            }
            let format = e.format(font, center).ok()?;
            let chars: Vec<_> = value.encode_utf16().collect();
            let layout = unsafe {
                e.text
                    .CreateTextLayout(&chars, &format, key.2 as f32, key.3 as f32)
            }
            .ok()?;
            if e.layouts.len() >= 384 {
                e.layouts.clear();
            }
            e.layouts.insert(key, layout.clone());
            Some(layout)
        });
        if let Some(layout) = layout {
            let mut origin = D2D1_ELLIPSE::default().point;
            origin.X = (r.left - self.left) as f32;
            origin.Y = (r.top - self.top) as f32;
            unsafe {
                // Fallback glyphs such as ≥ and ≈ can change a line's ascent.
                if let TextAnchor::Baseline(y) = anchor {
                    let mut line = [DWRITE_LINE_METRICS::default()];
                    let mut count = 0;
                    if layout.GetLineMetrics(Some(&mut line), &mut count).is_ok() && count == 1 {
                        origin.Y = (y - self.top) as f32 - line[0].baseline;
                    }
                }
                if matches!(anchor, TextAnchor::InkCenter)
                    && let Ok(bounds) = layout.GetOverhangMetrics()
                {
                    // Align the actual digit outlines, excluding side bearings and line leading.
                    origin.X += (bounds.left - bounds.right) * 0.5;
                    origin.Y += (bounds.top - bounds.bottom) * 0.5;
                }
                self.surface.target.DrawTextLayout(
                    origin,
                    &layout,
                    self.brush(c),
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                );
            }
        }
    }
    pub fn clipped(&self, clip: RECT, paint: impl FnOnce()) {
        if clip.bottom <= clip.top {
            return;
        }
        unsafe {
            self.surface
                .target
                .PushAxisAlignedClip(&self.bounds(clip, 0.), D2D1_ANTIALIAS_MODE_ALIASED);
        }
        paint();
        unsafe {
            self.surface.target.PopAxisAlignedClip();
        }
    }
    pub fn edge_row(&self, clip: RECT, paint: impl Fn(i32, i32)) {
        self.clipped(clip, || {
            for (dx, dy, alpha) in [
                (0, 0, 0.12),
                (-1, 0, 0.075),
                (1, 0, 0.075),
                (0, 1, 0.065),
                (0, -1, 0.065),
                (-2, 0, 0.04),
                (2, 0, 0.04),
            ] {
                unsafe {
                    self.surface.brush.SetOpacity(alpha);
                }
                paint(dx, dy);
            }
            unsafe {
                self.surface.brush.SetOpacity(1.);
            }
        });
    }
    pub fn map(&self, i: usize, x: i32, y: i32, width: i32) {
        let mut maps = self.surface.maps.borrow_mut();
        #[cfg(feature = "signing")]
        let (atlas,slot) = (MAP_TILES,i);
        #[cfg(not(feature = "signing"))]
        let (atlas, slot) = if i >= MAP_TILES.len() / MAP_TILE_BYTES {
            (
                &include_bytes!("../../assets/map-thumbnails/extra.bgra")[..],
                i - MAP_TILES.len() / MAP_TILE_BYTES,
            )
        } else {
            (MAP_TILES, i)
        };
        let Some(bytes) = atlas.get(slot * MAP_TILE_BYTES..(slot + 1) * MAP_TILE_BYTES) else {
            return;
        };
        let t = &self.surface.target;
        unsafe {
            if let std::collections::hash_map::Entry::Vacant(slot) = maps.entry(i) {
                let props = D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                        ..FORMAT
                    },
                    dpiX: 96.,
                    dpiY: 96.,
                };
                let Ok(b) = t.CreateBitmap(
                    D2D_SIZE_U {
                        width: 40,
                        height: 30,
                    },
                    Some(bytes.as_ptr().cast()),
                    160,
                    &props,
                ) else {
                    return;
                };
                slot.insert(b);
            }
            let dest = self.bounds(
                RECT {
                    left: x,
                    top: y,
                    right: x + width,
                    bottom: y + width * 3 / 4,
                },
                0.,
            );
            t.DrawBitmap(
                &maps[&i],
                Some(&dest),
                1.,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
    }
}
impl Drop for Canvas {
    fn drop(&mut self) {
        if unsafe { self.surface.target.EndDraw(None, None) }.is_ok() {
            if let Some(b) = self.surface.buffer.borrow().as_ref() {
                let r = self.rect;
                unsafe {
                    BitBlt(
                        self.destination,
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        b.dc,
                        0,
                        0,
                        SRCCOPY,
                    );
                }
            }
        } else {
            ENGINE.with(|slot| {
                if let Some(e) = slot.borrow_mut().as_mut() {
                    e.surfaces.remove(&self.layer);
                }
            });
        }
    }
}
pub fn fill(dc: &Canvas, r: &RECT, c: u32) {
    unsafe {
        dc.surface
            .target
            .FillRectangle(&dc.bounds(*r, 0.), dc.brush(c));
    }
}
pub fn frame(dc: &Canvas, r: &RECT, c: u32) {
    unsafe {
        dc.surface
            .target
            .DrawRectangle(&dc.bounds(*r, 0.5), dc.brush(c), 1., None);
    }
}
pub fn date_shape(dc: &Canvas, r: RECT, color: u32, margin: f32, progress: f32) {
    let mut bounds = dc.bounds(r, 0.);
    bounds.left += margin;
    bounds.right -= margin;
    let radius = 3.5 + (0.5 * (bounds.bottom - bounds.top) - 3.5) * progress;
    let shape = D2D1_ROUNDED_RECT {
        rect: bounds,
        radiusX: radius,
        radiusY: radius,
    };
    unsafe {
        dc.surface
            .target
            .FillRoundedRectangle(&shape, dc.brush(color));
    }
}

pub fn rounded(dc: &Canvas, r: RECT, base: u32, border: u32, diameter: i32) {
    let radius = diameter as f32 / 2.;
    let shape = D2D1_ROUNDED_RECT {
        rect: dc.bounds(r, 0.5),
        radiusX: radius,
        radiusY: radius,
    };
    unsafe {
        let t = &dc.surface.target;
        t.FillRoundedRectangle(&shape, dc.brush(base));
        t.DrawRoundedRectangle(&shape, dc.brush(border), 1., None);
    }
}
fn circle(dc: &Canvas, x: f32, y: f32, radius: f32, c: u32) {
    let mut shape = D2D1_ELLIPSE::default();
    shape.point.X = x;
    shape.point.Y = y;
    shape.radiusX = radius;
    shape.radiusY = radius;
    unsafe {
        dc.surface.target.FillEllipse(&shape, dc.brush(c));
    }
}
pub fn draw_switch(dc: &Canvas, x: i32, y: i32, on: bool) {
    let c = if on { GREEN } else { BORDER };
    rounded(
        dc,
        RECT {
            left: x,
            top: y,
            right: x + 46,
            bottom: y + 24,
        },
        c,
        if on { GREEN } else { MUTED },
        24,
    );
    circle(
        dc,
        (x + if on { 34 } else { 12 }) as f32,
        (y + 12) as f32,
        9.,
        if on { BACKGROUND } else { TEXT },
    );
}
pub fn tab_icon(dc: &Canvas, journal: bool, c: u32, base: u32) {
    let line = |x, y, u, v| {
        let mut a = D2D1_ELLIPSE::default().point;
        a.X = x;
        a.Y = y;
        let mut b = a;
        b.X = u;
        b.Y = v;
        unsafe {
            dc.surface.target.DrawLine(a, b, dc.brush(c), 1.6, None);
        }
    };
    if journal {
        frame(
            dc,
            &RECT {
                left: 15,
                top: 17,
                right: 32,
                bottom: 34,
            },
            c,
        );
        line(20., 17., 20., 34.);
        line(23., 22., 29., 22.);
        line(23., 26., 29., 26.);
    } else {
        circle(dc, 23., 25., 8., c);
        circle(dc, 23., 25., 6.5, base);
        for d in [-1., 1.] {
            line(23. + 4. * d, 25., 23. + 11. * d, 25.);
            line(23., 25. + 4. * d, 23., 25. + 11. * d);
        }
    }
}
pub fn user_icon(dc: &Canvas, x: f32, y: f32, c: u32, base: u32) {
    circle(dc, x, y - 5., 4.5, c);
    circle(dc, x, y - 5., 3., base);
    circle(dc, x, y + 9., 8., c);
    circle(dc, x, y + 9., 6.5, base);
    fill(
        dc,
        &RECT {
            left: x as i32 - 9,
            top: y as i32 + 9,
            right: x as i32 + 9,
            bottom: y as i32 + 17,
        },
        base,
    );
}
pub fn dropdown_chevron(dc: &Canvas, r: RECT, c: u32) {
    let mut center = D2D1_ELLIPSE::default().point;
    center.X = r.right as f32 - 16.;
    center.Y = (r.top + r.bottom) as f32 / 2. + 2.;
    for dx in [-4.5, 4.5] {
        let mut tip = center;
        tip.X += dx;
        tip.Y -= 4.5;
        let mut join = center;
        join.X -= dx.signum() * 0.45;
        join.Y += 0.45;
        unsafe {
            dc.surface
                .target
                .DrawLine(tip, join, dc.brush(c), 1.6, None);
        }
    }
}

pub fn download_icon(dc: &Canvas, c: u32, base: u32, busy: bool) {
    circle(dc, 19., 18., 10.5, c);
    circle(dc, 19., 18., 8.9, base);
    if busy {
        for x in [15., 19., 23.] {
            circle(dc, x, 18., 1.1, c);
        }
        return;
    }
    for (x, y, x2, y2) in [
        (19., 12.5, 19., 22.),
        (14.5, 18., 19.5, 23.),
        (18.5, 23., 23.5, 18.),
    ] {
        let mut p = D2D1_ELLIPSE::default().point;
        p.X = x;
        p.Y = y;
        let mut q = p;
        q.X = x2;
        q.Y = y2;
        unsafe {
            dc.surface.target.DrawLine(p, q, dc.brush(c), 1.7, None);
        }
    }
}
pub fn gear(dc: &Canvas, x: f32, y: f32, c: u32, base: u32) {
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::FRAC_PI_4;
        let mut p = D2D1_ELLIPSE::default().point;
        p.X = x + 7. * a.cos();
        p.Y = y + 7. * a.sin();
        let mut q = p;
        q.X = x + 10. * a.cos();
        q.Y = y + 10. * a.sin();
        unsafe {
            dc.surface.target.DrawLine(p, q, dc.brush(c), 4., None);
        }
    }
    circle(dc, x, y, 8.5, c);
    circle(dc, x, y, 6.6, base);
    circle(dc, x, y, 4., c);
    circle(dc, x, y, 2.4, base);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layout_roundtrip() {
        for dpi in [96, 120, 144, 168, 192] {
            set_dpi(dpi);
            assert_eq!(px(96), dpi as i32);
            for edge in -40..=1920 {
                assert_eq!(dip(px(edge)), edge);
            }
        }
        set_dpi(96);
    }
}
