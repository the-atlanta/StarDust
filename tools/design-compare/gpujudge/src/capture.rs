//! Кадры окна через Windows.Graphics.Capture: текстура остаётся на видеокарте.

use std::time::{Duration, Instant};

use windows::core::{Interface, Result, BOOL};
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11Texture2D, D3D11_BOX};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetClientRect, GetWindowThreadProcessId, IsWindowVisible};

/// Самое большое видимое окно процесса.
pub fn window_of(pid: u32) -> Option<HWND> {
    struct Search {
        pid: u32,
        best: Option<(i32, HWND)>,
    }
    unsafe extern "system" fn each(hwnd: HWND, state: LPARAM) -> BOOL {
        let search = &mut *(state.0 as *mut Search);
        let mut owner = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut owner));
        if owner == search.pid && IsWindowVisible(hwnd).as_bool() {
            let mut rect = RECT::default();
            let _ = GetClientRect(hwnd, &mut rect);
            let area = rect.right * rect.bottom;
            if search.best.is_none_or(|(a, _)| area > a) {
                search.best = Some((area, hwnd));
            }
        }
        true.into()
    }
    let mut search = Search { pid, best: None };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut search as *mut _ as isize));
    }
    search.best.map(|b| b.1)
}

/// Клиентская область внутри захваченного кадра.
pub fn client_box(hwnd: HWND) -> Result<D3D11_BOX> {
    unsafe {
        let mut client = RECT::default();
        GetClientRect(hwnd, &mut client)?;
        let mut origin = POINT::default();
        let _ = ClientToScreen(hwnd, &mut origin);
        let mut frame = RECT::default();
        DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut frame as *mut _ as _, size_of::<RECT>() as u32)?;
        let (x, y) = ((origin.x - frame.left).max(0) as u32, (origin.y - frame.top).max(0) as u32);
        Ok(D3D11_BOX { left: x, top: y, front: 0, right: x + client.right as u32, bottom: y + client.bottom as u32, back: 1 })
    }
}

pub struct Capture {
    pub hwnd: HWND,
    device: IDirect3DDevice,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    item: GraphicsCaptureItem,
    size: SizeInt32,
    last: Option<ID3D11Texture2D>,
}

impl Capture {
    pub fn new(d3d: &ID3D11Device, hwnd: HWND) -> Result<Self> {
        unsafe {
            let dxgi: IDXGIDevice = d3d.cast()?;
            let device: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;
            let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let item: GraphicsCaptureItem = interop.CreateForWindow(hwnd)?;
            let size = item.Size()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size)?;
            let session = pool.CreateCaptureSession(&item)?;
            // Без жёлтой рамки и курсора; на старых системах вызовы просто не сработают.
            let _ = session.SetIsBorderRequired(false);
            let _ = session.SetIsCursorCaptureEnabled(false);
            session.StartCapture()?;
            Ok(Self { hwnd, device, pool, session, item, size, last: None })
        }
    }

    /// Новейший кадр. Окно без изменений новых кадров не шлёт - годится прежний.
    pub fn latest(&mut self) -> Result<ID3D11Texture2D> {
        let size = self.item.Size()?;
        if size != self.size {
            self.size = size;
            self.last = None;
            self.pool.Recreate(&self.device, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size)?;
        }
        // Два цикла композитора: перерисованное приложением успевает дойти.
        std::thread::sleep(Duration::from_millis(34));
        let started = Instant::now();
        loop {
            while let Ok(frame) = self.pool.TryGetNextFrame() {
                let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
                self.last = Some(unsafe { access.GetInterface()? });
            }
            if let Some(texture) = &self.last {
                return Ok(texture.clone());
            }
            if started.elapsed() > Duration::from_secs(3) {
                return Err(windows::core::Error::from(windows::Win32::Foundation::E_FAIL));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
