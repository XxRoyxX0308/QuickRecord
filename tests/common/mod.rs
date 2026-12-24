//! Windows with known contents, and a look into the movies made from them.
#![allow(dead_code)]

use quickrecord::camera::Reader;
use quickrecord::gpu::Image;
use quickrecord::sound::RATE;
use quickrecord::sources::Target;
use quickrecord::system;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, Ordering::SeqCst};
use std::sync::mpsc::channel;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

pub const RED: [u8; 3] = [220, 40, 40];
pub const GREEN: [u8; 3] = [30, 160, 60];
pub const BLUE: [u8; 3] = [40, 60, 210];
pub const WHITE: [u8; 3] = [255, 255, 255];
pub const BLACK: [u8; 3] = [0, 0, 0];

/// An empty folder for one test. The place is always the same, so old files do not pile up.
pub fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join("quickrecord-test")
        .join(env!("CARGO_CRATE_NAME"))
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A window without a frame that shows four colors: upper left, upper right, lower left and
/// lower right. It stays behind all other windows.
pub struct TestWindow(isize);

/// The colors of the window, packed into its user data as an index into this list.
const LOOKS: [[[u8; 3]; 4]; 3] = [[RED, GREEN, BLUE, WHITE], [BLACK; 4], [WHITE; 4]];

impl TestWindow {
    pub fn open(width: i32, height: i32) -> TestWindow {
        let (tx, rx) = channel();
        std::thread::spawn(move || unsafe {
            static CLASS: AtomicIsize = AtomicIsize::new(0);
            if CLASS.swap(1, SeqCst) == 0 {
                let class = WNDCLASSW {
                    lpfnWndProc: Some(on_message),
                    lpszClassName: w!("QuickRecordTest"),
                    ..Default::default()
                };
                RegisterClassW(&class);
            }
            let window = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("QuickRecordTest"),
                w!("Test window"),
                WS_POPUP,
                40,
                40,
                width,
                height,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            SetWindowPos(window, Some(HWND_BOTTOM), 0, 0, 0, 0, flags).unwrap();
            let _ = UpdateWindow(window);
            tx.send(window.0 as isize).unwrap();
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                DispatchMessageW(&message);
            }
        });
        TestWindow(rx.recv().unwrap())
    }

    pub fn handle(&self) -> HWND {
        HWND(self.0 as _)
    }

    pub fn target(&self) -> Target {
        Target::Window(self.0)
    }

    /// 0 for four colors, 1 for black and 2 for white.
    pub fn look(&self, index: isize) {
        unsafe {
            SetWindowLongPtrW(self.handle(), GWLP_USERDATA, index);
            let _ = RedrawWindow(
                Some(self.handle()),
                None,
                None,
                RDW_INVALIDATE | RDW_UPDATENOW,
            );
        }
    }

    pub fn resize(&self, width: i32, height: i32) {
        let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
        unsafe { SetWindowPos(self.handle(), None, 0, 0, width, height, flags).unwrap() };
    }

    pub fn close(&self) {
        let _ = unsafe { SendMessageW(self.handle(), WM_CLOSE, None, None) };
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        self.close();
    }
}

extern "system" fn on_message(window: HWND, message: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let context = BeginPaint(window, &mut paint);
                let mut area = RECT::default();
                let _ = GetClientRect(window, &mut area);
                let (x, y) = (area.right / 2, area.bottom / 2);
                let look = LOOKS[GetWindowLongPtrW(window, GWLP_USERDATA) as usize];
                let parts = [
                    (0, 0, x, y),
                    (x, 0, area.right, y),
                    (0, y, x, area.bottom),
                    (x, y, area.right, area.bottom),
                ];
                for ((left, top, right, bottom), [r, g, b]) in parts.into_iter().zip(look) {
                    let color = COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16);
                    let brush = CreateSolidBrush(color);
                    let part = RECT {
                        left,
                        top,
                        right,
                        bottom,
                    };
                    FillRect(context, &part, brush);
                    let _ = DeleteObject(brush.into());
                }
                let _ = EndPaint(window, &paint);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(window, message, a, b),
        }
    }
}

/// All pictures of a movie with their times in seconds.
pub fn pictures(file: &Path, mut look: impl FnMut(f64, &Image)) -> usize {
    system::start();
    let mut reader = Reader::of_file(file).unwrap();
    let mut count = 0;
    while let Some((time, image)) = reader.next().unwrap() {
        look(time as f64 / 1e7, &image);
        count += 1;
    }
    count
}

pub fn first_picture(file: &Path) -> Image {
    system::start();
    Reader::of_file(file).unwrap().next().unwrap().unwrap().1
}

/// Red, green and blue at a place from 0 to 1.
pub fn color(image: &Image, x: f32, y: f32) -> [u8; 3] {
    let [width, height] = image.size;
    let column = ((width as f32 * x) as u32).min(width - 1);
    let row = ((height as f32 * y) as u32).min(height - 1);
    let start = (row * width + column) as usize * 4;
    let pixel = &image.pixels[start..start + 3];
    [pixel[2], pixel[1], pixel[0]]
}

#[track_caller]
pub fn assert_color(image: &Image, x: f32, y: f32, expected: [u8; 3]) {
    let found = color(image, x, y);
    let far = found.iter().zip(expected).any(|(a, b)| a.abs_diff(b) > 8);
    assert!(!far, "found {found:?} at {x}, {y} instead of {expected:?}");
}

/// The left side of the sound of a movie.
pub fn sound(file: &Path) -> Vec<f32> {
    system::start();
    const STREAM: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
    let mut samples = Vec::new();
    unsafe {
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(file), None).unwrap();
        let kind = MFCreateMediaType().unwrap();
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).unwrap();
        kind.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM).unwrap();
        reader.SetCurrentMediaType(STREAM, None, &kind).unwrap();
        loop {
            let (mut flags, mut time, mut sample) = (0, 0, None);
            let (flags_out, time_out) = (Some(&raw mut flags), Some(&raw mut time));
            reader
                .ReadSample(STREAM, 0, None, flags_out, time_out, Some(&mut sample))
                .unwrap();
            let Some(sample) = sample else { break };
            if samples.is_empty() {
                samples.resize((time * RATE as i64 / 10_000_000).max(0) as usize, 0.0);
            }
            let buffer = sample.ConvertToContiguousBuffer().unwrap();
            let (mut data, mut length) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut data, None, Some(&mut length)).unwrap();
            let values = std::slice::from_raw_parts(data.cast::<[i16; 2]>(), length as usize / 4);
            samples.extend(values.iter().map(|v| v[0] as f32 / 32768.0));
            buffer.Unlock().unwrap();
        }
    }
    samples
}
