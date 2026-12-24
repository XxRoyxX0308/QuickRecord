//! Small helpers for talking to Windows.

use std::path::PathBuf;
use std::sync::Once;
use windows::Win32::Media::MediaFoundation::{MF_VERSION, MFSTARTUP_FULL, MFStartup};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::{FOLDERID_Videos, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
use windows::core::{Error, PWSTR};

/// Every thread that uses sound or video of Windows has to call this first.
pub fn start() {
    static MEDIA: Once = Once::new();
    // Fails if the thread is set up already, which is fine.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    // Everything after this returns an error if it does not work.
    MEDIA.call_once(|| drop(unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }));
}

/// Takes over a text that Windows has made.
pub fn text(from: PWSTR) -> String {
    if from.is_null() {
        return String::new();
    }
    unsafe {
        let text = from.to_string().unwrap_or_default();
        CoTaskMemFree(Some(from.0.cast()));
        text
    }
}

/// Makes a sentence, such as "Could not use the camera: another app is using it."
pub fn explain(what: &str, error: &Error) -> String {
    let code = error.code().0 as u32;
    let reason = match code {
        0x8007_0005 => {
            "Windows does not allow it. Look under Settings > Privacy & security".to_owned()
        }
        // Not found, gone, or no longer there.
        0x8007_0490 | 0x8889_0004 | 0xC00D_3EA2 | 0xC00D_36D5 => "it is not connected".to_owned(),
        // Preempted, cannot start, or in use.
        0xC00D_3EA3 | 0xC00D_3704 | 0x8889_000A | 0x8007_0020 => {
            "another app is using it".to_owned()
        }
        0x8007_0070 => "the disk is full".to_owned(),
        0x8007_0003 => "the folder does not exist".to_owned(),
        // Windows has words for it too, but in the language of the computer.
        _ => format!("Windows reports error {code:08X}"),
    };
    format!("{what}: {reason}.")
}

/// Usually "C:\Users\name\Videos".
pub fn videos_folder() -> PathBuf {
    let videos = unsafe { SHGetKnownFolderPath(&FOLDERID_Videos, KF_FLAG_DEFAULT, None) };
    videos.map(|path| text(path).into()).unwrap_or_default()
}

/// The date and time as part of a file name, such as "2026-12-25 03.40.12".
pub fn date_label() -> String {
    let t = unsafe { GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02} {:02}.{:02}.{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::HRESULT;

    #[test]
    fn errors_are_sentences() {
        let full = Error::from_hresult(HRESULT(0x8007_0070_u32 as i32));
        assert_eq!(
            explain("Could not save", &full),
            "Could not save: the disk is full."
        );
        let other = Error::from_hresult(HRESULT(0xC00D_FFFE_u32 as i32));
        assert!(explain("Could not save", &other).contains("C00DFFFE"));
    }

    #[test]
    fn dates_sort_by_name() {
        let label = date_label();
        assert_eq!(label.len(), "2026-12-25 03.40.12".len());
        assert!(label.starts_with("20"), "{label}");
    }
}
