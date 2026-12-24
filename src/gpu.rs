//! Drawing on the graphics card: putting screens and the camera together into one picture.

use eframe::egui::Rect;
use std::sync::Arc;
use windows::Graphics::Capture::Direct3D11CaptureFrame;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGISurface};
use windows::core::{Interface, Result};
use windows_numerics::Matrix3x2;

/// A picture in normal memory. Every pixel is blue, green, red and one byte without meaning.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub size: [u32; 2],
    pub pixels: Vec<u8>,
}

/// A picture on the graphics card. It can be smaller than the texture it is in.
#[derive(Clone)]
pub struct Texture {
    pub texture: ID3D11Texture2D,
    pub size: [u32; 2],
    /// Windows does not draw something newer into the texture as long as this exists.
    pub keep: Option<Direct3D11CaptureFrame>,
}

#[derive(Clone)]
pub enum Picture {
    Texture(Texture),
    Image(Arc<Image>),
}

impl Picture {
    pub fn size(&self) -> [u32; 2] {
        match self {
            Picture::Texture(texture) => texture.size,
            Picture::Image(image) => image.size,
        }
    }
}

/// A picture, where to put it, and how round its corners are.
pub struct Layer {
    pub picture: Picture,
    pub place: Rect,
    pub rounding: f32,
}

#[derive(Clone)]
pub struct Gpu {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    threads: ID3D11Multithread,
    d2d: ID2D1Device,
}

impl Gpu {
    pub fn new() -> Result<Gpu> {
        let (mut device, mut context) = (None, None);
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let device: ID3D11Device = device.expect("creating it worked");
            let context: ID3D11DeviceContext = context.expect("creating it worked");
            let threads: ID3D11Multithread = context.cast()?;
            // The video encoder uses the device from threads of its own.
            let _ = threads.SetMultithreadProtected(true);
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, None)?;
            let d2d = factory.CreateDevice(&device.cast::<IDXGIDevice>()?)?;
            Ok(Gpu {
                device,
                context,
                threads,
                d2d,
            })
        }
    }

    /// Keeps all other threads away from the graphics card until the result is dropped.
    /// Everything that takes more than one step needs this.
    pub fn lock(&self) -> Lock<'_> {
        unsafe { self.threads.Enter() };
        Lock(&self.threads)
    }

    pub fn texture(
        &self,
        [width, height]: [u32; 2],
        usage: D3D11_USAGE,
        bind: D3D11_BIND_FLAG,
        access: D3D11_CPU_ACCESS_FLAG,
    ) -> Result<ID3D11Texture2D> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: usage,
            BindFlags: bind.0 as u32,
            CPUAccessFlags: access.0 as u32,
            MiscFlags: 0,
        };
        let mut texture = None;
        unsafe {
            self.device
                .CreateTexture2D(&desc, None, Some(&mut texture))?
        };
        Ok(texture.expect("creating it worked"))
    }
}

pub struct Lock<'a>(&'a ID3D11Multithread);

impl Drop for Lock<'_> {
    fn drop(&mut self) {
        unsafe { self.0.Leave() };
    }
}

/// Something to draw on.
pub struct Canvas {
    gpu: Gpu,
    size: [u32; 2],
    texture: ID3D11Texture2D,
    d2d: ID2D1DeviceContext,
    /// The last image that was sent to the graphics card, as it is often used again.
    sent: Option<(Arc<Image>, ID2D1Bitmap1)>,
}

impl Canvas {
    pub fn new(gpu: &Gpu, size: [u32; 2]) -> Result<Canvas> {
        let _lock = gpu.lock();
        let bind = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
        let texture = gpu.texture(
            size,
            D3D11_USAGE_DEFAULT,
            bind,
            D3D11_CPU_ACCESS_FLAG::default(),
        )?;
        unsafe {
            let d2d = gpu
                .d2d
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let mut properties = properties(D2D1_ALPHA_MODE_PREMULTIPLIED);
            properties.bitmapOptions = D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
            let surface: IDXGISurface = texture.cast()?;
            let target = d2d.CreateBitmapFromDxgiSurface(&surface, Some(&properties))?;
            d2d.SetTarget(&target);
            Ok(Canvas {
                gpu: gpu.clone(),
                size,
                texture,
                d2d,
                sent: None,
            })
        }
    }

    pub fn texture(&self) -> &ID3D11Texture2D {
        &self.texture
    }

    pub fn size(&self) -> [u32; 2] {
        self.size
    }

    /// Replaces everything with these layers on black, the last one on top.
    pub fn draw(&mut self, layers: &[Layer]) -> Result<()> {
        let gpu = self.gpu.clone();
        let _lock = gpu.lock();
        let bitmaps = layers
            .iter()
            .map(|layer| self.bitmap(&layer.picture))
            .collect::<Result<Vec<_>>>()?;
        unsafe {
            self.d2d.BeginDraw();
            let black = D2D1_COLOR_F {
                a: 1.0,
                ..Default::default()
            };
            self.d2d.Clear(Some(&black));
            for (layer, bitmap) in layers.iter().zip(&bitmaps) {
                self.draw_layer(layer, bitmap);
            }
            self.d2d.EndDraw(None, None)
        }
    }

    fn bitmap(&mut self, picture: &Picture) -> Result<ID2D1Bitmap1> {
        match picture {
            Picture::Texture(Texture { texture, .. }) => unsafe {
                let surface: IDXGISurface = texture.cast()?;
                let properties = properties(D2D1_ALPHA_MODE_PREMULTIPLIED);
                self.d2d
                    .CreateBitmapFromDxgiSurface(&surface, Some(&properties))
            },
            Picture::Image(image) => {
                if let Some((sent, bitmap)) = &self.sent
                    && Arc::ptr_eq(sent, image)
                {
                    return Ok(bitmap.clone());
                }
                let [width, height] = image.size;
                assert_eq!(image.pixels.len(), width as usize * height as usize * 4);
                let bitmap = unsafe {
                    self.d2d.CreateBitmap(
                        D2D_SIZE_U { width, height },
                        Some(image.pixels.as_ptr().cast()),
                        width * 4,
                        &properties(D2D1_ALPHA_MODE_IGNORE),
                    )?
                };
                self.sent = Some((image.clone(), bitmap.clone()));
                Ok(bitmap)
            }
        }
    }

    fn draw_layer(&self, layer: &Layer, bitmap: &ID2D1Bitmap1) {
        let [width, height] = layer.picture.size().map(|side| side as f32);
        let place = layer.place;
        let to = D2D_RECT_F {
            left: place.min.x,
            top: place.min.y,
            right: place.max.x,
            bottom: place.max.y,
        };
        let from = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: width,
            bottom: height,
        };
        let same_size =
            (place.width() - width).abs() < 0.01 && (place.height() - height).abs() < 0.01;
        let mode = if same_size {
            D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR
        } else {
            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC
        };
        unsafe {
            if layer.rounding == 0.0 {
                self.d2d
                    .DrawBitmap(bitmap, Some(&to), 1.0, mode, Some(&from), None);
                return;
            }
            let brush = D2D1_BITMAP_BRUSH_PROPERTIES1 {
                extendModeX: D2D1_EXTEND_MODE_CLAMP,
                extendModeY: D2D1_EXTEND_MODE_CLAMP,
                interpolationMode: mode,
            };
            let transform = D2D1_BRUSH_PROPERTIES {
                opacity: 1.0,
                transform: Matrix3x2 {
                    M11: place.width() / width,
                    M12: 0.0,
                    M21: 0.0,
                    M22: place.height() / height,
                    M31: place.min.x,
                    M32: place.min.y,
                },
            };
            let brush = self
                .d2d
                .CreateBitmapBrush(bitmap, Some(&brush), Some(&transform));
            // An error here also shows up when the drawing ends.
            if let Ok(brush) = brush {
                let shape = D2D1_ROUNDED_RECT {
                    rect: to,
                    radiusX: layer.rounding,
                    radiusY: layer.rounding,
                };
                self.d2d.FillRoundedRectangle(&shape, &brush);
            }
        }
    }

    /// Copies the upper left part back to normal memory.
    pub fn read(&self, size: [u32; 2]) -> Result<Image> {
        let [width, height] = [size[0].min(self.size[0]), size[1].min(self.size[1])];
        let copy = self.gpu.texture(
            [width, height],
            D3D11_USAGE_STAGING,
            D3D11_BIND_FLAG::default(),
            D3D11_CPU_ACCESS_READ,
        )?;
        let part = D3D11_BOX {
            left: 0,
            top: 0,
            front: 0,
            right: width,
            bottom: height,
            back: 1,
        };
        let context = &self.gpu.context;
        let _lock = self.gpu.lock();
        unsafe {
            context.CopySubresourceRegion(&copy, 0, 0, 0, 0, &self.texture, 0, Some(&part));
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            context.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let row = width as usize * 4;
            let mut pixels = Vec::with_capacity(row * height as usize);
            for y in 0..height as usize {
                let start = mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize);
                pixels.extend_from_slice(std::slice::from_raw_parts(start, row));
            }
            context.Unmap(&copy, 0);
            Ok(Image {
                size: [width, height],
                pixels,
            })
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        let _lock = self.gpu.lock();
        self.sent = None;
        unsafe { self.d2d.SetTarget(None) };
    }
}

fn properties(alpha: D2D1_ALPHA_MODE) -> D2D1_BITMAP_PROPERTIES1 {
    D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: alpha,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        ..Default::default()
    }
}
