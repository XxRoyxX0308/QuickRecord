//! Lists everything that can be recorded: screens, apps, cameras and microphones.

use crate::system::text;
use eframe::egui::{Rect, pos2};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, PROPERTYKEY, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_FileDescription;
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, PWSTR, Result};

/// Something that Windows can take live pictures of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Screen(isize),
    Window(isize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub handle: isize,
    /// Stays the same after a restart, unlike the handle.
    pub id: String,
    pub name: String,
    /// Where it stands on the desk, in pixels.
    pub place: Rect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub handle: isize,
    pub app: String,
    pub title: String,
    /// Minimized windows have no picture.
    pub minimized: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sources {
    pub screens: Vec<Screen>,
    pub windows: Vec<Window>,
    pub cameras: Vec<Device>,
    pub microphones: Vec<Device>,
}

impl Sources {
    /// Needs `system::start` before.
    pub fn list() -> Sources {
        Sources {
            screens: screens(),
            windows: windows(),
            cameras: cameras().unwrap_or_default(),
            microphones: microphones().unwrap_or_default(),
        }
    }
}

pub fn screens() -> Vec<Screen> {
    unsafe extern "system" fn add(screen: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        let list = unsafe { &mut *(list.0 as *mut Vec<HMONITOR>) };
        list.push(screen);
        true.into()
    }
    let mut handles: Vec<HMONITOR> = Vec::new();
    let list = LPARAM(&raw mut handles as isize);
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(add), list) };
    let mut screens: Vec<Screen> = handles.into_iter().filter_map(screen).collect();
    screens.sort_by_key(|screen| (number(&screen.id), screen.id.clone()));
    for (i, screen) in screens.iter_mut().enumerate() {
        screen.name = format!("Screen {}", i + 1);
    }
    screens
}

fn screen(handle: HMONITOR) -> Option<Screen> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    unsafe { GetMonitorInfoW(handle, (&raw mut info).cast()) }
        .ok()
        .ok()?;
    let RECT {
        left,
        top,
        right,
        bottom,
    } = info.monitorInfo.rcMonitor;
    let place = Rect::from_min_max(
        pos2(left as f32, top as f32),
        pos2(right as f32, bottom as f32),
    );
    Some(Screen {
        handle: handle.0 as isize,
        id: until_zero(&info.szDevice),
        name: String::new(),
        place,
    })
}

/// 2 for "\\.\DISPLAY2"
fn number(id: &str) -> u32 {
    let digits = id.trim_start_matches(|c: char| !c.is_ascii_digit());
    digits.parse().unwrap_or(u32::MAX)
}

fn until_zero(text: &[u16]) -> String {
    let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end])
}

/// The windows that also have a button in the taskbar, the last used one first.
pub fn windows() -> Vec<Window> {
    unsafe extern "system" fn add(window: HWND, list: LPARAM) -> BOOL {
        let list = unsafe { &mut *(list.0 as *mut Vec<Window>) };
        list.extend(self::window(window));
        true.into()
    }
    let mut windows: Vec<Window> = Vec::new();
    let list = LPARAM(&raw mut windows as isize);
    let _ = unsafe { EnumWindows(Some(add), list) };
    windows
}

fn window(handle: HWND) -> Option<Window> {
    unsafe {
        if !IsWindowVisible(handle).as_bool() {
            return None;
        }
        let style = WINDOW_EX_STYLE(GetWindowLongPtrW(handle, GWL_EXSTYLE) as u32);
        let has_owner = GetWindow(handle, GW_OWNER).is_ok_and(|owner| !owner.is_invalid());
        let is_extra = style.contains(WS_EX_TOOLWINDOW) || has_owner;
        if is_extra && !style.contains(WS_EX_APPWINDOW) {
            return None;
        }
        // Apps from the store that are closed, and windows on another desktop.
        let mut cloaked = 0u32;
        let size = size_of::<u32>() as u32;
        let _ = DwmGetWindowAttribute(handle, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size);
        if cloaked != 0 {
            return None;
        }
        let mut process = 0;
        GetWindowThreadProcessId(handle, Some(&mut process));
        if process == GetCurrentProcessId() {
            return None;
        }
        let mut class = [0; 64];
        GetClassNameW(handle, &mut class);
        // The desktop itself.
        if until_zero(&class) == "Progman" {
            return None;
        }
        let mut title = [0; 300];
        GetWindowTextW(handle, &mut title);
        let title = until_zero(&title);
        if title.trim().is_empty() {
            return None;
        }
        Some(Window {
            handle: handle.0 as isize,
            app: app_name(process).unwrap_or_else(|| title.clone()),
            title,
            minimized: IsIconic(handle).as_bool(),
        })
    }
}

/// "Google Chrome" instead of "chrome.exe".
fn app_name(process: u32) -> Option<String> {
    let mut path = [0; 1024];
    let mut length = path.len() as u32;
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let path_text = PWSTR(path.as_mut_ptr());
        let found = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, path_text, &mut length);
        let _ = CloseHandle(process);
        found.ok()?;
    }
    let path = String::from_utf16_lossy(&path[..length as usize]);
    // Hosts the windows of all apps from the store, so its name says nothing.
    if path.ends_with("ApplicationFrameHost.exe") {
        return None;
    }
    let described = unsafe {
        SHGetPropertyStoreFromParsingName(&HSTRING::from(&path), None, GPS_DEFAULT)
            .and_then(|properties| property(&properties, &PKEY_FileDescription))
            .ok()
    };
    let file = std::path::Path::new(&path).file_stem()?;
    let described = described.filter(|name| !name.trim().is_empty());
    Some(described.unwrap_or_else(|| file.to_string_lossy().into_owned()))
}

fn property(properties: &IPropertyStore, key: &PROPERTYKEY) -> Result<String> {
    unsafe {
        let value = properties.GetValue(key)?;
        PropVariantToStringAlloc(&value).map(text)
    }
}

/// Whether the window of an app has not been closed yet.
pub fn is_open(target: Target) -> bool {
    match target {
        Target::Screen(_) => true,
        Target::Window(window) => unsafe { IsWindow(Some(HWND(window as _))) }.as_bool(),
    }
}

/// Makes a minimized window visible again, so that there is something to record.
pub fn show_window(window: &Window) {
    let _ = unsafe { ShowWindowAsync(HWND(window.handle as _), SW_SHOWNOACTIVATE) };
}

/// The same for the window of this thread. The app in front stays in front, which would not be
/// so with the usual way, and games do not like to lose their place.
pub fn show_own_window() {
    unsafe extern "system" fn show(window: HWND, _: LPARAM) -> BOOL {
        if unsafe { IsIconic(window) }.as_bool() {
            let _ = unsafe { ShowWindowAsync(window, SW_SHOWNOACTIVATE) };
        }
        true.into()
    }
    let _ = unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(show), LPARAM(0)) };
}

pub fn microphones() -> Result<Vec<Device>> {
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let list = devices.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        let device = |i| {
            let device = list.Item(i)?;
            let properties = device.OpenPropertyStore(STGM_READ)?;
            Ok(Device {
                id: text(device.GetId()?),
                name: property(&properties, &PKEY_Device_FriendlyName)?,
            })
        };
        (0..list.GetCount()?).map(device).collect()
    }
}

pub fn cameras() -> Result<Vec<Device>> {
    let mut list = std::ptr::null_mut();
    let mut count = 0;
    unsafe {
        let wanted = attributes(1)?;
        wanted.SetGUID(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        )?;
        MFEnumDeviceSources(&wanted, &mut list, &mut count)?;
        if list.is_null() {
            return Ok(Vec::new());
        }
        let cameras = (0..count as usize)
            .filter_map(|i| std::ptr::read(list.add(i)))
            .map(|camera| {
                let get = |key| -> Result<String> {
                    let (mut value, mut length) = (PWSTR::null(), 0);
                    camera.GetAllocatedString(key, &mut value, &mut length)?;
                    Ok(text(value))
                };
                Ok(Device {
                    id: get(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK)?,
                    name: get(&MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME)?,
                })
            })
            .collect();
        CoTaskMemFree(Some(list.cast()));
        cameras
    }
}

/// An empty list of settings, as Media Foundation wants them.
pub fn attributes(room: u32) -> Result<IMFAttributes> {
    let mut attributes = None;
    unsafe { MFCreateAttributes(&mut attributes, room)? };
    Ok(attributes.expect("creating it worked"))
}
