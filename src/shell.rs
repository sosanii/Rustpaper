unsafe fn find(parent: HWND, after: HWND, class: &str) -> HWND {
    FindWindowExW(parent, after, wide(class).as_ptr(), null_mut())
}
unsafe fn desktop() -> Result<(HWND, HWND)> {
    let prog = find(null_mut(), null_mut(), "Progman");
    if prog.is_null() {
        return Err("Проводник Windows не найден".into());
    }
    SendMessageTimeoutW(prog, 0x052c, 13, 1, SMTO_ABORTIFHUNG, 1000, null_mut());
    let raised = GetWindowLongW(prog, GWL_EXSTYLE) as u32 & WS_EX_NOREDIRECTIONBITMAP != 0;
    let mut top = GetTopWindow(null_mut());
    while !top.is_null() {
        let icons = find(top, null_mut(), "SHELLDLL_DefView");
        if !icons.is_null() {
            if raised && top == prog {
                return Ok((prog, icons));
            }
            let worker = find(null_mut(), top, "WorkerW");
            if !worker.is_null() {
                return Ok((worker, null_mut()));
            }
        }
        top = GetWindow(top, GW_HWNDNEXT);
    }
    Err("Не найден слой рабочего стола. Используйте --preview.".into())
}
const TRAY: u32 = WM_APP + 9;
struct Icon(NOTIFYICONDATAW);
impl Drop for Icon {
    fn drop(&mut self) {
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &self.0);
        }
    }
}
unsafe fn add_icon(hwnd: HWND) -> Result<Icon> {
    let mut n = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as _,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
        uCallbackMessage: TRAY,
        hIcon: LoadIconW(null_mut(), IDI_APPLICATION),
        ..zeroed()
    };
    let tip = wide("Rustpaper");
    n.szTip[..tip.len()].copy_from_slice(&tip);
    if Shell_NotifyIconW(NIM_ADD, &n) == 0 {
        return Err("Не удалось создать значок в трее".into());
    }
    Ok(Icon(n))
}
#[derive(Default)]
struct Options {
    paused: bool,
    sound: bool,
    weather: bool,
    auto: bool,
    fps: u32,
}
unsafe fn menu(hwnd: HWND, opt: &mut Options, s: &mut scene::Scene) -> bool {
    let popup = CreatePopupMenu();
    for (id, label, checked) in [
        (8, "Открыть библиотеку", false),
        (9, "Следующие обои", false),
        (1, "Пауза", opt.paused),
        (2, "Звук сцены", opt.sound),
        (3, "Часы", s.clock),
        (4, "24-часовой формат", s.military),
        (5, "Погода и частицы", opt.weather),
        (6, "Пауза в полноэкранном режиме", opt.auto),
        (15, "15 FPS", opt.fps == 15),
        (30, "30 FPS", opt.fps == 30),
        (60, "60 FPS", opt.fps == 60),
        (7, "Закрыть Rustpaper", false),
    ] {
        if id == 15 || id == 7 {
            AppendMenuW(popup, MF_SEPARATOR, 0, null_mut());
        }
        AppendMenuW(
            popup,
            if checked { MF_CHECKED } else { MF_STRING },
            id,
            wide(label).as_ptr(),
        );
    }
    let mut pos = zeroed();
    GetCursorPos(&mut pos);
    SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(
        popup,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        pos.x,
        pos.y,
        0,
        hwnd,
        null_mut(),
    );
    DestroyMenu(popup);
    PostMessageW(hwnd, WM_NULL, 0, 0);
    match cmd {
        8 => {
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).spawn();
            }
        }
        9 => {
            PostMessageW(hwnd, TRAY + 3, 0, 0);
        }
        1 => opt.paused ^= true,
        2 => opt.sound ^= true,
        3 => s.clock ^= true,
        4 => s.military ^= true,
        5 => opt.weather ^= true,
        6 => opt.auto ^= true,
        7 => return true,
        15 | 30 | 60 => opt.fps = cmd as _,
        _ => (),
    }
    false
}
unsafe fn foreground_bounds() -> Option<RECT> {
    let win = GetForegroundWindow();
    if win.is_null() || win == GetShellWindow() || IsIconic(win) != 0 {
        return None;
    }
    let mut class = [0u16; 128];
    let n = GetClassNameW(win, class.as_mut_ptr(), 128);
    if matches!(
        String::from_utf16_lossy(&class[..n as usize]).as_str(),
        "Progman" | "WorkerW" | "WallpaperRustTemple"
    ) {
        return None;
    }
    let mut r = zeroed();
    (GetWindowRect(win, &mut r) != 0).then_some(r)
}

fn update_views(
    output: &mut Vec<[i32; 4]>,
    display: RECT,
    mirrors: &[RECT],
    foreground: Option<RECT>,
) -> bool {
    let covered = |screen: &RECT| foreground.is_some_and(|r| {
        r.left <= screen.left && r.top <= screen.top
            && r.right >= screen.right && r.bottom >= screen.bottom
    });
    output.clear();
    // An empty viewport list normally draws a single or stretched wallpaper.
    if mirrors.is_empty() {
        return covered(&display);
    }
    for r in mirrors {
        if !covered(r) {
            output.push([
                r.left - display.left,
                display.bottom - r.bottom,
                r.right - r.left,
                r.bottom - r.top,
            ]);
        }
    }
    output.is_empty()
}

#[test]
fn fullscreen_only_skips_covered_monitors() {
    let left = RECT { left: -1920, top: 0, right: 0, bottom: 1080 };
    let main = RECT { left: 0, top: 0, right: 2560, bottom: 1440 };
    let desktop = RECT { left: left.left, ..main };
    let monitors = [main, left];
    let mut out = vec![];
    assert!(!update_views(&mut out, desktop, &monitors, Some(main)));
    assert_eq!(out, [[0, 360, 1920, 1080]]);
    assert!(!update_views(&mut out, desktop, &monitors, Some(left)));
    assert_eq!(out, [[1920, 0, 2560, 1440]]);
    assert!(update_views(&mut out, desktop, &monitors, Some(desktop)));
    assert!(!update_views(&mut out, desktop, &monitors, None));
    assert_eq!(out.len(), 2);
    assert!(!update_views(&mut out, desktop, &[], Some(main)));
    assert!(out.is_empty());
    assert!(update_views(&mut out, main, &[], Some(main)));
}
struct Audio(bool);
impl Drop for Audio {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                PlaySoundW(null_mut(), null_mut(), 0);
            }
        }
    }
}

fn signal(id: u32) -> bool {
    unsafe {
        let other = FindWindowW(
            wide("WallpaperRustTemple").as_ptr(),
            wide("Rustpaper Player").as_ptr(),
        );
        !other.is_null() && PostMessageW(other, TRAY + id, 0, 0) != 0
    }
}
fn active() -> Result<Library> {
    Ok(serde_json::from_slice(&std::fs::read(
        root().join("active.json"),
    )?)?)
}
fn options(lib: &Library, it: &Item) -> Options {
    Options {
        fps: lib.fps.clamp(1, 120),
        weather: it.style.weather,
        sound: it.style.sound && (it.kind == "temple" || !it.audio_key.is_empty()),
        auto: lib.auto,
        paused: false,
    }
}
unsafe fn on_battery() -> bool {
    use windows_sys::Win32::System::Power::*;
    let mut status = zeroed();
    GetSystemPowerStatus(&mut status) != 0 && status.ACLineStatus == 0
}
fn adjust_volume(bytes: &mut [u8], volume: u32) {
    if bytes.get(20..22) != Some(&[1, 0]) || bytes.get(34..36) != Some(&[16, 0]) {
        return;
    }
    let mut i = 12;
    while i + 8 <= bytes.len() {
        let n = u32::from_le_bytes(bytes[i + 4..i + 8].try_into().unwrap()) as usize;
        if i + 8 + n > bytes.len() {
            return;
        }
        if &bytes[i..i + 4] == b"data" {
            for word in bytes[i + 8..i + 8 + n].chunks_exact_mut(2) {
                let sample = i16::from_le_bytes([word[0], word[1]]) as i32;
                word.copy_from_slice(
                    &((sample * volume.min(100) as i32 / 100) as i16).to_le_bytes(),
                );
            }
            return;
        }
        i += 8 + n + n % 2;
    }
}
unsafe extern "system" fn collect_display(
    _: HMONITOR,
    _: HDC,
    bounds: *mut RECT,
    data: LPARAM,
) -> i32 {
    (*(data as *mut Vec<RECT>)).push(*bounds);
    1
}
fn displays() -> Vec<RECT> {
    unsafe {
        let mut screens: Vec<RECT> = Vec::new();
        EnumDisplayMonitors(
            null_mut(),
            null_mut(),
            Some(collect_display),
            &mut screens as *mut _ as _,
        );
        screens.sort_by_key(|r| (r.left != 0 || r.top != 0, r.left, r.top));
        screens
    }
}
fn screen(index: usize) -> RECT {
    unsafe {
        if index == 99 || index==98 {
            let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let top = GetSystemMetrics(SM_YVIRTUALSCREEN);
            return RECT {
                left,
                top,
                right: left + GetSystemMetrics(SM_CXVIRTUALSCREEN),
                bottom: top + GetSystemMetrics(SM_CYVIRTUALSCREEN),
            };
        }
        displays().get(index).copied().unwrap_or(RECT {
            left: 0,
            top: 0,
            right: GetSystemMetrics(SM_CXSCREEN),
            bottom: GetSystemMetrics(SM_CYSCREEN),
        })
    }
}
unsafe fn foreground_rule(lib: &Library) -> u8 {
    use windows_sys::Win32::System::Threading::*;
    if lib.rules.is_empty() {
        return 0;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if handle.is_null() {
        return 0;
    }
    let mut buf = [0u16; 2048];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
    CloseHandle(handle);
    if ok == 0 {
        return 0;
    }
    let path = String::from_utf16_lossy(&buf[..len as usize]);
    lib.rules
        .iter()
        .find(|r| {
            r.0.eq_ignore_ascii_case(path.rsplit('\\').next().unwrap_or(""))
        })
        .map_or(0, |r| r.1)
}
fn refresh_preview() -> bool {
    unsafe {
        let other = FindWindowW(
            wide("WallpaperRustTemple").as_ptr(),
            wide("Rustpaper Preview").as_ptr(),
        );
        if other.is_null() {
            return false;
        }
        PostMessageW(other, TRAY + 2, 0, 0);
        ShowWindow(other, SW_RESTORE);
        SetForegroundWindow(other);
        true
    }
}

struct FrameTimer(HANDLE);
impl FrameTimer{
 unsafe fn new()->Self{
 use windows_sys::Win32::System::Threading::*;
 Self(CreateWaitableTimerExW(null_mut(),null_mut(),CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,TIMER_ALL_ACCESS))
 }
 unsafe fn wait(&self,deadline:Instant){
 let left=deadline.saturating_duration_since(Instant::now());
 if left.is_zero(){return}
 let ticks=-((left.as_nanos()/100).max(1) as i64);
 let ms=left.as_millis() as u32+1;
 if !self.0.is_null() && windows_sys::Win32::System::Threading::SetWaitableTimer(self.0,&ticks,0,None,null_mut(),0)!=0{
 MsgWaitForMultipleObjectsEx(1,&self.0,ms+5,QS_ALLINPUT,MWMO_INPUTAVAILABLE);
 }else{MsgWaitForMultipleObjectsEx(0,null_mut(),ms,QS_ALLINPUT,MWMO_INPUTAVAILABLE);}
 }
}
impl Drop for FrameTimer{fn drop(&mut self){unsafe{if !self.0.is_null(){CloseHandle(self.0);}}}}
