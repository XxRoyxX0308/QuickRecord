//! Live pictures of a screen or of the window of an app.

use crate::gpu::{Gpu, Texture};
use crate::sources::Target;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::*;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::core::{Interface, Result, factory};

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
/// One picture is being shown, one is being replaced, and one is on its way.
const BUFFERS: i32 = 3;

pub struct Capture {
    target: Target,
    latest: Arc<Mutex<Option<Texture>>>,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
}

impl Capture {
    pub fn open(gpu: &Gpu, target: Target) -> Result<Capture> {
        let windows = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = unsafe {
            match target {
                Target::Screen(screen) => windows.CreateForMonitor(HMONITOR(screen as _))?,
                Target::Window(window) => windows.CreateForWindow(HWND(window as _))?,
            }
        };
        let device = device(gpu)?;
        let size = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device, FORMAT, BUFFERS, size)?;
        let latest = Arc::new(Mutex::new(None));

        let (gpu, keep, room) = (gpu.clone(), latest.clone(), Mutex::new(size));
        let on_frame = move |pool: windows::core::Ref<Direct3D11CaptureFramePool>| {
            let pool = pool.ok()?;
            while let Ok(frame) = pool.TryGetNextFrame() {
                let size = frame.ContentSize()?;
                let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
                let mut room = room.lock().unwrap();
                let texture = Texture {
                    texture: unsafe { access.GetInterface()? },
                    // While a window grows, the picture is still cut off at the old size.
                    size: [size.Width.min(room.Width), size.Height.min(room.Height)]
                        .map(|side| side.max(1) as u32),
                    keep: Some(frame),
                };
                *keep.lock().unwrap() = Some(texture);
                if size != *room && size.Width > 0 && size.Height > 0 {
                    pool.Recreate(&self::device(&gpu)?, FORMAT, BUFFERS, size)?;
                    *room = size;
                }
            }
            Ok(())
        };
        pool.FrameArrived(&TypedEventHandler::new(move |pool, _| on_frame(pool)))?;

        let session = pool.CreateCaptureSession(&item)?;
        // Older versions of Windows cannot do this, which is no reason to stop.
        // `SetIncludeSecondaryWindows` sounds useful for menus, but with it the picture stands
        // still as long as another window covers this one.
        let _ = session.SetIsBorderRequired(false);
        session.StartCapture()?;
        Ok(Capture {
            target,
            latest,
            pool,
            session,
        })
    }

    pub fn target(&self) -> Target {
        self.target
    }

    /// The newest picture, or `None` while there has not been any.
    pub fn latest(&self) -> Option<Texture> {
        self.latest.lock().unwrap().clone()
    }

    /// Waits a moment for the first picture.
    pub fn first(&self, patience: Duration) -> Option<Texture> {
        let start = Instant::now();
        loop {
            let latest = self.latest();
            if latest.is_some() || start.elapsed() > patience {
                return latest;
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

/// The graphics card in the form that this part of Windows wants.
fn device(gpu: &Gpu) -> Result<IDirect3DDevice> {
    unsafe { CreateDirect3D11DeviceFromDXGIDevice(&gpu.device.cast::<IDXGIDevice>()?)?.cast() }
}

/// Asks Windows to leave out the yellow frame around everything that is captured.
pub fn ask_for_no_border() {
    std::thread::spawn(|| {
        let answer =
            GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless);
        let _ = answer.and_then(|answer| answer.join());
    });
}
