//! Windows Graphics Capture, scoped to one HWND for one continuous focus period.
use super::*;
use winrt::{
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::{E_FAIL, E_POINTER, HWND as Window},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            Dxgi::{IDXGIDevice, IDXGISurface1},
        },
        System::WinRT::{Direct3D11::*, Graphics::Capture::IGraphicsCaptureItemInterop},
    },
    core::{Interface, Result, factory},
};

pub(super) struct Capture {
    pub window: HWND,
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
    size: SizeInt32,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    copy: Option<(ID3D11Texture2D, IDXGISurface1)>,
}
impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

impl Capture {
    pub fn open(window: HWND) -> Result<Self> {
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = unsafe { interop.CreateForWindow(Window(window))? };
        let size = item.Size()?;
        if size.Width <= 0 || size.Height <= 0 {
            return Err(E_FAIL.into());
        }
        let (mut device, mut context) = (None, None);
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                Default::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
        }
        let device = device.ok_or(E_FAIL)?;
        let context = context.ok_or(E_FAIL)?;
        let dxgi: IDXGIDevice = device.cast()?;
        let rt: IDirect3DDevice = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? }.cast()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &rt,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            size,
        )?;
        let session = pool.CreateCaptureSession(&item)?;
        let cap = Self {
            window,
            session,
            pool,
            size,
            device,
            context,
            copy: None,
        };
        let _ = cap.session.SetIsCursorCaptureEnabled(false);
        if windows::borderless() {
            let applied = cap.session.SetIsBorderRequired(false).is_ok()
                && matches!(cap.session.IsBorderRequired(), Ok(false));
            diagnostic(format_args!("borderless_applied={applied}"));
        }
        cap.session.StartCapture()?;
        Ok(cap)
    }
    // A null frame means the compositor hasn't delivered another image yet.
    pub fn next<T>(&mut self, process: impl FnOnce(HDC, RECT) -> T) -> Result<Option<T>> {
        let frame = match self.pool.TryGetNextFrame() {
            Ok(f) => f,
            Err(e) if e.code().is_ok() || e.code() == E_POINTER => return Ok(None),
            Err(e) => return Err(e),
        };
        let result = self.read(&frame, process);
        frame.Close()?;
        result.map(Some)
    }
    fn read<T>(
        &mut self,
        frame: &Direct3D11CaptureFrame,
        process: impl FnOnce(HDC, RECT) -> T,
    ) -> Result<T> {
        let size = frame.ContentSize()?;
        if size != self.size {
            return Err(E_FAIL.into());
        }
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        let texture: ID3D11Texture2D = unsafe { access.GetInterface()? };
        // The DC is on our own texture, never on a desktop or game window.
        // Both the existing OCR crop and contact sheet use this exact frame.
        if self.copy.is_none() {
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            unsafe { texture.GetDesc(&mut desc) };
            desc.Usage = D3D11_USAGE_DEFAULT;
            desc.BindFlags = D3D11_BIND_RENDER_TARGET.0 as u32;
            desc.MiscFlags = D3D11_RESOURCE_MISC_GDI_COMPATIBLE.0 as u32;
            desc.CPUAccessFlags = 0;
            let mut copy = None;
            unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut copy))? };
            let copy = copy.ok_or(E_FAIL)?;
            let surface = copy.cast()?;
            self.copy = Some((copy, surface));
        }
        let (copy, surface) = self.copy.as_ref().ok_or(E_FAIL)?;
        unsafe { self.context.CopyResource(copy, &texture) };
        let dc = unsafe { surface.GetDC(false)? };
        let result = process(
            dc.0,
            RECT {
                right: size.Width,
                bottom: size.Height,
                ..Default::default()
            },
        );
        unsafe { surface.ReleaseDC(None)? };
        Ok(result)
    }
}

// Let pending compositor callbacks drain before tearing down the WinRT
// apartment. Do not stall normal pause/resume or hold the capture open.
pub(super) fn finish_apartment(last_close: Option<Instant>) {
    if let Some(t) = last_close {
        thread::sleep(Duration::from_millis(500).saturating_sub(t.elapsed()));
    }
    unsafe {
        winrt::Win32::System::WinRT::RoUninitialize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires an interactive desktop, creates only a non-activating test window"]
    fn live_window() {
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED).unwrap();
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                windows_sys::core::w!("STATIC"),
                std::ptr::null(),
                WS_POPUP | 4,
                0,
                0,
                800,
                600,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            assert!(!hwnd.is_null());
            SetWindowPos(
                hwnd,
                HWND_BOTTOM,
                0,
                0,
                800,
                600,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let mut sheet = sheet::Sheet::new(Instant::now());
            for style in [4, 6, 4] {
                SetWindowLongW(hwnd, GWL_STYLE, (WS_POPUP | WS_VISIBLE | style) as i32);
                RedrawWindow(
                    hwnd,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    RDW_INVALIDATE | RDW_UPDATENOW | RDW_ERASE,
                );
                let mut cap = Capture::open(hwnd).unwrap();
                for expected in [style, if style == 4 { 6 } else { 4 }] {
                    SetWindowLongW(hwnd, GWL_STYLE, (WS_POPUP | WS_VISIBLE | expected) as i32);
                    RedrawWindow(
                        hwnd,
                        std::ptr::null(),
                        std::ptr::null_mut(),
                        RDW_INVALIDATE | RDW_UPDATENOW | RDW_ERASE,
                    );
                    let canvas = GetDC(hwnd);
                    assert_ne!(
                        PatBlt(
                            canvas,
                            0,
                            0,
                            800,
                            600,
                            if expected == 4 { BLACKNESS } else { WHITENESS }
                        ),
                        0
                    );
                    GdiFlush();
                    ReleaseDC(hwnd, canvas);
                    let mut first = true;
                    let start = Instant::now();
                    loop {
                        let mut msg = MSG::default();
                        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                            DispatchMessageW(&msg);
                        }
                        let valid = cap
                            .next(|dc, r| {
                                let color = GetPixel(dc, 400, 300);
                                if first {
                                    println!("actual {color:#x}");
                                    first = false;
                                }
                                if color != if expected == 4 { 0 } else { 0xffffff } {
                                    return false;
                                }
                                sheet.resume();
                                sheet.sample(dc, r, || true);
                                let mut fallback = Instant::now();
                                assert_eq!(probe(dc, r, &mut fallback).is_some(), expected == 6);
                                println!("WGC {}x{} pixel={color:#x}", r.right, r.bottom);
                                true
                            })
                            .unwrap();
                        if valid == Some(true) {
                            break;
                        }
                        assert!(
                            start.elapsed() < Duration::from_secs(4),
                            "missing frame style {expected}"
                        );
                        thread::sleep(Duration::from_millis(30));
                    }
                }
            }
            assert_eq!(sheet.len_for_test(), 6);
            DestroyWindow(hwnd);
            finish_apartment(Some(Instant::now()));
        }
    }
}
