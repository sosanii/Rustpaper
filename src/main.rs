#![windows_subsystem = "windows"]
mod spectrum;
mod startup; mod ui;
use library::*;
mod effects;
mod graph;
mod library;
mod render;
mod scene;
mod scripts;
mod video;
use std::{
    mem::zeroed,
    path::PathBuf,
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    Media::Audio::*,
    System::LibraryLoader::*,
    UI::{Shell::*, WindowsAndMessaging::*},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        TRAY => {
            if matches!(l as u32, WM_LBUTTONUP | WM_RBUTTONUP) {
                PostMessageW(h, TRAY + 1, 0, 0);
            }
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(h, msg, w, l),
    }
}
unsafe fn run() -> Result<()> {
    let flag = |name: &str| std::env::args_os().any(|a| a == name);
    for (name, id) in [
        ("--next", 3),
        ("--previous", 4),
        ("--toggle", 5),
        ("--stop", 6),
        ("--pause", 7),
        ("--resume", 8),
        ("--mute", 9),
    ] {
        if flag(name) {
            signal(id);
            return Ok(());
        }
    }
    let test = flag("--test-desktop");
    let preview = flag("--preview");
    let capture = flag("--capture");
    let playing = flag("--play");
    let login = flag("--login");
    if login && !root().join("active.json").exists() { return Ok(()); }
    let mut lib = if playing && root().join("active.json").exists() {
        active()?
    } else {
        Library::read()?
    };
    if capture || test {
        if let Some(id)=std::env::args().find_map(|s|s.strip_prefix("--workshop-id=").map(String::from)){
            let path=if flag("--webview"){ui::workshop::sources::browser(&id,false)?}else if flag("--cover"){ui::workshop::sources::cover(&id)?}else{ui::workshop::sources::download(&id)?};
            let it=import(&path)?;
            std::fs::write("workshop-report.json",serde_json::to_vec_pretty(&it)?)?;
            lib.current=it.id.clone();lib.items.insert(0,it);
        }
    }
    for path in std::env::args_os()
        .skip(1)
        .filter(|x| !x.to_string_lossy().starts_with("--"))
        .map(PathBuf::from)
    {
        let it = import(&path)?;
        lib.current = it.id.clone();
        lib.items.insert(0, it);
        if !test && !capture && !preview {
            lib.store()?
        }
    }
    if !playing && !preview && !test && !capture {
        return ui::run(lib, flag("--ui-test"));
    }
    if playing && !root().join("active.json").exists() {
        save(&root().join("active.json"), &lib)?
    }
    if playing && signal(2) {
        return Ok(());
    }
    let mut item = lib.selected().ok_or("Сначала импортируйте обои")?.clone();
    // Decode assets while the main thread prepares the desktop and OpenGL.
    let loading = if item.kind == "video" {
        None // Media Foundation uses thread-local COM initialization.
    } else {
        let source = item.clone();
        Some(std::thread::Builder::new().spawn(move || {
            source.load().map_err(|e| e.to_string())
        })?)
    };
    let mut animation = video::Animation::open(&item)?;
    SetProcessDPIAware();
    let instance = GetModuleHandleW(null_mut());
    let cls = wide("WallpaperRustTemple");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(proc),
        lpszClassName: cls.as_ptr(),
        hInstance: instance,
        style: 0,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..zeroed()
    };
    RegisterClassW(&wc);

    let mut display = screen(lib.monitor);
    let (mut width, mut height) = if preview || capture {
        (1280, 720)
    } else {
        (display.right - display.left, display.bottom - display.top)
    };
    let make = |ex, style, parent| {
        CreateWindowExW(
            ex,
            cls.as_ptr(),
            wide(if preview {
                "Rustpaper Preview"
            } else if test {
                "Rustpaper Test"
            } else {
                "Rustpaper Player"
            })
            .as_ptr(),
            style,
            0,
            0,
            width,
            height,
            parent,
            null_mut(),
            instance,
            null_mut(),
        )
    };
    let (parent, icons) = if preview || capture {
        (null_mut(), null_mut())
    } else {
        startup::wait_for_shell(login, || desktop())?
    };
    let hwnd = if preview {
        make(0, WS_OVERLAPPEDWINDOW, parent)
    } else if capture {
        make(WS_EX_TOOLWINDOW, WS_POPUP, parent)
    } else {
        make(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | if icons.is_null() { 0 } else { WS_EX_LAYERED },
            WS_CHILD | WS_CLIPSIBLINGS,
            parent,
        )
    };
    if hwnd.is_null() {
        return Err(format!("line {}: {}", line!(), std::io::Error::last_os_error()).into());
    }
    if !icons.is_null() && SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA) == 0 {
        return Err("Layered window failed".into());
    }
    let (mut renderer, mut scene) = render::Renderer::new(hwnd, &item, || {
        match loading {
            Some(job) => Ok(job.join().map_err(|_| "Ошибка загрузки сцены")??),
            None => item.load(),
        }
    })?;
    renderer.style = item.style.clone();
    if capture {
        let cursor = if flag("--left-edge") {
            [-0.48, -0.43]
        } else if flag("--right-edge") {
            [0.48, 0.43]
        } else {
            [0.; 2]
        };
        renderer.pointer = cursor;
        let time = std::env::args()
            .find_map(|s| s.strip_prefix("--time=")?.parse::<f32>().ok())
            .filter(|x| x.is_finite() && *x >= 0.)
            .unwrap_or(0.);
        let steps = std::env::args()
            .find_map(|s| s.strip_prefix("--steps=")?.parse::<usize>().ok())
            .unwrap_or(1)
            .clamp(1, 1800);
        for i in 1..steps {
            renderer.draw(
                &scene,
                width,
                height,
                time * i as f32 / steps as f32,
                cursor,
                item.style.weather,
                false,
            )?;
        }
        return renderer.draw(
            &scene,
            width,
            height,
            time,
            cursor,
            item.style.weather,
            true,
        );
    }
    let controller = make(WS_EX_TOOLWINDOW, WS_POPUP, null_mut());
    let _tray = startup::wait_for_shell(login, || add_icon(controller))?;
    if preview {
        ShowWindow(hwnd, SW_SHOW);
    } else {
        let mut pt = POINT {
            x: display.left,
            y: display.top,
        };
        ScreenToClient(parent, &mut pt);
        if SetWindowPos(
            hwnd,
            icons,
            pt.x,
            pt.y,
            width,
            height,
            SWP_SHOWWINDOW | SWP_NOACTIVATE,
        ) == 0
        {
            return Err(format!("line {}: {}", line!(), std::io::Error::last_os_error()).into());
        }
    }
    let mut opt = options(&lib, &item);
    let mut views = if preview || lib.monitor != 98 {
        vec![]
    } else {
        displays()
    };
    if test {
        opt.sound = false;
    }
    let mut elapsed = 0.;
    let mut rule = 0;
    let mut rule_time = None;
    let mut next = Instant::now();
    let mut samples = Vec::new();
    let mut audio = Audio(false);
    let mut last = Instant::now();
    let start = last;
    let mut time = 0.;
    let mut m = [0., 0.];
    let timer = FrameTimer::new();
    let mut durations = Vec::new();
    let mut intervals = Vec::new();
    let mut stamp = Instant::now();
    let mut frames = 0;
    let mut switches = 0;
    'outer: loop {
        let now = Instant::now();
        let mut msg = zeroed();
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            if msg.message == WM_QUIT {
                break 'outer;
            }
            if msg.message == TRAY + 1 {
                if menu(controller, &mut opt, &mut scene) {
                    break 'outer;
                }
                if item.kind == "temple"
                    && renderer.dynamic()
                    && (item.style.clock != scene.clock || item.style.military != scene.military)
                {
                    item.style.clock = scene.clock;
                    item.style.military = scene.military;
                    drop(renderer);
                    (renderer, scene) = render::Renderer::new(hwnd, &item, || item.load())?;
                    renderer.style = item.style.clone();
                }
            }
            if msg.message == TRAY + 6 {
                break 'outer;
            }
            if msg.message == TRAY + 5 {
                opt.paused = !opt.paused;
            }
            if msg.message == TRAY + 7 {
                opt.paused = true
            }
            if msg.message == TRAY + 8 {
                opt.paused = false
            }
            if msg.message == TRAY + 9 {
                opt.sound = false
            }
            if (TRAY + 2..=TRAY + 4).contains(&msg.message) {
                let mut candidate = if msg.message == TRAY + 2 {
                    if preview {
                        Library::read()?
                    } else {
                        active()?
                    }
                } else {
                    lib.clone()
                };
                if msg.message != TRAY + 2 {
                    candidate.step(msg.message == TRAY + 4)
                }
                let target = candidate.selected().ok_or("Нет обоев")?.clone();
                let changed = target.id != item.id
                    || target.style.quality != item.style.quality
                    || target.style.original != item.style.original
                    || target.style.scripts != item.style.scripts
                    || target.style.props != item.style.props
                    || (target.kind == "temple"
                        && (target.style.clock != item.style.clock
                            || target.style.military != item.style.military));
                if changed {
                    let loaded = target
                        .load()
                        .and_then(|s| Ok((s, video::Animation::open(&target)?)));
                    let (new_scene, new_animation) = match loaded {
                        Ok(v) => v,
                        Err(e) => {
                            MessageBoxW(
                                controller,
                                wide(&e.to_string()).as_ptr(),
                                wide("Rustpaper").as_ptr(),
                                MB_ICONERROR,
                            );
                            lib.playlist = false;
                            continue;
                        }
                    };
                    switches += 1;
                    drop(renderer);
                    animation = new_animation;
                    (renderer, scene) = render::Renderer::new(hwnd, &target, || Ok(new_scene))?;
                    time = 0.;
                }
                if changed || item.style.volume != target.style.volume {
                    audio = Audio(false);
                    samples = Vec::new();
                }
                item = target;
                if !preview && lib.monitor != candidate.monitor {
                    display = screen(candidate.monitor);
                    let mut pos = POINT {
                        x: display.left,
                        y: display.top,
                    };
                    ScreenToClient(parent, &mut pos);
                    SetWindowPos(
                        hwnd,
                        icons,
                        pos.x,
                        pos.y,
                        display.right - display.left,
                        display.bottom - display.top,
                        SWP_NOACTIVATE,
                    );
                }
                views = if preview || candidate.monitor != 98 {
                    vec![]
                } else {
                    displays()
                };
                lib = candidate;
                opt = options(&lib, &item);
                if test {
                    opt.sound = false
                }
                scene.clock = item.style.clock;
                scene.military = item.style.military;
                renderer.style = item.style.clone();
                elapsed = 0.;
                next = Instant::now();
                rule_time = None;
            }
            if msg.message == WM_KEYDOWN && msg.wParam == 27 {
                break 'outer;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if IsWindow(hwnd) == 0 {
            break;
        }
        let mut r = zeroed();
        GetClientRect(hwnd, &mut r);
        width = r.right;
        height = r.bottom;
        if !preview && rule_time.is_none_or(|stamp: Instant| stamp.elapsed().as_millis() > 400) {
            rule = foreground_rule(&lib);
            rule_time = Some(Instant::now());
        }
        let foreground = if opt.auto && rule == 0 && !preview {
            foreground_bounds()
        } else {
            None
        };
        let paused = opt.paused
            || rule == 1
            || (lib.battery && on_battery())
            || width <= 0
            || height <= 0
            || IsIconic(hwnd) != 0
            || update_views(&mut renderer.views, display, &views, foreground);
        if paused {
            renderer.suspend_audio();
        }
        if scene.audio.is_empty() {
            opt.sound = false;
        }
        if audio.0 != (opt.sound && !paused && rule != 2) {
            audio.0 = if audio.0 {
                PlaySoundW(null_mut(), null_mut(), 0);
                false
            } else {
                if samples.is_empty() {
                    samples = scene::sound(&item.file(), &scene.audio)?;
                    adjust_volume(&mut samples, item.style.volume);
                }
                PlaySoundW(
                    samples.as_ptr().cast(),
                    null_mut(),
                    SND_MEMORY | SND_ASYNC | SND_LOOP | SND_NODEFAULT,
                ) != 0
            };
            if !audio.0 && !paused && rule != 2 {
                opt.sound = false
            }
        }
        if !opt.sound && !audio.0 && !samples.is_empty() {
            samples = Vec::new();
        }
        let delta = last.elapsed().as_secs_f32();
        let dt = last.elapsed().as_secs_f32().min(0.1);
        last = Instant::now();
        if !paused {
            time += dt * item.style.speed.clamp(0.1, 2.);
            if let Some(stream) = &mut animation {
                if let Some(frame) = stream.frame(time)? {
                    renderer.upload(&frame)?
                }
            }
            elapsed += delta;
            if lib.playlist && !preview && elapsed >= lib.interval.max(1) as f32 {
                PostMessageW(controller, TRAY + 3, 0, 0);
                elapsed = 0.;
            }

            if item.style.motion() > 0. {
                let mut pt = zeroed();
                GetCursorPos(&mut pt);
                ScreenToClient(hwnd, &mut pt);
                for (v, target) in m
                    .iter_mut()
                    .zip([pt.x as f32 / width as f32, pt.y as f32 / height as f32])
                {
                    *v += (target.clamp(0., 1.) - 0.5 - *v) * dt * 4.;
                }
                renderer.pointer = [
                    pt.x as f32 / width as f32 - 0.5,
                    pt.y as f32 / height as f32 - 0.5,
                ];
                renderer.down = (preview && GetForegroundWindow() == hwnd
                    || !preview && GetForegroundWindow() == GetShellWindow())
                    && windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(1) < 0;
            } else {
                renderer.down = false;
                renderer.pointer = [0.; 2];
                m = [0.; 2];
            }
            let submit = Instant::now();
            renderer.draw(&scene, width, height, time, m, opt.weather, false)?;
            if test && frames >= 5 {
                durations.push(submit.elapsed().as_secs_f64() * 1000.);
                intervals.push(stamp.elapsed().as_secs_f64() * 1000.);
            }
            stamp = Instant::now();
            frames += 1;
            let idle = !item.style.reactive
                && !renderer.dynamic()
                && animation.is_none()
                && !opt.weather
                && scene.audio.is_empty()
                && item.style.motion() == 0.;
            let period = if idle {
                Duration::from_secs(1)
            } else {
                Duration::from_secs_f64(1. / opt.fps as f64)
            };
            next += period;
            if next < now {
                next = now + period;
            }
        }
        if test && start.elapsed().as_secs() > 3 {
            let mut bounds = zeroed();
            GetWindowRect(hwnd, &mut bounds);
            let stats = |v: &mut Vec<f64>| {
                v.sort_by(f64::total_cmp);
                let q = |a: usize| {
                    v.get(v.len().saturating_sub(1) * a / 100)
                        .copied()
                        .unwrap_or_default()
                };
                format!(
                    "p50={:.2} p95={:.2} p99={:.2} max={:.2}",
                    q(50),
                    q(95),
                    q(99),
                    q(100)
                )
            };
            std::fs::write("desktop-test.log",format!("gpu={} elapsed={:?} frames={frames} switches={switches} kind={} visible={} parent={} raised={} size={width}x{height} pos=({}, {}) paused={paused} quality={} target={} audio_ready={}\nframe interval ms {}\ndraw + swap ms {}",renderer.gpu(),start.elapsed(),item.kind,IsWindowVisible(hwnd),GetParent(hwnd)==parent,!icons.is_null(),bounds.left,bounds.top,item.style.quality,opt.fps,renderer.audio_ready(),stats(&mut intervals),stats(&mut durations)))?;
            break;
        }
        if paused {
            next = Instant::now() + Duration::from_millis(300);
        }
        timer.wait(next);
    }
    drop(renderer);
    DestroyWindow(hwnd);
    DestroyWindow(controller);
    Ok(())
}
include!("shell.rs");
fn main() {
    if let Err(e) = unsafe { run() } {
        if std::env::args_os()
            .any(|a| a == "--capture" || a == "--test-desktop" || a == "--ui-test")
        {
            std::fs::write("error.log", e.to_string()).ok();
        } else {
            unsafe {
                MessageBoxW(
                    null_mut(),
                    wide(&format!("{e}")).as_ptr(),
                    wide("Rustpaper").as_ptr(),
                    MB_ICONERROR,
                );
            }
        }
        std::process::exit(1);
    }
}

