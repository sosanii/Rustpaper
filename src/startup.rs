use std::io;
use std::time::{Duration, Instant};
use windows_sys::Win32::System::Registry::*;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn command() -> io::Result<Vec<u16>> {
    let path = std::env::current_exe()?;
    let cmd = wide(&format!(r#""{}" --play --login"#, path.display()));
    if cmd.len() > 260 {
        return Err(io::Error::other("Слишком длинный путь для автозапуска"));
    }
    Ok(cmd)
}

fn setting(key: &str, change: Option<bool>) -> io::Result<bool> {
    let key = wide(key);
    let name = wide("WallpaperRust");
    let cmd = command()?;
    let mut buf = [0u16; 512];
    let mut bytes = 1024;
    unsafe {
        let code = match change {
            Some(true) => RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                cmd.as_ptr().cast(),
                cmd.len() as u32 * 2,
            ),
            Some(false) => RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()),
            None => RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut bytes,
            ),
        };
        match code {
            0 => Ok(change.unwrap_or_else(|| buf[..bytes as usize / 2] == cmd)),
            2 if change != Some(true) => Ok(false),
            e => Err(io::Error::from_raw_os_error(e as i32)),
        }
    }
}

pub fn update(change: Option<bool>) -> io::Result<bool> {
    setting(RUN, change)
}

// Explorer can publish the desktop and notification area at different times.
pub fn wait_for_shell<T>(login: bool, mut attempt: impl FnMut() -> crate::Result<T>) -> crate::Result<T> {
    let start = Instant::now();
    loop {
        let result = attempt();
        if result.is_ok() || !login || start.elapsed() >= Duration::from_secs(30) {
            return result;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

#[test]
fn retry_only_at_login() {
    let mut calls = 0;
    let mut attempt = || {
        calls += 1;
        if calls < 3 { Err("shell unavailable".into()) } else { Ok(calls) }
    };
    assert!(wait_for_shell(false, &mut attempt).is_err());
    assert_eq!(wait_for_shell(true, attempt).unwrap(), 3);
}

#[test]
fn roundtrip() {
    let key = format!(r"Software\WallpaperStartupTest{}", std::process::id());
    assert!(setting(&key, Some(true)).unwrap());
    assert!(setting(&key, None).unwrap());
    assert!(!setting(&key, Some(false)).unwrap());
    assert!(!setting(&key, None).unwrap());
    unsafe {
        RegDeleteKeyW(HKEY_CURRENT_USER, wide(&key).as_ptr());
    }
}
