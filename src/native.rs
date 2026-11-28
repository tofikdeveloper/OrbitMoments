//! Win32 pieces: single instance, message window (hotkeys + tray), toast overlay, shell helpers,
//! autostart, foreground-app detection, monitor/window enumeration.
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR, w};

pub const CLASS: PCWSTR = w!("OrbitMomentsMessageWindow");
const TOAST_CLASS: PCWSTR = w!("OrbitMomentsToast");
pub const WM_TRAY: u32 = WM_APP + 1;
pub const WM_SHOW_REQUEST: u32 = WM_APP + 2;
pub const HOTKEY_SAVE: i32 = 1;
pub const HOTKEY_RECORD: i32 = 2;
pub const HOTKEY_SHOT: i32 = 3;

pub const CMD_OPEN: u32 = 100;
pub const CMD_SAVE: u32 = 101;
pub const CMD_PAUSE: u32 = 102;
pub const CMD_RECORD: u32 = 103;
pub const CMD_QUIT: u32 = 104;
pub const CMD_SHOT: u32 = 105;

#[derive(Debug, Clone)]
pub enum NativeEvent {
    Hotkey(i32),
    TrayOpen,
    Command(u32),
    ShowRequest,
}

type Sink = Box<dyn Fn(NativeEvent) + Send + Sync>;
static SINK: OnceLock<Sink> = OnceLock::new();
static MENU: Mutex<Vec<(u32, String, bool, bool)>> = Mutex::new(Vec::new());
static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();
static TOOLTIP: Mutex<String> = Mutex::new(String::new());

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn hinstance() -> HINSTANCE {
    unsafe { GetModuleHandleW(None).map(|h| h.into()).unwrap_or_default() }
}

/// Returns false when another instance already owns the mutex (and asks it to show itself).
pub fn single_instance(name: &str) -> bool {
    unsafe {
        let handle = CreateMutexW(None, false, &HSTRING::from(format!("Local\\{name}")));
        let exists = GetLastError() == ERROR_ALREADY_EXISTS;
        if handle.is_err() || exists {
            if let Ok(hwnd) = FindWindowW(CLASS, PCWSTR::null()) {
                let _ = PostMessageW(Some(hwnd), WM_SHOW_REQUEST, WPARAM(0), LPARAM(0));
            }
            return false;
        }
        // keep the handle for the life of the process
        std::mem::forget(handle);
        true
    }
}

unsafe extern "system" fn message_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let send = |e: NativeEvent| {
        if let Some(s) = SINK.get() {
            s(e);
        }
    };
    unsafe {
        match msg {
            WM_HOTKEY => {
                send(NativeEvent::Hotkey(wparam.0 as i32));
                LRESULT(0)
            }
            WM_CLOSE => LRESULT(0),
            WM_SHOW_REQUEST => {
                send(NativeEvent::ShowRequest);
                LRESULT(0)
            }
            WM_COMMAND => {
                send(NativeEvent::Command((wparam.0 & 0xffff) as u32));
                LRESULT(0)
            }
            WM_TRAY => {
                let event = (lparam.0 & 0xffff) as u32;
                match event {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => send(NativeEvent::TrayOpen),
                    WM_RBUTTONUP | WM_CONTEXTMENU => {
                        if let Some(cmd) = show_menu(hwnd) {
                            send(NativeEvent::Command(cmd));
                        }
                    }
                    _ => {}
                }
                LRESULT(0)
            }
            _ if Some(&msg) == TASKBAR_CREATED.get() => {
                let tip = TOOLTIP.lock().map(|t| t.clone()).unwrap_or_default();
                tray_add(hwnd, &tip);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

pub fn create_message_window(sink: Sink) -> HWND {
    let _ = SINK.set(sink);
    unsafe {
        let _ = TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        let wc = WNDCLASSW { lpfnWndProc: Some(message_proc), hInstance: hinstance(), lpszClassName: CLASS, ..Default::default() };
        RegisterClassW(&wc);
        CreateWindowExW(WS_EX_TOOLWINDOW, CLASS, w!("Orbit Moments Host"), WS_POPUP, 0, 0, 0, 0, None, None, Some(hinstance()), None).unwrap_or_default()
    }
}

pub fn register_hotkey(hwnd: HWND, id: i32, key: Option<crate::hotkey::Hotkey>) -> bool {
    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), id);
        match key {
            Some(k) => RegisterHotKey(Some(hwnd), id, HOT_KEY_MODIFIERS(k.modifiers | MOD_NOREPEAT.0), k.vk).is_ok(),
            None => true,
        }
    }
}

fn app_icon() -> HICON {
    unsafe {
        LoadImageW(Some(hinstance()), PCWSTR(1 as *const u16), IMAGE_ICON, GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), LR_DEFAULTCOLOR)
            .map(|h| HICON(h.0))
            .or_else(|_| LoadIconW(None, IDI_APPLICATION))
            .unwrap_or_default()
    }
}

fn notify_data(hwnd: HWND, tip: &str) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: app_icon(),
        ..Default::default()
    };
    for (i, c) in tip.encode_utf16().take(nid.szTip.len() - 1).enumerate() {
        nid.szTip[i] = c;
    }
    nid
}

pub fn tray_add(hwnd: HWND, tip: &str) -> bool {
    if let Ok(mut t) = TOOLTIP.lock() {
        *t = tip.to_string();
    }
    unsafe { Shell_NotifyIconW(NIM_ADD, &notify_data(hwnd, tip)).as_bool() }
}

pub fn tray_tooltip(hwnd: HWND, tip: &str) {
    if let Ok(mut t) = TOOLTIP.lock() {
        *t = tip.to_string();
    }
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &notify_data(hwnd, tip));
    }
}

pub fn tray_remove(hwnd: HWND) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &notify_data(hwnd, ""));
    }
}

/// (command id, label, checked, enabled); id 0 = separator.
pub fn set_menu(items: Vec<(u32, String, bool, bool)>) {
    if let Ok(mut m) = MENU.lock() {
        *m = items;
    }
}

pub fn menu_items() -> Vec<(u32, String, bool, bool)> {
    MENU.lock().map(|m| m.clone()).unwrap_or_default()
}

fn show_menu(hwnd: HWND) -> Option<u32> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        for (id, label, checked, enabled) in menu_items() {
            if id == 0 {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                continue;
            }
            let text = wide(&label);
            let mut flags = MF_STRING;
            if checked {
                flags |= MF_CHECKED;
            }
            if !enabled {
                flags |= MF_GRAYED;
            }
            let _ = AppendMenuW(menu, flags, id as usize, PCWSTR(text.as_ptr()));
        }
        let _ = SetMenuDefaultItem(menu, CMD_OPEN, 0);
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, None, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        (cmd.0 != 0).then_some(cmd.0 as u32)
    }
}

// ---------- toast ----------

struct ToastState {
    hwnd: isize,
    title: String,
    body: String,
    accent: u32,
    tick: u32,
}
static TOAST: Mutex<Option<ToastState>> = Mutex::new(None);
const TOAST_TIMER: usize = 7;
const TOAST_TICKS: u32 = 90; // * 30ms

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16)
}

unsafe extern "system" fn toast_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                let (title, body, accent) = TOAST.lock().ok().and_then(|t| t.as_ref().map(|t| (t.title.clone(), t.body.clone(), t.accent))).unwrap_or_default();
                let scale = rc.bottom as f32 / 72.0;
                let s = |v: f32| (v * scale) as i32;
                let bg = CreateSolidBrush(rgb(30, 31, 36));
                FillRect(dc, &rc, bg);
                let _ = DeleteObject(bg.into());
                let edge = CreateSolidBrush(rgb(58, 60, 68));
                let rgn = CreateRoundRectRgn(0, 0, rc.right + 1, rc.bottom + 1, s(18.0), s(18.0));
                let _ = FrameRgn(dc, rgn, edge, 1, 1);
                let _ = DeleteObject(rgn.into());
                let _ = DeleteObject(edge.into());
                let dot = CreateSolidBrush(COLORREF(accent));
                let pen = CreatePen(PS_NULL, 0, COLORREF(0));
                let old_b = SelectObject(dc, dot.into());
                let old_p = SelectObject(dc, pen.into());
                let cy = rc.bottom / 2;
                let _ = RoundRect(dc, s(16.0), cy - s(18.0), s(52.0), cy + s(18.0), s(12.0), s(12.0));
                let white = CreateSolidBrush(rgb(255, 255, 255));
                SelectObject(dc, white.into());
                let _ = Ellipse(dc, s(28.0), cy - s(6.0), s(40.0), cy + s(6.0));
                SelectObject(dc, old_b);
                SelectObject(dc, old_p);
                let _ = DeleteObject(dot.into());
                let _ = DeleteObject(white.into());
                let _ = DeleteObject(pen.into());
                SetBkMode(dc, TRANSPARENT);
                let font = |h: f32, weight: i32| {
                    CreateFontW(-s(h), 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"))
                };
                let f1 = font(15.0, 600);
                let f2 = font(12.5, 400);
                let old_f = SelectObject(dc, f1.into());
                SetTextColor(dc, rgb(245, 246, 248));
                let mut t = wide(&title);
                t.pop();
                let mut r1 = RECT { left: s(66.0), top: cy - s(20.0), right: rc.right - s(14.0), bottom: cy };
                DrawTextW(dc, &mut t, &mut r1, DT_LEFT | DT_SINGLELINE | DT_BOTTOM | DT_END_ELLIPSIS);
                SelectObject(dc, f2.into());
                SetTextColor(dc, rgb(168, 172, 184));
                let mut b = wide(&body);
                b.pop();
                let mut r2 = RECT { left: s(66.0), top: cy + s(1.0), right: rc.right - s(14.0), bottom: cy + s(22.0) };
                DrawTextW(dc, &mut b, &mut r2, DT_LEFT | DT_SINGLELINE | DT_TOP | DT_END_ELLIPSIS);
                SelectObject(dc, old_f);
                let _ = DeleteObject(f1.into());
                let _ = DeleteObject(f2.into());
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_TIMER => {
                let mut hide = false;
                let mut alpha = 0u8;
                if let Ok(mut guard) = TOAST.lock() {
                    if let Some(t) = guard.as_mut() {
                        t.tick += 1;
                        let k = t.tick;
                        alpha = if k < 6 { (k * 245 / 6) as u8 } else if k > TOAST_TICKS - 10 { ((TOAST_TICKS.saturating_sub(k)) * 245 / 10) as u8 } else { 245 };
                        hide = k >= TOAST_TICKS;
                    }
                }
                if hide {
                    let _ = KillTimer(Some(hwnd), TOAST_TIMER);
                    let _ = ShowWindow(hwnd, SW_HIDE);
                } else {
                    let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
                }
                LRESULT(0)
            }
            WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// Small non-activating overlay in the top-right corner of the monitor the user is looking at.
pub fn toast(title: &str, body: &str, accent: (u8, u8, u8)) {
    unsafe {
        let mut guard = match TOAST.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        let hwnd = match guard.as_ref() {
            Some(t) => HWND(t.hwnd as *mut _),
            None => {
                let wc = WNDCLASSW { lpfnWndProc: Some(toast_proc), hInstance: hinstance(), lpszClassName: TOAST_CLASS, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
                RegisterClassW(&wc);
                let Ok(h) = CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                    TOAST_CLASS,
                    w!("Orbit Moments Toast"),
                    WS_POPUP,
                    0, 0, 10, 10,
                    None, None, Some(hinstance()), None,
                ) else {
                    return;
                };
                h
            }
        };
        *guard = Some(ToastState { hwnd: hwnd.0 as isize, title: title.into(), body: body.into(), accent: rgb(accent.0, accent.1, accent.2).0, tick: 0 });
        drop(guard);
        let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(monitor, &mut info);
        let dpi = windows::Win32::UI::HiDpi::GetDpiForWindow(GetForegroundWindow());
        let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        let (w, h) = ((340.0 * scale) as i32, (72.0 * scale) as i32);
        let m = (18.0 * scale) as i32;
        let x = info.rcWork.right - w - m;
        let y = info.rcWork.top + m;
        let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, (18.0 * scale) as i32, (18.0 * scale) as i32);
        let _ = SetWindowRgn(hwnd, Some(rgn), false);
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let _ = InvalidateRect(Some(hwnd), None, true);
        SetTimer(Some(hwnd), TOAST_TIMER, 30, None);
    }
}

/// Notification sounds, synthesised once (no audio files to ship).
#[derive(Clone, Copy)]
pub enum Sound {
    /// Clip saved: a camera-flash charge whine, a pop and a bright sparkle.
    Flash,
    /// Screenshot: a two-blade shutter click.
    Shutter,
    /// Anything else: a soft two-tone chime.
    Chime,
}

const SOUND_RATE: u32 = 44_100;

fn render(sound: Sound) -> Vec<f32> {
    let rate = SOUND_RATE as f32;
    let tau = std::f32::consts::TAU;
    let mut seed = 0x2545_f491u32;
    let mut noise = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32 * 2.0 - 1.0
    };
    let len = |ms: f32| (rate * ms / 1000.0) as usize;
    match sound {
        Sound::Flash => {
            let mut out = vec![0f32; len(520.0)];
            // charge: a rising whine
            let charge = len(110.0);
            let mut phase = 0f32;
            for (i, o) in out.iter_mut().enumerate().take(charge) {
                let x = i as f32 / charge as f32;
                phase += (1700.0 + 3600.0 * x * x) / rate;
                *o += (phase * tau).sin() * 0.10 * x;
            }
            // pop: a burst of softened noise
            let mut lp = 0f32;
            for i in 0..len(260.0) {
                let t = i as f32 / rate;
                lp += (noise() - lp) * 0.35;
                out[charge + i] += lp * 0.85 * (-t / 0.032).exp();
            }
            // sparkle: two high partials ringing out
            for i in 0..out.len() - charge {
                let t = i as f32 / rate;
                let env = (-t / 0.13).exp() * (i as f32 / 120.0).min(1.0);
                out[charge + i] += ((t * 2637.0 * tau).sin() * 0.12 + (t * 3951.0 * tau).sin() * 0.08) * env;
            }
            out
        }
        Sound::Shutter => {
            let mut out = vec![0f32; len(170.0)];
            for start in [0, len(62.0)] {
                let mut lp = 0f32;
                for i in 0..len(40.0) {
                    let t = i as f32 / rate;
                    lp += (noise() - lp) * 0.55;
                    out[start + i] += (lp * 0.9 + (t * 1900.0 * tau).sin() * 0.25) * (-t / 0.007).exp();
                }
            }
            out
        }
        Sound::Chime => {
            let mut out = Vec::new();
            for (freq, ms) in [(880.0f32, 70.0f32), (1320.0, 110.0)] {
                let n = len(ms);
                for i in 0..n {
                    let t = i as f32 / rate;
                    let env = (1.0 - i as f32 / n as f32).powf(1.6) * (i as f32 / 200.0).min(1.0);
                    out.push((t * freq * tau).sin() * env * 0.22);
                }
            }
            out
        }
    }
}

fn wav(samples: &[f32]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut v = Vec::with_capacity(44 + data_len as usize);
    v.extend(b"RIFF");
    v.extend((36 + data_len).to_le_bytes());
    v.extend(b"WAVEfmt ");
    v.extend(16u32.to_le_bytes());
    v.extend(1u16.to_le_bytes());
    v.extend(1u16.to_le_bytes());
    v.extend(SOUND_RATE.to_le_bytes());
    v.extend((SOUND_RATE * 2).to_le_bytes());
    v.extend(2u16.to_le_bytes());
    v.extend(16u16.to_le_bytes());
    v.extend(b"data");
    v.extend(data_len.to_le_bytes());
    for s in samples {
        v.extend(((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    v
}

pub fn play(sound: Sound) {
    static WAVS: OnceLock<[Vec<u8>; 3]> = OnceLock::new();
    let wavs = WAVS.get_or_init(|| [wav(&render(Sound::Flash)), wav(&render(Sound::Shutter)), wav(&render(Sound::Chime))]);
    let data = &wavs[sound as usize];
    unsafe {
        use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
        let _ = PlaySoundW(PCWSTR(data.as_ptr() as *const u16), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}

#[cfg(test)]
fn sound_wav(sound: Sound) -> Vec<u8> {
    wav(&render(sound))
}

// ---------- shell helpers ----------

pub fn recycle(path: &Path) -> bool {
    let mut from: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().collect();
    from.push(0);
    from.push(0);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0 as u16,
        ..Default::default()
    };
    unsafe { SHFileOperationW(&mut op) == 0 && !op.fAnyOperationsAborted.as_bool() }
}

pub fn reveal(path: &Path) {
    let _ = std::process::Command::new("explorer.exe").arg(format!("/select,{}", path.display())).spawn();
}

pub fn open_folder(path: &Path) {
    let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
}

/// Put a file on the clipboard as CF_HDROP (paste into Explorer, Discord, ...).
pub fn copy_file_to_clipboard(hwnd: HWND, path: &Path) -> bool {
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::*;
    let mut wide_path: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().collect();
    wide_path.push(0);
    wide_path.push(0);
    let header = std::mem::size_of::<DROPFILES>();
    let bytes = header + wide_path.len() * 2;
    unsafe {
        let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes) else { return false };
        let ptr = GlobalLock(mem) as *mut u8;
        if ptr.is_null() {
            return false;
        }
        let drop = DROPFILES { pFiles: header as u32, pt: POINT::default(), fNC: false.into(), fWide: true.into() };
        std::ptr::write_unaligned(ptr as *mut DROPFILES, drop);
        std::ptr::copy_nonoverlapping(wide_path.as_ptr() as *const u8, ptr.add(header), wide_path.len() * 2);
        let _ = GlobalUnlock(mem);
        if OpenClipboard(Some(hwnd)).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let ok = SetClipboardData(15 /* CF_HDROP */, Some(HANDLE(mem.0))).is_ok();
        // Preferred DropEffect = copy
        let fmt = RegisterClipboardFormatW(w!("Preferred DropEffect"));
        if let Ok(effect) = GlobalAlloc(GMEM_MOVEABLE, 4) {
            let p = GlobalLock(effect) as *mut u32;
            if !p.is_null() {
                *p = 1;
                let _ = GlobalUnlock(effect);
                let _ = SetClipboardData(fmt, Some(HANDLE(effect.0)));
            }
        }
        let _ = CloseClipboard();
        ok
    }
}

pub fn pick_folder(owner: HWND, start: &Path) -> Option<String> {
    use windows::Win32::System::Com::*;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().ok()?;
        let _ = dialog.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM);
        if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(start.as_os_str()), None) {
            let _ = dialog.SetFolder(&item);
        }
        dialog.Show(Some(owner)).ok()?;
        let item = dialog.GetResult().ok()?;
        let name: PWSTR = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = name.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(name.0 as *const _));
        s
    }
}

// ---------- autostart ----------

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

pub fn run_value_name() -> String {
    std::env::var("ORBIT_MOMENTS_RUN_NAME").unwrap_or_else(|_| "OrbitMoments".into())
}

pub fn autostart_command(exe: &Path) -> String {
    format!("\"{}\" --tray", exe.display())
}

pub fn set_autostart(enabled: bool) -> bool {
    unsafe {
        let mut key = HKEY::default();
        if RegCreateKeyExW(HKEY_CURRENT_USER, RUN_KEY, None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut key, None).is_err() {
            return false;
        }
        let name = HSTRING::from(run_value_name());
        let ok = if enabled {
            let exe = std::env::current_exe().unwrap_or_default();
            let value = wide(&autostart_command(&exe));
            let bytes = std::slice::from_raw_parts(value.as_ptr() as *const u8, value.len() * 2);
            RegSetValueExW(key, &name, None, REG_SZ, Some(bytes)).is_ok()
        } else {
            let r = RegDeleteValueW(key, &name);
            r.is_ok() || r == ERROR_FILE_NOT_FOUND
        };
        let _ = RegCloseKey(key);
        ok
    }
}

pub fn autostart_enabled() -> bool {
    unsafe {
        let mut size = 0u32;
        RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, &HSTRING::from(run_value_name()), RRF_RT_REG_SZ, None, None, Some(&mut size)).is_ok()
    }
}

pub fn system_is_polish() -> bool {
    let lang = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
    lang & 0x3ff == 0x15
}

// ---------- processes & windows ----------

fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        ok.then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

fn file_description(path: &str) -> Option<String> {
    use windows::Win32::Storage::FileSystem::*;
    unsafe {
        let wpath = HSTRING::from(path);
        let size = GetFileVersionInfoSizeW(&wpath, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&wpath, None, size, data.as_mut_ptr() as *mut _).ok()?;
        let mut ptr = std::ptr::null_mut();
        let mut len = 0u32;
        if !VerQueryValueW(data.as_ptr() as *const _, w!("\\VarFileInfo\\Translation"), &mut ptr, &mut len).as_bool() || len < 4 {
            return None;
        }
        let lang = *(ptr as *const u16);
        let cp = *(ptr as *const u16).add(1);
        let key = HSTRING::from(format!("\\StringFileInfo\\{lang:04x}{cp:04x}\\FileDescription"));
        if !VerQueryValueW(data.as_ptr() as *const _, &key, &mut ptr, &mut len).as_bool() || len == 0 {
            return None;
        }
        let s = std::slice::from_raw_parts(ptr as *const u16, len as usize);
        let text = String::from_utf16_lossy(s).trim_end_matches('\0').trim().to_string();
        (!text.is_empty()).then_some(text)
    }
}

/// Human name for an app from its exe path + version-info description.
pub fn friendly_app_name(exe_path: &str, description: Option<&str>) -> String {
    let stem = Path::new(exe_path).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let lower = stem.to_ascii_lowercase();
    if ["explorer", "orbitmoments", "searchhost", "shellexperiencehost", "startmenuexperiencehost", "lockapp", ""].contains(&lower.as_str()) {
        return String::from("Desktop");
    }
    match description {
        Some(d) if !d.trim().is_empty() && d.chars().count() <= 48 && !d.eq_ignore_ascii_case("application") => d.trim().to_string(),
        _ => stem,
    }
}

/// Name of the app in the foreground (the "game" a clip came from).
pub fn foreground_app() -> String {
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        match process_path(pid) {
            Some(p) => friendly_app_name(&p, file_description(&p).as_deref()),
            None => "Desktop".into(),
        }
    }
}

/// Friendly name for an executable path (version-info description when it looks like a product name).
pub fn app_name_for_path(path: &str) -> String {
    friendly_app_name(path, file_description(path).as_deref())
}

#[derive(Clone, Debug)]
pub struct ForegroundInfo {
    pub hwnd: u64,
    pub exe: String,
    pub path: String,
    /// The window covers its whole monitor (borderless or exclusive full screen).
    pub fullscreen: bool,
}

/// The foreground window's process and whether it fills its monitor. None for our own windows.
pub fn foreground_window() -> Option<ForegroundInfo> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let path = process_path(pid)?;
        let exe = Path::new(&path).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let mut rc = RECT::default();
        let _ = GetWindowRect(hwnd, &mut rc);
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let fullscreen = GetMonitorInfoW(mon, &mut mi).as_bool()
            && rc.left <= mi.rcMonitor.left
            && rc.top <= mi.rcMonitor.top
            && rc.right >= mi.rcMonitor.right
            && rc.bottom >= mi.rcMonitor.bottom;
        Some(ForegroundInfo { hwnd: hwnd.0 as u64, exe, path, fullscreen })
    }
}

pub fn window_alive(hwnd: u64) -> bool {
    unsafe { IsWindow(Some(HWND(hwnd as *mut _))).as_bool() }
}

/// Windows build number (19044 = Windows 10 21H2, 22000+ = Windows 11).
pub fn windows_build() -> u32 {
    let mut buf = [0u16; 16];
    let mut len = (buf.len() * 2) as u32;
    let ok = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut len),
        )
    };
    if ok.is_err() {
        return 0;
    }
    String::from_utf16_lossy(&buf[..(len as usize / 2)]).trim_end_matches('\0').parse().unwrap_or(0)
}

pub fn app_name_for_exe(exe: &str) -> String {
    for w in windows_list() {
        if w.exe.eq_ignore_ascii_case(exe) {
            return friendly_app_name(&w.path, file_description(&w.path).as_deref());
        }
    }
    friendly_app_name(exe, None)
}

#[derive(Clone, Debug)]
pub struct WindowInfo {
    pub hwnd: u64,
    pub title: String,
    pub exe: String,
    pub path: String,
    pub width: u32,
    pub height: u32,
}

pub fn windows_list() -> Vec<WindowInfo> {
    unsafe extern "system" fn each(hwnd: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            let out = &mut *(lparam.0 as *mut Vec<WindowInfo>);
            if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                return true.into();
            }
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if ex & WS_EX_TOOLWINDOW.0 != 0 || GetWindow(hwnd, GW_OWNER).map(|o| !o.is_invalid()).unwrap_or(false) {
                return true.into();
            }
            let mut cloaked = 0u32;
            let _ = windows::Win32::Graphics::Dwm::DwmGetWindowAttribute(hwnd, windows::Win32::Graphics::Dwm::DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
            if cloaked != 0 {
                return true.into();
            }
            let mut title = [0u16; 256];
            let n = GetWindowTextW(hwnd, &mut title);
            if n == 0 {
                return true.into();
            }
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            if rc.right < 64 || rc.bottom < 64 {
                return true.into();
            }
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == std::process::id() {
                return true.into();
            }
            let Some(path) = process_path(pid) else { return true.into() };
            let exe = Path::new(&path).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            out.push(WindowInfo { hwnd: hwnd.0 as u64, title: String::from_utf16_lossy(&title[..n as usize]), exe, path, width: rc.right as u32, height: rc.bottom as u32 });
            true.into()
        }
    }
    let mut out: Vec<WindowInfo> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

/// The biggest visible window of the given executable.
pub fn find_window(exe: &str) -> Option<WindowInfo> {
    windows_list()
        .into_iter()
        .filter(|w| w.exe.eq_ignore_ascii_case(exe))
        .max_by_key(|w| w.width as u64 * w.height as u64)
}

#[derive(Clone, Debug)]
pub struct MonitorInfo {
    pub index: u32,
    pub hmonitor: u64,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub primary: bool,
}

/// Outputs of the default DXGI adapter, in ddagrab's output_idx order.
pub fn monitors() -> Vec<MonitorInfo> {
    let mut out = Vec::new();
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else { return out };
        let Ok(adapter) = factory.EnumAdapters1(0) else { return out };
        let mut i = 0;
        while let Ok(output) = adapter.EnumOutputs(i) {
            if let Ok(desc) = output.GetDesc() {
                let r = desc.DesktopCoordinates;
                let name = String::from_utf16_lossy(&desc.DeviceName).trim_end_matches('\0').to_string();
                out.push(MonitorInfo { index: i, hmonitor: desc.Monitor.0 as u64, name, width: (r.right - r.left) as u32, height: (r.bottom - r.top) as u32, primary: r.left == 0 && r.top == 0 });
            }
            i += 1;
        }
    }
    out
}

/// Kill child processes together with this process.
pub fn kill_on_close_job() -> Option<HANDLE> {
    use windows::Win32::System::JobObjects::*;
    unsafe {
        let job = CreateJobObjectW(None, PCWSTR::null()).ok()?;
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(job, JobObjectExtendedLimitInformation, &info as *const _ as *const _, std::mem::size_of_val(&info) as u32).ok()?;
        Some(job)
    }
}

pub fn assign_to_job(job: HANDLE, child: &std::process::Child) {
    use std::os::windows::io::AsRawHandle;
    unsafe {
        let _ = windows::Win32::System::JobObjects::AssignProcessToJobObject(job, HANDLE(child.as_raw_handle()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn friendly_names() {
        assert_eq!(friendly_app_name("C:\\Games\\RocketLeague.exe", Some("Rocket League")), "Rocket League");
        assert_eq!(friendly_app_name("C:\\Games\\game.exe", None), "game");
        assert_eq!(friendly_app_name("C:\\Windows\\explorer.exe", Some("Windows Explorer")), "Desktop");
        assert_eq!(friendly_app_name("C:\\x\\Thing.exe", Some("   ")), "Thing");
        assert_eq!(friendly_app_name("C:\\x\\Thing.exe", Some("A very very long description that clearly is not a product name at all")), "Thing");
    }

    #[test]
    fn autostart_command_quotes_path() {
        assert_eq!(autostart_command(Path::new("C:\\Program Files\\Orbit Moments\\OrbitMoments.exe")), "\"C:\\Program Files\\Orbit Moments\\OrbitMoments.exe\" --tray");
    }
}

#[cfg(test)]
mod sound_tests {
    use super::*;

    #[test]
    fn sounds_are_short_audible_and_unclipped() {
        for (sound, name) in [(Sound::Flash, "flash"), (Sound::Shutter, "shutter"), (Sound::Chime, "chime")] {
            let pcm = render(sound);
            let peak = pcm.iter().fold(0f32, |m, s| m.max(s.abs()));
            let secs = pcm.len() as f32 / SOUND_RATE as f32;
            assert!(peak > 0.2 && peak < 1.0, "{name}: peak {peak}");
            assert!(secs > 0.1 && secs < 0.7, "{name}: {secs} s");
            let w = sound_wav(sound);
            assert_eq!(&w[..4], b"RIFF");
            assert_eq!(w.len(), 44 + pcm.len() * 2);
            // ORBIT_SOUND_OUT=dir writes the WAVs so they can be listened to
            if let Ok(dir) = std::env::var("ORBIT_SOUND_OUT") {
                std::fs::write(std::path::Path::new(&dir).join(format!("{name}.wav")), &w).unwrap();
            }
        }
    }
}
