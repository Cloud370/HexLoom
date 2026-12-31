use std::ffi::c_void;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::ptr;
use std::sync::{Arc, Mutex};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreateSolidBrush,
    DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, InvalidateRect, SelectObject,
    SetBkMode, SetTextColor, UpdateWindow, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DEFAULT_PITCH, DT_CALCRECT, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT,
    DT_PATH_ELLIPSIS, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, FF_SWISS, FW_BOLD, FW_NORMAL,
    FW_SEMIBOLD, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY, TRANSPARENT,
};
use windows_sys::Win32::System::Com::{
    CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, GetDpiForWindow, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VK_RETURN, VK_SHIFT, VK_SPACE, VK_TAB,
};
use windows_sys::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MB_DEFBUTTON2, MB_ICONINFORMATION, MB_OK, WM_DROPFILES,
    CreateWindowExW, DefWindowProcW, DestroyIcon, DispatchMessageW, GetClientRect, GetMessageW,
    GetSystemMetrics, GetWindowLongPtrW, KillTimer, LoadCursorW, LoadImageW, MessageBoxW,
    PostMessageW, PostQuitMessage, RegisterClassExW, SetCursor, SetTimer, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, SystemParametersInfoW, TranslateMessage, CS_HREDRAW, CS_VREDRAW,
    GWLP_USERDATA, IDC_ARROW, IDC_HAND, IDYES, IMAGE_ICON, LR_DEFAULTCOLOR, MB_ICONWARNING,
    MB_YESNO, MSG, SM_CXICON, SM_CXSCREEN, SM_CXSMICON, SM_CYICON, SM_CYSCREEN, SM_CYSMICON,
    SPI_GETCLIENTAREAANIMATION, SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOW, WM_ACTIVATEAPP, WM_APP,
    WM_CAPTURECHANGED, WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    HTCLIENT, MA_ACTIVATEANDEAT, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCDESTROY, WM_PAINT, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSEXW, WS_CAPTION,
    WS_MINIMIZEBOX, WS_SYSMENU, WS_VISIBLE,
};

use crate::gdip::{argb, mix_rgb, to_colorref, with_alpha, Canvas, GdiPlusGuard, PointF};
use crate::ops::{self, ClientSelection, InstallStatus, UserConfig};
use hexloom_host::import::Import;

const HEADER_ICON_64_PARGB: &[u8] = include_bytes!("../../../assets/hexloom-header-64.pargb");
const GITHUB_ICON_32_ALPHA: &[u8] = include_bytes!("../../../assets/github-32.alpha");
const APP_ICON_RES_ID: *const u16 = 1 as *const u16;

const LOGICAL_W: i32 = 440;
const SHORTCUTS_Y: i32 = 248;
const SHORTCUTS_H: i32 = 68;
const OPTIONS_Y: i32 = SHORTCUTS_Y + SHORTCUTS_H + 36;
const OPTION_H: i32 = 44;
const OPTION_COUNT: usize = 4;
const OPTIONS_H: i32 = OPTION_H * OPTION_COUNT as i32;
const LOGICAL_H: i32 = OPTIONS_Y + OPTIONS_H + 40;
const DWMWCP_ROUND: u32 = 2;

const WM_SCAN_DONE: u32 = WM_APP + 1;
const WM_RESTART_DONE: u32 = WM_APP + 2;
const WM_IMPORT_READY: u32 = WM_APP + 3;
const TIMER_FEEDBACK_CLEAR: usize = 1;
const TIMER_SCAN_SPIN: usize = 2;

#[derive(Clone, Copy)]
struct Palette {
    canvas: u32,
    card: u32,
    card_border: u32,
    card_shadow: u32,
    well: u32,
    well_border: u32,
    divider: u32,
    btn: u32,
    btn_border: u32,
    btn_hover: u32,
    btn_pressed: u32,
    text: u32,
    text2: u32,
    text3: u32,
    accent: u32,
    accent_hover: u32,
    accent_pressed: u32,
    accent_soft: u32,
    on_accent: u32,
    success: u32,
    success_soft: u32,
    warn: u32,
    warn_soft: u32,
    danger: u32,
    danger_soft: u32,
    switch_off_track: u32,
    switch_off_knob: u32,
}

const LIGHT_PALETTE: Palette = Palette {
    canvas: argb(255, 0xF3, 0xF3, 0xF5),
    card: argb(255, 0xFF, 0xFF, 0xFF),
    card_border: argb(255, 0xE4, 0xE4, 0xE7),
    card_shadow: argb(10, 0x00, 0x00, 0x00),
    well: argb(255, 0xF6, 0xF6, 0xF8),
    well_border: argb(255, 0xEC, 0xEC, 0xEF),
    divider: argb(255, 0xEE, 0xEE, 0xF0),
    btn: argb(255, 0xF4, 0xF4, 0xF5),
    btn_border: argb(255, 0xE4, 0xE4, 0xE7),
    btn_hover: argb(255, 0xED, 0xED, 0xF0),
    btn_pressed: argb(255, 0xE4, 0xE4, 0xE7),
    text: argb(255, 0x18, 0x18, 0x1B),
    text2: argb(255, 0x5F, 0x5F, 0x69),
    text3: argb(255, 0x9A, 0x9A, 0xA3),
    accent: argb(255, 0x49, 0x55, 0xC8),
    accent_hover: argb(255, 0x3F, 0x4A, 0xB5),
    accent_pressed: argb(255, 0x36, 0x40, 0x9E),
    accent_soft: argb(255, 0xEE, 0xF0, 0xFB),
    on_accent: argb(255, 0xFF, 0xFF, 0xFF),
    success: argb(255, 0x1F, 0x9D, 0x63),
    success_soft: argb(255, 0xE7, 0xF6, 0xEE),
    warn: argb(255, 0xB7, 0x79, 0x1F),
    warn_soft: argb(255, 0xFB, 0xF3, 0xE4),
    danger: argb(255, 0xC2, 0x41, 0x2D),
    danger_soft: argb(255, 0xFC, 0xED, 0xEA),
    switch_off_track: argb(255, 0xC4, 0xC4, 0xCC),
    switch_off_knob: argb(255, 0x71, 0x71, 0x7A),
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum HitId {
    OpenGithub,
    LangEn,
    LangZh,
    MainAction,
    ChangeDir,
    OpenPlugins,
    CopyPrompt,
    RestartUx,
    OpenData,
    OptAiConnect,
    OptAutoDevTools,
    OptSmooth,
    OptNoAnim,
}

#[derive(Clone, Copy)]
struct RectF {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl RectF {
    fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
    fn to_rect(&self) -> RECT {
        RECT {
            left: self.x.round() as i32,
            top: self.y.round() as i32,
            right: (self.x + self.w).round() as i32,
            bottom: (self.y + self.h).round() as i32,
        }
    }
}

struct HitZone {
    id: HitId,
    rect: RectF,
    radius: f32,
}

struct ScanResult {
    status: InstallStatus,
    ambiguous: bool,
    selected_dir: Option<PathBuf>,
    client_running: bool,
}

struct AppState {
    dpi: u32,
    cfg: UserConfig,
    scanning: bool,
    spin_deg: f32,
    animations_enabled: bool,
    manual_selection: bool,
    selected_dir: Option<PathBuf>,
    client_running: bool,
    status: InstallStatus,
    ambiguous: bool,
    footer_note: Option<(String, bool)>, // (text, is_error)
    hover: Option<HitId>,
    pressed: Option<HitId>,
    focused: Option<HitId>,
    zones: Vec<HitZone>,
    scan_inbox: Arc<Mutex<Option<ScanResult>>>,
    restart_inbox: Arc<Mutex<Option<Result<String, String>>>>,
    restarting_ux: bool,
    import_inbox: Arc<Mutex<Option<std::io::Result<Import>>>>,
}

enum DeferredAction {
    None,
    BrowseFolder,
    ConfirmUninstall(PathBuf),
    OpenPath(PathBuf),
    OpenUrl(&'static str),
}

fn system_animations_enabled() -> bool {
    let mut enabled: i32 = 1;
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            &mut enabled as *mut i32 as *mut c_void,
            0,
        )
    };
    ok == 0 || enabled != 0
}

impl AppState {
    fn new(dpi: u32) -> Self {
        let cfg = ops::load_config();
        Self {
            dpi,
            cfg,
            scanning: true,
            spin_deg: 0.0,
            animations_enabled: system_animations_enabled(),
            manual_selection: false,
            selected_dir: None,
            client_running: false,
            status: InstallStatus::NotInstalled,
            ambiguous: false,
            footer_note: None,
            hover: None,
            pressed: None,
            focused: None,
            zones: Vec::new(),
            scan_inbox: Arc::new(Mutex::new(None)),
            restart_inbox: Arc::new(Mutex::new(None)),
            restarting_ux: false,
            import_inbox: Arc::new(Mutex::new(None)),
        }
    }

    fn scale(&self) -> f32 {
        (self.dpi as f32 / 96.0).max(1.0)
    }

    fn tr<'a>(&self, zh: &'a str, en: &'a str) -> &'a str {
        if self.cfg.lang_zh { zh } else { en }
    }

    fn palette(&self) -> Palette {
        LIGHT_PALETTE
    }

    fn set_transient_note(&mut self, hwnd: HWND, msg: impl Into<String>, is_error: bool) {
        self.footer_note = Some((msg.into(), is_error));
        unsafe {
            KillTimer(hwnd, TIMER_FEEDBACK_CLEAR);
            if !is_error {
                SetTimer(hwnd, TIMER_FEEDBACK_CLEAR, 1600, None);
            }
        }
    }

    fn refresh_status_local(&mut self) {
        self.status = self
            .selected_dir
            .as_deref()
            .map(ops::check_install_status)
            .unwrap_or(InstallStatus::NotInstalled);
    }

    // On return from WeGame, check only running processes. Never replace a manual choice.
    fn update_running_client(&mut self, live: &[PathBuf]) -> bool {
        self.client_running = self
            .selected_dir
            .as_ref()
            .is_some_and(|dir| live.iter().any(|p| p.as_os_str().eq_ignore_ascii_case(dir)));
        if self.manual_selection || live.is_empty() {
            return false;
        }
        let ambiguous = live.len() > 1;
        if (ambiguous && self.ambiguous) || (!ambiguous && self.client_running) {
            return false;
        }
        self.selected_dir = (!ambiguous).then(|| live[0].clone());
        self.ambiguous = ambiguous;
        self.client_running = !ambiguous;
        self.pressed = None;
        self.focused = None;
        self.refresh_status_local();
        true
    }

    fn spawn_background_scan(&mut self, hwnd: HWND) {
        self.scanning = true;
        self.spin_deg = 0.0;
        if self.animations_enabled {
            unsafe {
                SetTimer(hwnd, TIMER_SCAN_SPIN, 33, None);
            }
        }
        let inbox = self.scan_inbox.clone();
        let hwnd_raw = hwnd as isize;

        std::thread::spawn(move || {
            let (selected_dir, client_running, ambiguous) = match ops::detect_league_client() {
                ClientSelection::Found(c) => (Some(c.path), c.running, false),
                ClientSelection::Ambiguous => (None, false, true),
                ClientSelection::Missing => (None, false, false),
            };
            let status = selected_dir
                .as_deref()
                .map(ops::check_install_status)
                .unwrap_or(InstallStatus::NotInstalled);

            if let Ok(mut guard) = inbox.lock() {
                *guard = Some(ScanResult {
                    status,
                    ambiguous,
                    selected_dir,
                    client_running,
                });
            }
            unsafe {
                PostMessageW(hwnd_raw as HWND, WM_SCAN_DONE, 0, 0);
            }
        });
    }

    fn apply_scan_result(&mut self, hwnd: HWND) {
        unsafe {
            KillTimer(hwnd, TIMER_SCAN_SPIN);
        }
        let res = self.scan_inbox.lock().ok().and_then(|mut g| g.take());
        if let Some(r) = res {
            self.selected_dir = r.selected_dir;
            self.client_running = r.client_running;
            self.status = r.status;
            self.ambiguous = r.ambiguous;
            self.scanning = false;
        }
    }

    fn spawn_restart_ux(&mut self, hwnd: HWND) {
        if self.restarting_ux {
            return;
        }
        self.restarting_ux = true;
        let note = self
            .tr("正在重启客户端界面…", "Restarting client UX…")
            .to_string();
        self.set_transient_note(hwnd, note, false);

        let inbox = self.restart_inbox.clone();
        let dir = self.selected_dir.clone();
        let cdp_port = self.cfg.cdp_port;
        let zh = self.cfg.lang_zh;
        let hwnd_raw = hwnd as isize;

        std::thread::spawn(move || {
            let res = ops::restart_ux(dir.as_deref(), Some(cdp_port), zh);
            if let Ok(mut guard) = inbox.lock() {
                *guard = Some(res);
            }
            unsafe {
                PostMessageW(hwnd_raw as HWND, WM_RESTART_DONE, 0, 0);
            }
        });
    }

    fn apply_restart_result(&mut self, hwnd: HWND) {
        self.restarting_ux = false;
        if let Some(res) = self.restart_inbox.lock().ok().and_then(|mut g| g.take()) {
            match res {
                Ok(msg) => {
                    self.set_transient_note(hwnd, msg, false);
                    self.update_running_client(&ops::running_league_dirs());
                }
                Err(err) => self.set_transient_note(hwnd, err, true),
            }
        }
    }

    fn main_action_width(&self) -> f32 {
        if self.scanning {
            0.0
        } else if self.selected_dir.is_none() {
            128.0
        } else {
            match self.status {
                InstallStatus::InstalledCurrent => 96.0,
                InstallStatus::ForeignDll | InstallStatus::Unreadable => 128.0,
                InstallStatus::NotInstalled | InstallStatus::InstalledOutdated => 160.0,
            }
        }
    }

    fn shortcuts(&self) -> [(HitId, &'static str); 3] {
        [
            (HitId::CopyPrompt, self.tr("复制 AI 提示词", "Copy AI Prompt")),
            (HitId::OpenPlugins, self.tr("打开插件目录", "Open Plugins")),
            (HitId::RestartUx, self.tr("重启 UX", "Restart UX")),
        ]
    }

    fn options(&self) -> [(HitId, &'static str, bool); OPTION_COUNT] {
        [
            (
                HitId::OptAiConnect,
                self.tr("允许 AI 连接客户端", "Allow AI to connect to the client"),
                self.cfg.cdp_port > 0,
            ),
            (
                HitId::OptAutoDevTools,
                self.tr("启动时自动打开 F12", "Open DevTools on launch"),
                self.cfg.auto_devtools,
            ),
            (
                HitId::OptSmooth,
                self.tr("优化客户端流畅度", "Make the client run smoother"),
                self.cfg.optimized_client,
            ),
            (
                HitId::OptNoAnim,
                self.tr("关闭界面动画", "Turn off interface animations"),
                self.cfg.super_potato,
            ),
        ]
    }

    fn rebuild_zones(&mut self) {
        let s = self.scale();
        let mut zones = Vec::with_capacity(16);

        // Header GitHub button (76×26 at 252, 21) aligned with language control
        zones.push(HitZone {
            id: HitId::OpenGithub,
            rect: RectF { x: 252.0 * s, y: 21.0 * s, w: 76.0 * s, h: 26.0 * s },
            radius: 6.0 * s,
        });

        // Header segmented language control: 88×26 at (336, 21), two 42×22 segments inset 2px
        zones.push(HitZone {
            id: HitId::LangEn,
            rect: RectF { x: 338.0 * s, y: 23.0 * s, w: 42.0 * s, h: 22.0 * s },
            radius: 4.0 * s,
        });
        zones.push(HitZone {
            id: HitId::LangZh,
            rect: RectF { x: 380.0 * s, y: 23.0 * s, w: 42.0 * s, h: 22.0 * s },
            radius: 4.0 * s,
        });

        // Card 1: Status action button (y = 108, h = 32, right edge x = 408)
        let main_w = self.main_action_width();
        if main_w > 0.0 {
            zones.push(HitZone {
                id: HitId::MainAction,
                rect: RectF {
                    x: (408.0 - main_w) * s,
                    y: 108.0 * s,
                    w: main_w * s,
                    h: 32.0 * s,
                },
                radius: 6.0 * s,
            });
        }

        // Card 1: Path well Change ghost button (56×28 at (346, 162)) when a path is present
        if !self.scanning && self.selected_dir.is_some() {
            zones.push(HitZone {
                id: HitId::ChangeDir,
                rect: RectF { x: 346.0 * s, y: 162.0 * s, w: 56.0 * s, h: 28.0 * s },
                radius: 6.0 * s,
            });
        }

        let data_w = if self.cfg.lang_zh { 84.0 } else { 112.0 };
        zones.push(HitZone {
            id: HitId::OpenData,
            rect: RectF {
                x: (426.0 - data_w) * s,
                y: (SHORTCUTS_Y - 22) as f32 * s,
                w: data_w * s,
                h: 20.0 * s,
            },
            radius: 4.0 * s,
        });
        for (i, (id, _)) in self.shortcuts().into_iter().enumerate() {
            zones.push(HitZone {
                id,
                rect: RectF {
                    x: (32.0 + i as f32 * 128.0) * s,
                    y: (SHORTCUTS_Y + 16) as f32 * s,
                    w: 120.0 * s,
                    h: 36.0 * s,
                },
                radius: 6.0 * s,
            });
        }

        // Use the same order for painting, hit testing and keyboard navigation.
        for (i, (id, _, _)) in self.options().into_iter().enumerate() {
            zones.push(HitZone {
                id,
                rect: RectF {
                    x: 16.0 * s,
                    y: (OPTIONS_Y + i as i32 * OPTION_H) as f32 * s,
                    w: 408.0 * s,
                    h: OPTION_H as f32 * s,
                },
                radius: 10.0 * s,
            });
        }

        self.zones = zones;
    }

    fn hit_test(&self, x: i32, y: i32) -> Option<HitId> {
        let fx = x as f32;
        let fy = y as f32;
        self.zones.iter().find(|z| z.rect.contains(fx, fy)).map(|z| z.id)
    }

    fn zone(&self, id: HitId) -> Option<&HitZone> {
        self.zones.iter().find(|z| z.id == id)
    }

    fn cycle_focus(&mut self, backwards: bool) {
        if self.zones.is_empty() {
            self.focused = None;
            return;
        }
        let next_idx = match self
            .focused
            .and_then(|f| self.zones.iter().position(|z| z.id == f))
        {
            Some(i) => {
                if backwards {
                    if i == 0 { self.zones.len() - 1 } else { i - 1 }
                } else {
                    (i + 1) % self.zones.len()
                }
            }
            None => {
                if backwards { self.zones.len() - 1 } else { 0 }
            }
        };
        self.focused = Some(self.zones[next_idx].id);
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn make_font(height_px: f32, weight: i32, zh: bool) -> *mut c_void {
    let face = to_wide(if zh { "Microsoft YaHei UI" } else { "Segoe UI" });
    CreateFontW(
        -(height_px.round() as i32),
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32,
        (DEFAULT_PITCH | FF_SWISS) as u32,
        face.as_ptr(),
    )
}

unsafe fn draw_text(
    hdc: *mut c_void,
    text: &str,
    r: RectF,
    color_argb: u32,
    font: *mut c_void,
    flags: u32,
) {
    let w = to_wide(text);
    let mut rect = r.to_rect();
    let old_f = SelectObject(hdc, font);
    SetTextColor(hdc, to_colorref(color_argb));
    SetBkMode(hdc, TRANSPARENT as i32);
    DrawTextW(hdc, w.as_ptr(), (w.len() - 1) as i32, &mut rect, flags);
    SelectObject(hdc, old_f);
}

unsafe fn measure_text_width(hdc: *mut c_void, text: &str, font: *mut c_void) -> f32 {
    let w = to_wide(text);
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let old_f = SelectObject(hdc, font);
    DrawTextW(
        hdc,
        w.as_ptr(),
        (w.len() - 1) as i32,
        &mut rect,
        DT_CALCRECT | DT_SINGLELINE,
    );
    SelectObject(hdc, old_f);
    (rect.right - rect.left).max(0) as f32
}

/// Draw crisp 1-device-pixel horizontal divider aligned to integer pixel grid.
unsafe fn draw_divider(hdc: *mut c_void, x1: f32, y: f32, x2: f32, color_argb: u32) {
    let yi = y.round() as i32;
    let r = RECT {
        left: x1.round() as i32,
        top: yi,
        right: x2.round() as i32,
        bottom: yi + 1,
    };
    let brush = CreateSolidBrush(to_colorref(color_argb));
    FillRect(hdc, &r, brush);
    DeleteObject(brush);
}

unsafe fn draw_card(c: &Canvas, x: f32, y: f32, w: f32, h: f32, r: f32, pal: Palette) {
    // 1 device px subtle drop shadow at y + 1
    c.round_rect(x, y + 1.0, w, h, r, Some(pal.card_shadow), None);
    // Crisp card surface + 1 device px border inset by 0.5px
    c.round_rect(x, y, w, h, r, Some(pal.card), None);
    c.round_rect(
        x + 0.5,
        y + 0.5,
        w - 1.0,
        h - 1.0,
        r,
        None,
        Some((pal.card_border, 1.0)),
    );
}

unsafe fn draw_switch(
    c: &Canvas,
    x: f32,
    cy: f32,
    s: f32,
    on: bool,
    hovered: bool,
    pressed: bool,
    pal: Palette,
) {
    let w = 36.0 * s;
    let h = 20.0 * s;
    let y = cy - h * 0.5;
    let r = 10.0 * s;

    if on {
        let track = if hovered { pal.accent_hover } else { pal.accent };
        c.round_rect(x, y, w, h, r, Some(track), None);
        let knob_r = if pressed { 8.0 * s } else { 7.0 * s };
        c.fill_circle(x + 26.0 * s, cy, knob_r, pal.on_accent);
    } else {
        let track_fill = if hovered { Some(pal.btn_hover) } else { None };
        c.round_rect(
            x + 0.5,
            y + 0.5,
            w - 1.0,
            h - 1.0,
            r,
            track_fill,
            Some((pal.switch_off_track, 1.0)),
        );
        let knob_r = if pressed { 7.0 * s } else { 6.0 * s };
        c.fill_circle(x + 10.0 * s, cy, knob_r, pal.switch_off_knob);
    }
}

unsafe fn draw_focus_ring(c: &Canvas, rect: RectF, radius: f32, s: f32, accent: u32) {
    let pad = 2.0 * s;
    c.round_rect(
        rect.x - pad,
        rect.y - pad,
        rect.w + pad * 2.0,
        rect.h + pad * 2.0,
        radius + pad,
        None,
        Some((accent, 2.0 * s)),
    );
}

unsafe fn paint(hwnd: HWND, state: &mut AppState) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);

    let mut client: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut client);
    let w_i = (client.right - client.left).max(1);
    let h_i = (client.bottom - client.top).max(1);

    state.rebuild_zones();
    let s = state.scale();
    let pal = state.palette();
    let zh = state.cfg.lang_zh;

    let mem_dc = CreateCompatibleDC(hdc);
    let mem_bmp = CreateCompatibleBitmap(hdc, w_i, h_i);
    let old_bmp = SelectObject(mem_dc, mem_bmp);

    let bg_brush = CreateSolidBrush(to_colorref(pal.canvas));
    FillRect(mem_dc, &client, bg_brush);
    DeleteObject(bg_brush);

    // YaHei lacks Semibold -> Bold only for app name, status title, and active lang pill
    let title_w = if zh { FW_BOLD } else { FW_SEMIBOLD } as i32;
    let sec_w = if zh { FW_NORMAL } else { FW_SEMIBOLD } as i32;
    let btn_main_w = if zh { FW_NORMAL } else { FW_SEMIBOLD } as i32;

    let f_app = make_font(16.0 * s, FW_SEMIBOLD as i32, false);
    let f_st_title = make_font(15.0 * s, title_w, zh);
    let f_body = make_font(13.0 * s, FW_NORMAL as i32, zh);
    let f_btn_main = make_font(13.0 * s, btn_main_w, zh);
    let f_sec = make_font(12.0 * s, sec_w, zh);
    let f_small = make_font(12.0 * s, FW_NORMAL as i32, zh);
    let f_small_b = make_font(12.0 * s, title_w, zh);

    if let Some(c) = Canvas::from_hdc(mem_dc) {
        // ─── 1. Header (y 16..52, directly on canvas) ───
        // 28×28 icon slot at (16, 20) with 1px optical inset
        c.draw_pargb_bitmap(
            17.0 * s,
            21.0 * s,
            26.0 * s,
            26.0 * s,
            64,
            64,
            HEADER_ICON_64_PARGB,
        );
        let title_w = measure_text_width(mem_dc, "HexLoom", f_app);
        draw_text(
            mem_dc,
            "HexLoom",
            RectF { x: 52.0 * s, y: 16.0 * s, w: title_w + 4.0 * s, h: 20.0 * s },
            pal.text,
            f_app,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        let ver_label = format!("v{}", crate::APP_VERSION);
        let ver_x = 52.0 * s + title_w + 6.0 * s;
        let ver_max_w = (244.0 * s - ver_x).max(0.0);
        if ver_max_w > 12.0 * s {
            draw_text(
                mem_dc,
                &ver_label,
                RectF { x: ver_x, y: 18.0 * s, w: ver_max_w, h: 18.0 * s },
                pal.text3,
                f_small,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        }
        draw_text(
            mem_dc,
            state.tr("免费开源 · 英雄联盟插件工具", "Free & open-source League tool"),
            RectF { x: 52.0 * s, y: 36.0 * s, w: 192.0 * s, h: 16.0 * s },
            pal.text2,
            f_small,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );

        // Header GitHub button (76×26 at 252, 21) with crisp Octocat icon + bold label
        if let Some(z) = state.zone(HitId::OpenGithub) {
            let r = z.rect;
            let hov = state.hover == Some(HitId::OpenGithub);
            let prs = state.pressed == Some(HitId::OpenGithub);
            let (fill, border, fg) = if prs {
                (
                    mix_rgb(pal.accent_soft, pal.accent, 14),
                    with_alpha(pal.accent, 110),
                    pal.accent,
                )
            } else if hov {
                (pal.accent_soft, with_alpha(pal.accent, 90), pal.accent)
            } else {
                (pal.card, pal.card_border, pal.text)
            };
            c.round_rect(r.x, r.y + 1.0, r.w, r.h, 6.0 * s, Some(pal.card_shadow), None);
            c.round_rect(r.x, r.y, r.w, r.h, 6.0 * s, Some(fill), Some((border, 1.0)));

            let y_off = if prs { 1.0 * s } else { 0.0 };
            c.draw_tinted_alpha_mask(
                r.x + 8.0 * s,
                r.y + 6.0 * s + y_off,
                14.0 * s,
                14.0 * s,
                32,
                32,
                GITHUB_ICON_32_ALPHA,
                fg,
            );
            draw_text(
                mem_dc,
                "GitHub",
                RectF {
                    x: r.x + 25.0 * s,
                    y: r.y + y_off,
                    w: r.w - 31.0 * s,
                    h: r.h,
                },
                fg,
                f_small_b,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
        }

        // Segmented EN | 中文 control (88×26 at 336, 21)
        c.round_rect(
            336.0 * s,
            21.0 * s,
            88.0 * s,
            26.0 * s,
            6.0 * s,
            Some(pal.well),
            Some((pal.well_border, 1.0)),
        );
        for (id, label, active) in [
            (HitId::LangEn, "EN", !zh),
            (HitId::LangZh, "中文", zh),
        ] {
            if let Some(z) = state.zone(id) {
                if active {
                    c.round_rect(
                        z.rect.x,
                        z.rect.y,
                        z.rect.w,
                        z.rect.h,
                        4.0 * s,
                        Some(pal.card),
                        Some((pal.card_border, 1.0)),
                    );
                } else if state.hover == Some(id) {
                    c.round_rect(
                        z.rect.x,
                        z.rect.y,
                        z.rect.w,
                        z.rect.h,
                        4.0 * s,
                        Some(pal.btn_hover),
                        None,
                    );
                }
                draw_text(
                    mem_dc,
                    label,
                    z.rect,
                    if active { pal.text } else { pal.text2 },
                    if active { f_small_b } else { f_small },
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
            }
        }

        // ─── 2. Section label: Client + running status (y = 68) ───
        draw_text(
            mem_dc,
            state.tr("客户端", "League Client"),
            RectF { x: 20.0 * s, y: 68.0 * s, w: 220.0 * s, h: 16.0 * s },
            pal.text2,
            f_sec,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        if state.scanning {
            draw_text(
                mem_dc,
                "—",
                RectF { x: 340.0 * s, y: 68.0 * s, w: 80.0 * s, h: 16.0 * s },
                pal.text3,
                f_small,
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
            );
        } else {
            let running = state.client_running;
            let run_label = if running {
                state.tr("运行中", "Running")
            } else {
                state.tr("未运行", "Not running")
            };
            let label_w = if zh {
                44.0 * s
            } else if running {
                54.0 * s
            } else {
                74.0 * s
            };
            let text_x = 420.0 * s - label_w;
            c.fill_circle(
                text_x - 8.0 * s,
                76.0 * s,
                3.0 * s,
                if running { pal.success } else { pal.text3 },
            );
            draw_text(
                mem_dc,
                run_label,
                RectF { x: text_x, y: 68.0 * s, w: label_w, h: 16.0 * s },
                pal.text2,
                f_small,
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
            );
        }

        // ─── 3. Card 1: Status (x 16..424, y 88..212, h 124) ───
        draw_card(&c, 16.0 * s, 88.0 * s, 408.0 * s, 124.0 * s, 10.0 * s, pal);

        let is_installed = state.status == InstallStatus::InstalledCurrent;
        let is_outdated = state.status == InstallStatus::InstalledOutdated;
        let is_foreign = state.status == InstallStatus::ForeignDll;
        let is_unreadable = state.status == InstallStatus::Unreadable;
        let has_conflict = is_foreign || is_unreadable;

        // 32px circular status glyph at (32, 108)
        let gcx = 48.0 * s;
        let gcy = 124.0 * s;
        let sw = 1.75 * s;

        if state.scanning {
            c.fill_circle(gcx, gcy, 16.0 * s, pal.accent_soft);
            c.stroke_arc(gcx, gcy, 6.5 * s, state.spin_deg - 90.0, 260.0, pal.accent, sw);
        } else if state.selected_dir.is_none() || has_conflict {
            c.fill_circle(gcx, gcy, 16.0 * s, pal.warn_soft);
            c.stroke_polyline(
                &[
                    PointF { x: gcx, y: gcy - 5.5 * s },
                    PointF { x: gcx, y: gcy + 1.0 * s },
                ],
                pal.warn,
                sw,
            );
            c.fill_circle(gcx, gcy + 5.0 * s, 1.3 * s, pal.warn);
        } else if is_installed {
            c.fill_circle(gcx, gcy, 16.0 * s, pal.success_soft);
            c.stroke_polyline(
                &[
                    PointF { x: gcx - 5.0 * s, y: gcy + 0.2 * s },
                    PointF { x: gcx - 1.5 * s, y: gcy + 3.7 * s },
                    PointF { x: gcx + 5.2 * s, y: gcy - 3.5 * s },
                ],
                pal.success,
                sw,
            );
        } else {
            // Not installed or Update available -> download arrow
            c.fill_circle(gcx, gcy, 16.0 * s, pal.accent_soft);
            c.stroke_polyline(
                &[
                    PointF { x: gcx, y: gcy - 5.5 * s },
                    PointF { x: gcx, y: gcy + 2.5 * s },
                ],
                pal.accent,
                sw,
            );
            c.stroke_polyline(
                &[
                    PointF { x: gcx - 3.8 * s, y: gcy - 0.8 * s },
                    PointF { x: gcx, y: gcy + 2.8 * s },
                    PointF { x: gcx + 3.8 * s, y: gcy - 0.8 * s },
                ],
                pal.accent,
                sw,
            );
            c.stroke_polyline(
                &[
                    PointF { x: gcx - 5.0 * s, y: gcy + 6.0 * s },
                    PointF { x: gcx + 5.0 * s, y: gcy + 6.0 * s },
                ],
                pal.accent,
                sw,
            );
        }

        // Status title & 1-line description (x = 76, right edge leaves 12px gap before button)
        let main_w = state.main_action_width();
        let text_max_w = if main_w > 0.0 {
            (408.0 - main_w - 12.0 - 76.0).max(120.0) * s
        } else {
            332.0 * s
        };

        let (st_title, st_desc) = if state.scanning {
            (
                state.tr("正在查找客户端", "Searching…"),
                state.tr("通常只需一两秒", "Takes a second or two"),
            )
        } else if state.ambiguous {
            (
                state.tr("找到多个客户端", "Multiple clients found"),
                state.tr("请选择要使用的游戏目录", "Choose an installation"),
            )
        } else if state.selected_dir.is_none() {
            (
                state.tr("未找到英雄联盟", "League not found"),
                state.tr("请手动选择游戏文件夹", "Pick the game folder"),
            )
        } else if is_unreadable {
            (
                state.tr("无法读取 version.dll", "Cannot read version.dll"),
                state.tr("请关闭客户端或检查文件权限", "Close client or check permissions"),
            )
        } else if is_foreign {
            (
                state.tr("存在其他 version.dll", "Other version.dll found"),
                state.tr("请先手动移除目录中原有文件", "Remove existing DLL first"),
            )
        } else if is_installed {
            (
                state.tr("已安装到英雄联盟", "Installed"),
                state.tr("插件会随客户端自动加载", "Loads with the League client"),
            )
        } else if is_outdated {
            (
                state.tr("已安装其他版本", "Different build installed"),
                state.tr("插件与配置会自动保留", "Keeps plugins and settings"),
            )
        } else {
            (
                state.tr("尚未安装", "Not installed"),
                state.tr("一键为客户端加上插件", "Adds plugin support"),
            )
        };

        draw_text(
            mem_dc,
            st_title,
            RectF { x: 76.0 * s, y: 104.0 * s, w: text_max_w, h: 20.0 * s },
            pal.text,
            f_st_title,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        draw_text(
            mem_dc,
            st_desc,
            RectF { x: 76.0 * s, y: 126.0 * s, w: text_max_w, h: 16.0 * s },
            pal.text2,
            f_small,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );

        // Right-aligned status action button (h 32 at y = 108)
        if let Some(z) = state.zone(HitId::MainAction) {
            let r = z.rect;
            let hov = state.hover == Some(HitId::MainAction);
            let prs = state.pressed == Some(HitId::MainAction);
            let mut label_r = r;
            if prs {
                label_r.y += 1.0 * s;
            }

            if is_installed {
                // Uninstall secondary button (danger hover only)
                let (fill, border, txt) = if prs {
                    (
                        mix_rgb(pal.danger_soft, pal.danger, 10),
                        with_alpha(pal.danger, 90),
                        pal.danger,
                    )
                } else if hov {
                    (pal.danger_soft, with_alpha(pal.danger, 76), pal.danger)
                } else {
                    (pal.btn, pal.btn_border, pal.text)
                };
                c.round_rect(r.x, r.y, r.w, r.h, 6.0 * s, Some(fill), Some((border, 1.0)));
                draw_text(
                    mem_dc,
                    state.tr("卸载", "Uninstall"),
                    label_r,
                    txt,
                    f_body,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
            } else if has_conflict {
                let fill = if prs {
                    pal.btn_pressed
                } else if hov {
                    pal.btn_hover
                } else {
                    pal.btn
                };
                c.round_rect(r.x, r.y, r.w, r.h, 6.0 * s, Some(fill), Some((pal.btn_border, 1.0)));
                draw_text(
                    mem_dc,
                    state.tr("选择文件夹", "Choose Folder"),
                    label_r,
                    pal.text,
                    f_body,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
            } else {
                // Primary indigo action button
                let fill = if prs {
                    pal.accent_pressed
                } else if hov {
                    pal.accent_hover
                } else {
                    pal.accent
                };
                c.round_rect(r.x, r.y, r.w, r.h, 6.0 * s, Some(fill), None);
                let label = if state.selected_dir.is_none() {
                    state.tr("选择文件夹", "Choose Folder")
                } else if is_outdated {
                    state.tr("替换为当前版本", "Replace Build")
                } else {
                    state.tr("安装到英雄联盟", "Install to Client")
                };
                draw_text(
                    mem_dc,
                    label,
                    label_r,
                    pal.on_accent,
                    f_btn_main,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
            }
        }

        // Path well (x 32..408, y 156..196, h 40, radius 8)
        c.round_rect(
            32.0 * s,
            156.0 * s,
            376.0 * s,
            40.0 * s,
            8.0 * s,
            Some(pal.well),
            Some((pal.well_border, 1.0)),
        );
        let (path_text, path_col, path_w) = if state.scanning {
            (
                state.tr("正在查找…", "Searching…").to_string(),
                pal.text3,
                352.0 * s,
            )
        } else if let Some(ref dir) = state.selected_dir {
            (dir.to_string_lossy().into_owned(), pal.text, 294.0 * s)
        } else {
            (
                if state.ambiguous {
                    state.tr("启动大厅后切回此窗口，或手动选择", "Launch the lobby and switch back, or choose a folder")
                } else {
                    state.tr("未找到游戏位置", "No folder selected")
                }.to_string(),
                pal.text3,
                352.0 * s,
            )
        };
        draw_text(
            mem_dc,
            &path_text,
            RectF { x: 44.0 * s, y: 156.0 * s, w: path_w, h: 40.0 * s },
            path_col,
            f_small,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_PATH_ELLIPSIS,
        );

        for (id, label) in [
            (HitId::ChangeDir, state.tr("更改", "Change")),
            (HitId::OpenData, state.tr("打开数据目录", "Open data folder")),
        ] {
            let Some(z) = state.zone(id) else { continue };
            let r = z.rect;
            let fill = if state.pressed == Some(id) {
                Some(mix_rgb(pal.accent_soft, pal.accent, 10))
            } else if state.hover == Some(id) {
                Some(pal.accent_soft)
            } else {
                None
            };
            if let Some(fl) = fill {
                c.round_rect(r.x, r.y, r.w, r.h, 6.0 * s, Some(fl), None);
            }
            let mut label_r = r;
            if state.pressed == Some(id) {
                label_r.y += 1.0 * s;
            }
            draw_text(
                mem_dc,
                label,
                label_r,
                pal.accent,
                f_small,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        }

        // ─── 4. Shortcuts ───
        draw_text(
            mem_dc,
            state.tr("常用", "Shortcuts"),
            RectF { x: 20.0 * s, y: (SHORTCUTS_Y - 20) as f32 * s, w: 200.0 * s, h: 16.0 * s },
            pal.text2,
            f_sec,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        draw_card(
            &c,
            16.0 * s,
            SHORTCUTS_Y as f32 * s,
            408.0 * s,
            SHORTCUTS_H as f32 * s,
            10.0 * s,
            pal,
        );

        for (id, label) in state.shortcuts() {
            if let Some(z) = state.zone(id) {
                let r = z.rect;
                let hov = state.hover == Some(id);
                let prs = state.pressed == Some(id);
                let mut label_r = r;
                if prs {
                    label_r.y += 1.0 * s;
                }

                if id == HitId::CopyPrompt {
                    let fill = if prs {
                        mix_rgb(pal.accent_soft, pal.accent, 12)
                    } else if hov {
                        mix_rgb(pal.accent_soft, pal.accent, 6)
                    } else {
                        pal.accent_soft
                    };
                    c.round_rect(r.x, r.y, r.w, r.h, 6.0 * s, Some(fill), None);
                    draw_text(
                        mem_dc,
                        label,
                        label_r,
                        pal.accent,
                        f_body,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                    );
                } else {
                    let fill = if prs {
                        pal.btn_pressed
                    } else if hov {
                        pal.btn_hover
                    } else {
                        pal.btn
                    };
                    c.round_rect(
                        r.x,
                        r.y,
                        r.w,
                        r.h,
                        6.0 * s,
                        Some(fill),
                        Some((pal.btn_border, 1.0)),
                    );
                    draw_text(
                        mem_dc,
                        label,
                        label_r,
                        pal.text,
                        f_body,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                    );
                }
            }
        }

        // ─── 5. Options ───
        draw_text(
            mem_dc,
            state.tr("选项", "Options"),
            RectF { x: 20.0 * s, y: (OPTIONS_Y - 20) as f32 * s, w: 200.0 * s, h: 16.0 * s },
            pal.text2,
            f_sec,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        let options_y = OPTIONS_Y as f32 * s;
        let options_h = OPTIONS_H as f32 * s;
        draw_card(&c, 16.0 * s, options_y, 408.0 * s, options_h, 10.0 * s, pal);

        for (i, (id, label, on)) in state.options().into_iter().enumerate() {
            if let Some(z) = state.zone(id) {
                let r = z.rect;
                let hov = state.hover == Some(id);
                let prs = state.pressed == Some(id);

                if hov || prs {
                    let row_fill = if prs { pal.btn_hover } else { pal.btn };
                    // Clip row hover inside card interior so top/bottom corners stay crisp
                    c.clip_round_rect(
                        17.0 * s,
                        options_y + s,
                        406.0 * s,
                        options_h - 2.0 * s,
                        9.0 * s,
                    );
                    c.fill_rect_argb(r.x + 1.0, r.y, r.w - 2.0, r.h, row_fill);
                    c.reset_clip();
                }

                if i > 0 {
                    draw_divider(mem_dc, 32.0 * s, r.y, 423.0 * s, pal.divider);
                }

                draw_text(
                    mem_dc,
                    label,
                    RectF { x: 32.0 * s, y: r.y, w: 328.0 * s, h: r.h },
                    pal.text,
                    f_body,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                );

                draw_switch(
                    &c,
                    372.0 * s,
                    r.y + r.h * 0.5,
                    s,
                    on,
                    hov,
                    prs,
                    pal,
                );
            }
        }

        // Keyboard focus ring (shown only on Tab navigation)
        if let Some(fid) = state.focused {
            if let Some(z) = state.zone(fid) {
                match fid {
                    HitId::OptAiConnect
                    | HitId::OptAutoDevTools
                    | HitId::OptSmooth
                    | HitId::OptNoAnim => {
                        let sw_rect = RectF {
                            x: 372.0 * s,
                            y: z.rect.y + (z.rect.h - 20.0 * s) * 0.5,
                            w: 36.0 * s,
                            h: 20.0 * s,
                        };
                        draw_focus_ring(&c, sw_rect, 10.0 * s, s, pal.accent);
                    }
                    _ => {
                        draw_focus_ring(&c, z.rect, z.radius, s, pal.accent);
                    }
                }
            }
        }

        // ─── 6. Transient Footer Feedback ───
        {
            let (note, is_err) = match &state.footer_note {
                Some((note, err)) => (note.as_str(), *err),
                None => (
                    state.tr(
                        "拖入插件文件、文件夹或 ZIP 即可导入",
                        "Drop plugin files, folders or ZIPs here to import",
                    ),
                    false,
                ),
            };
            draw_text(
                mem_dc,
                note,
                RectF {
                    x: 20.0 * s,
                    y: options_y + options_h + 12.0 * s,
                    w: 400.0 * s,
                    h: 16.0 * s,
                },
                if is_err { pal.danger } else { pal.text2 },
                f_small,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        }
    }

    BitBlt(hdc, 0, 0, w_i, h_i, mem_dc, 0, 0, SRCCOPY);

    DeleteObject(f_app);
    DeleteObject(f_st_title);
    DeleteObject(f_body);
    DeleteObject(f_btn_main);
    DeleteObject(f_sec);
    DeleteObject(f_small);
    DeleteObject(f_small_b);
    SelectObject(mem_dc, old_bmp);
    DeleteObject(mem_bmp);
    DeleteDC(mem_dc);

    EndPaint(hwnd, &ps);
}

fn handle_click_state(hwnd: HWND, state: &mut AppState, id: HitId) -> DeferredAction {
    state.footer_note = None;
    let zh = state.cfg.lang_zh;

    match id {
        HitId::OpenGithub => DeferredAction::OpenUrl(ops::GITHUB_REPO_URL),
        HitId::LangEn => {
            if state.cfg.lang_zh {
                state.cfg.lang_zh = false;
                if let Err(e) = ops::save_config_key("ui_lang", "en") {
                    state.cfg.lang_zh = true;
                    state.set_transient_note(hwnd, e, true);
                }
            }
            DeferredAction::None
        }
        HitId::LangZh => {
            if !state.cfg.lang_zh {
                state.cfg.lang_zh = true;
                if let Err(e) = ops::save_config_key("ui_lang", "zh") {
                    state.cfg.lang_zh = false;
                    state.set_transient_note(hwnd, e, true);
                }
            }
            DeferredAction::None
        }
        HitId::ChangeDir => DeferredAction::BrowseFolder,
        HitId::MainAction => {
            if state.selected_dir.is_none()
                || state.status == InstallStatus::ForeignDll
                || state.status == InstallStatus::Unreadable
            {
                return DeferredAction::BrowseFolder;
            }
            let Some(dir) = state.selected_dir.clone() else {
                return DeferredAction::None;
            };
            match state.status {
                InstallStatus::InstalledCurrent => DeferredAction::ConfirmUninstall(dir),
                InstallStatus::NotInstalled | InstallStatus::InstalledOutdated => {
                    match ops::install(&dir, zh) {
                        Ok(outcome) => {
                            state.refresh_status_local();
                            if outcome.partial_warning {
                                state.set_transient_note(hwnd, outcome.message, true);
                            } else {
                                let note = state.tr("已安装", "Installed").to_string();
                                state.set_transient_note(hwnd, note, false);
                            }
                        }
                        Err(e) => {
                            state.set_transient_note(hwnd, e, true);
                        }
                    }
                    DeferredAction::None
                }
                _ => DeferredAction::None,
            }
        }
        HitId::OpenPlugins | HitId::OpenData => match ops::ensure_data_layout() {
            Ok((plugins, _, _, _)) => DeferredAction::OpenPath(if id == HitId::OpenData {
                hexloom_host::data_dir()
            } else {
                plugins
            }),
            Err(e) => {
                state.set_transient_note(hwnd, e, true);
                DeferredAction::None
            }
        },
        HitId::CopyPrompt => match ops::build_ai_prompt(&state.cfg) {
            Ok(prompt) => match ops::copy_text_to_clipboard(hwnd, &prompt) {
                Ok(()) => {
                    let note = state.tr("已复制到剪贴板", "Copied to clipboard").to_string();
                    state.set_transient_note(hwnd, note, false);
                    DeferredAction::None
                }
                Err(e) => {
                    state.set_transient_note(hwnd, e, true);
                    DeferredAction::None
                }
            },
            Err(e) => {
                state.set_transient_note(hwnd, e, true);
                DeferredAction::None
            }
        },
        HitId::RestartUx => {
            if state.ambiguous {
                return DeferredAction::BrowseFolder;
            }
            state.spawn_restart_ux(hwnd);
            DeferredAction::None
        }
        HitId::OptAiConnect
        | HitId::OptAutoDevTools
        | HitId::OptSmooth
        | HitId::OptNoAnim => {
            let prev = state.cfg.clone();
            let (key, val) = match id {
                HitId::OptAiConnect => {
                    if state.cfg.cdp_port > 0 {
                        state.cfg.last_cdp_port = state.cfg.cdp_port;
                        state.cfg.cdp_port = 0;
                    } else {
                        state.cfg.cdp_port = state.cfg.last_cdp_port.max(1024);
                    }
                    ("cdp_port", state.cfg.cdp_port.to_string())
                }
                HitId::OptAutoDevTools => {
                    state.cfg.auto_devtools = !state.cfg.auto_devtools;
                    ("auto_devtools", state.cfg.auto_devtools.to_string())
                }
                HitId::OptSmooth => {
                    state.cfg.optimized_client = !state.cfg.optimized_client;
                    ("optimized_client", state.cfg.optimized_client.to_string())
                }
                HitId::OptNoAnim => {
                    state.cfg.super_potato = !state.cfg.super_potato;
                    ("super_potato", state.cfg.super_potato.to_string())
                }
                _ => return DeferredAction::None,
            };
            let save_res = if id == HitId::OptAiConnect && state.cfg.cdp_port == 0 {
                ops::save_config_key("last_cdp_port", state.cfg.last_cdp_port.to_string())
                    .and_then(|()| ops::save_config_key(key, val))
            } else {
                ops::save_config_key(key, val)
            };
            if let Err(e) = save_res {
                state.cfg = prev;
                state.set_transient_note(hwnd, e, true);
            } else {
                let msg = state
                    .tr("已保存，重启 UX 后生效", "Saved — restart UX to apply")
                    .to_string();
                state.set_transient_note(hwnd, msg, false);
            }
            DeferredAction::None
        }
    }
}

fn apply_selected_dir(hwnd: HWND, state: &mut AppState, dir: PathBuf) {
    if let Some(valid) = ops::resolve_league_dir(&dir) {
        let dir_str = valid.to_string_lossy().into_owned();
        state.cfg.last_league_dir = Some(dir_str.clone());
        if let Err(e) = ops::save_config_key("league_dir", dir_str) {
            state.set_transient_note(hwnd, e, true);
        } else {
            state.footer_note = None;
        }
        state.manual_selection = true;
        state.selected_dir = Some(valid);
        state.ambiguous = false;
        state.refresh_status_local();
        state.update_running_client(&ops::running_league_dirs());
    } else {
        let msg = state
            .tr("未找到有效的英雄联盟客户端", "No valid League client found")
            .to_string();
        state.set_transient_note(hwnd, msg, true);
    }
}

unsafe fn run_deferred(hwnd: HWND, action: DeferredAction, zh: bool) {
    match action {
        DeferredAction::None => {}
        DeferredAction::BrowseFolder => {
            if let Some(dir) = hexloom_host::browse_folder(hwnd, if zh {
                "请选择游戏根目录、Game 或 LeagueClient 文件夹"
            } else {
                "Select the game root, Game or LeagueClient folder"
            }) {
                let live = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !live.is_null() {
                    apply_selected_dir(hwnd, &mut *live, dir);
                }
            }
        }
        DeferredAction::ConfirmUninstall(dir) => {
            let msg_w = to_wide(if zh {
                "确定卸载吗？客户端会恢复原样。\n你的插件文件夹会被保留。"
            } else {
                "Uninstall? The client goes back to normal.\nYour plugins folder will be kept."
            });
            let cap_w = to_wide("HexLoom");
            if MessageBoxW(hwnd, msg_w.as_ptr(), cap_w.as_ptr(), MB_YESNO | MB_ICONWARNING)
                == IDYES
            {
                let live = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !live.is_null() {
                    let state = &mut *live;
                    match ops::uninstall(&dir, zh) {
                        Ok(_) => {
                            state.refresh_status_local();
                            let note = state.tr("已卸载", "Uninstalled").to_string();
                            state.set_transient_note(hwnd, note, false);
                        }
                        Err(e) => state.set_transient_note(hwnd, e, true),
                    }
                }
            }
        }
        DeferredAction::OpenPath(path) => {
            let res = ops::open_path_in_shell(&path);
            let live = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
            if !live.is_null() {
                let state = &mut *live;
                match res {
                    Ok(()) => {
                        let note = state.tr("已打开", "Opened").to_string();
                        state.set_transient_note(hwnd, note, false);
                    }
                    Err(e) => state.set_transient_note(hwnd, e, true),
                }
            }
        }
        DeferredAction::OpenUrl(url) => {
            if let Err(e) = ops::open_url_in_shell(url) {
                let live = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !live.is_null() {
                    (*live).set_transient_note(hwnd, e, true);
                }
            }
        }
    }
}

unsafe fn dropped_paths(drop: HDROP) -> Vec<PathBuf> {
    let count = DragQueryFileW(drop, u32::MAX, ptr::null_mut(), 0);
    let mut paths = Vec::new();
    for i in 0..count {
        let len = DragQueryFileW(drop, i, ptr::null_mut(), 0);
        let mut buf = vec![0; len as usize + 1];
        if len == 0 || DragQueryFileW(drop, i, buf.as_mut_ptr(), len + 1) != len {
            paths.clear();
            break;
        }
        paths.push(std::ffi::OsString::from_wide(&buf[..len as usize]).into());
    }
    DragFinish(drop);
    paths
}

// Modal dialogs pump messages. Do not hold an AppState borrow across MessageBoxW.
unsafe fn confirm_import(hwnd: HWND, result: std::io::Result<Import>, zh: bool) {
    let tr = |cn, en| if zh { cn } else { en };
    let title = to_wide(tr("HexLoom · 导入插件", "HexLoom · Import plugins"));
    let show = |text: &str, flags| MessageBoxW(hwnd, to_wide(text).as_ptr(), title.as_ptr(), flags);
    let plan = match result {
        Ok(plan) => plan,
        Err(e) => {
            let msg = tr(
                "无法导入，请检查插件入口、路径和大小。",
                "Check plugin entries, paths and size.",
            );
            show(&format!("{msg}\n{e}"), MB_OK | MB_ICONWARNING);
            return;
        }
    };
    let count = plan.count();
    let rows = plan.preview(zh);
    let pages = rows.chunks(12);
    let total = pages.len();
    for (i, page) in pages.enumerate() {
        let names = page.join("\n");
        let question = if count == 0 {
            tr(
                "均已存在，未导入。",
                "All items already exist. Nothing imported.",
            )
            .to_owned()
        } else if i + 1 < total {
            format!(
                "{} ({}/{total})",
                tr("继续查看？", "Review next page?"),
                i + 1
            )
        } else if zh {
            format!("导入 {count} 个插件？默认关闭，请仅启用可信插件。")
        } else {
            format!("Import {count} disabled plugins? Enable only plugins you trust.")
        };
        let flags = if count == 0 {
            MB_OK
        } else {
            MB_YESNO | MB_DEFBUTTON2
        };
        let answer = show(
            &format!("{names}\n\n{question}"),
            flags | MB_ICONINFORMATION,
        );
        if count > 0 && answer != IDYES {
            return;
        }
    }
    if count == 0 {
        return;
    }
    let done = plan.install();
    let msg = if zh {
        format!("已导入 {done}/{count} 个插件。请到客户端「HexLoom → 插件管理」中启用。")
    } else {
        format!(
            "Imported {done}/{count}. Enable them in the client under HexLoom → Manage plugins."
        )
    };
    show(
        &msg,
        MB_OK
            | if done == count {
                MB_ICONINFORMATION
            } else {
                MB_ICONWARNING
            },
    );
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
    match msg {
        WM_ERASEBKGND => 1,
        WM_DROPFILES => {
            let paths = dropped_paths(wparam as HDROP);
            if ptr.is_null() || paths.is_empty() {
                return 0;
            }
            DragAcceptFiles(hwnd, 0);
            let state = &mut *ptr;
            let inbox = state.import_inbox.clone();
            let reading = state.tr("正在读取插件…", "Reading plugins…");
            state.set_transient_note(hwnd, reading, false);
            InvalidateRect(hwnd, ptr::null(), 0);
            let target = hwnd as isize;
            std::thread::spawn(move || {
                let root = ops::resolve_data_paths(&ops::load_config()).0;
                let result = Import::prepare(root, paths);
                if let Ok(mut slot) = inbox.lock() {
                    *slot = Some(result);
                }
                PostMessageW(target as HWND, WM_IMPORT_READY, 0, 0);
            });
            0
        }
        WM_IMPORT_READY if !ptr.is_null() => {
            let result = (*ptr)
                .import_inbox
                .lock()
                .ok()
                .and_then(|mut slot| slot.take());
            (*ptr).footer_note = None;
            if let Some(plan) = result {
                confirm_import(hwnd, plan, (*ptr).cfg.lang_zh);
            }
            DragAcceptFiles(hwnd, 1);
            InvalidateRect(hwnd, ptr::null(), 0);
            0
        }
        // The activation click was aimed at the old target or action.
        WM_MOUSEACTIVATE if !ptr.is_null() && (lparam as u32 & 0xffff) == HTCLIENT => {
            let state = &mut *ptr;
            if !state.scanning
                && !state.restarting_ux
                && state.update_running_client(&ops::running_league_dirs())
            {
                InvalidateRect(hwnd, ptr::null(), 0);
                return MA_ACTIVATEANDEAT as LRESULT;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_ACTIVATEAPP if wparam != 0 && !ptr.is_null() => {
            let state = &mut *ptr;
            if !state.scanning && !state.restarting_ux {
                state.update_running_client(&ops::running_league_dirs());
                InvalidateRect(hwnd, ptr::null(), 0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_SCAN_DONE if !ptr.is_null() => {
            (*ptr).apply_scan_result(hwnd);
            InvalidateRect(hwnd, ptr::null(), 0);
            0
        }
        WM_RESTART_DONE if !ptr.is_null() => {
            (*ptr).apply_restart_result(hwnd);
            InvalidateRect(hwnd, ptr::null(), 0);
            0
        }
        WM_TIMER if !ptr.is_null() && wparam == TIMER_FEEDBACK_CLEAR => {
            KillTimer(hwnd, TIMER_FEEDBACK_CLEAR);
            if matches!((*ptr).footer_note, Some((_, false))) {
                (*ptr).footer_note = None;
                InvalidateRect(hwnd, ptr::null(), 0);
            }
            0
        }
        WM_TIMER if !ptr.is_null() && wparam == TIMER_SCAN_SPIN => {
            if (*ptr).scanning {
                (*ptr).spin_deg = ((*ptr).spin_deg + 12.0) % 360.0;
                InvalidateRect(hwnd, ptr::null(), 0);
            } else {
                KillTimer(hwnd, TIMER_SCAN_SPIN);
            }
            0
        }
        WM_SETTINGCHANGE if !ptr.is_null() => {
            (*ptr).animations_enabled = system_animations_enabled();
            0
        }
        WM_DPICHANGED if !ptr.is_null() => {
            let new_dpi = (wparam & 0xFFFF) as u32;
            (*ptr).dpi = new_dpi.max(96);
            if lparam != 0 {
                let suggested = &*(lparam as *const RECT);
                SetWindowPos(
                    hwnd,
                    ptr::null_mut(),
                    suggested.left,
                    suggested.top,
                    suggested.right - suggested.left,
                    suggested.bottom - suggested.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            InvalidateRect(hwnd, ptr::null(), 0);
            0
        }
        WM_KEYDOWN if !ptr.is_null() => {
            let vk = wparam as u16;
            if vk == VK_TAB {
                let shift = (GetKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0;
                (*ptr).cycle_focus(shift);
                InvalidateRect(hwnd, ptr::null(), 0);
                return 0;
            } else if vk == VK_SPACE || vk == VK_RETURN {
                // Ignore auto-repeated keydown events so holding Enter/Space never double-fires
                if (lparam & (1 << 30)) != 0 {
                    return 0;
                }
                let (action, zh) = {
                    let state = &mut *ptr;
                    let zh = state.cfg.lang_zh;
                    let action = if let Some(id) = state.focused {
                        handle_click_state(hwnd, state, id)
                    } else {
                        DeferredAction::None
                    };
                    (action, zh)
                };
                run_deferred(hwnd, action, zh);
                if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != 0 {
                    InvalidateRect(hwnd, ptr::null(), 0);
                }
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_PAINT if !ptr.is_null() => {
            paint(hwnd, &mut *ptr);
            0
        }
        WM_MOUSEMOVE if !ptr.is_null() => {
            let state = &mut *ptr;
            let px = (lparam as u32 & 0xFFFF) as i16 as i32;
            let py = ((lparam as u32 >> 16) & 0xFFFF) as i16 as i32;
            let hit = state.hit_test(px, py);
            SetCursor(LoadCursorW(
                ptr::null_mut(),
                if hit.is_some() { IDC_HAND } else { IDC_ARROW },
            ));
            if hit != state.hover {
                state.hover = hit;
                InvalidateRect(hwnd, ptr::null(), 0);
            }
            0
        }
        WM_LBUTTONDOWN if !ptr.is_null() => {
            let state = &mut *ptr;
            let px = (lparam as u32 & 0xFFFF) as i16 as i32;
            let py = ((lparam as u32 >> 16) & 0xFFFF) as i16 as i32;
            state.focused = None;
            state.pressed = state.hit_test(px, py);
            if state.pressed.is_some() {
                SetCapture(hwnd);
            }
            InvalidateRect(hwnd, ptr::null(), 0);
            0
        }
        WM_CAPTURECHANGED if !ptr.is_null() => {
            if (*ptr).pressed.is_some() {
                (*ptr).pressed = None;
                InvalidateRect(hwnd, ptr::null(), 0);
            }
            0
        }
        WM_LBUTTONUP if !ptr.is_null() => {
            let px = (lparam as u32 & 0xFFFF) as i16 as i32;
            let py = ((lparam as u32 >> 16) & 0xFFFF) as i16 as i32;
            // Take pressed_id and drop `&mut AppState` BEFORE ReleaseCapture(), because
            // ReleaseCapture() synchronously dispatches WM_CAPTURECHANGED.
            let pressed_id = (*ptr).pressed.take();
            ReleaseCapture();

            let live = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
            if live.is_null() {
                return 0;
            }

            let (action, zh) = {
                let state = &mut *live;
                let released_id = state.hit_test(px, py);
                let zh = state.cfg.lang_zh;
                // Only activate when press and release target the exact same control
                let action = match (pressed_id, released_id) {
                    (Some(p), Some(r)) if p == r => handle_click_state(hwnd, state, r),
                    _ => DeferredAction::None,
                };
                (action, zh)
            };

            run_deferred(hwnd, action, zh);

            if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != 0 {
                InvalidateRect(hwnd, ptr::null(), 0);
            }
            0
        }
        WM_NCDESTROY => {
            if !ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(ptr));
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn run_gui() {
    let _gdip = GdiPlusGuard::start();

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let com_hr = CoInitializeEx(ptr::null(), COINIT_APARTMENTTHREADED as u32);

        let hinstance = GetModuleHandleW(ptr::null());
        let class_name = to_wide("HexLoomWindowV4");
        let title = to_wide("HexLoom");

        let hicon_lg = LoadImageW(
            hinstance,
            APP_ICON_RES_ID,
            IMAGE_ICON,
            GetSystemMetrics(SM_CXICON),
            GetSystemMetrics(SM_CYICON),
            LR_DEFAULTCOLOR,
        );
        let hicon_sm = LoadImageW(
            hinstance,
            APP_ICON_RES_ID,
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_DEFAULTCOLOR,
        );

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: hicon_lg,
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: hicon_sm,
        };
        RegisterClassExW(&wc);

        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_VISIBLE;
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            style,
            100,
            100,
            LOGICAL_W,
            LOGICAL_H,
            ptr::null_mut(),
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        );
        if hwnd.is_null() {
            if !hicon_lg.is_null() {
                DestroyIcon(hicon_lg);
            }
            if !hicon_sm.is_null() {
                DestroyIcon(hicon_sm);
            }
            if com_hr >= 0 {
                CoUninitialize();
            }
            return;
        }

        let dpi = GetDpiForWindow(hwnd).max(96);
        let scale = dpi as f32 / 96.0;
        let mut wr = RECT {
            left: 0,
            top: 0,
            right: (LOGICAL_W as f32 * scale).round() as i32,
            bottom: (LOGICAL_H as f32 * scale).round() as i32,
        };
        let _ = AdjustWindowRectExForDpi(&mut wr, style, 0, 0, dpi);
        let win_w = wr.right - wr.left;
        let win_h = wr.bottom - wr.top;
        let mut work: RECT = std::mem::zeroed();
        let has_work = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            &mut work as *mut RECT as *mut c_void,
            0,
        ) != 0;
        let (x, y) = if has_work {
            let cx = work.left + ((work.right - work.left) - win_w) / 2;
            let cy = work.top + ((work.bottom - work.top) - win_h) / 2;
            (cx.max(work.left), cy.max(work.top))
        } else {
            (
                ((GetSystemMetrics(SM_CXSCREEN) - win_w) / 2).max(0),
                ((GetSystemMetrics(SM_CYSCREEN) - win_h) / 2).max(0),
            )
        };
        SetWindowPos(hwnd, ptr::null_mut(), x, y, win_w, win_h, SWP_NOZORDER);

        let mut state = Box::new(AppState::new(dpi));
        let corner: u32 = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            &corner as *const u32 as *const c_void,
            4,
        );

        state.spawn_background_scan(hwnd);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);

        DragAcceptFiles(hwnd, 1);
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if !hicon_lg.is_null() {
            DestroyIcon(hicon_lg);
        }
        if !hicon_sm.is_null() {
            DestroyIcon(hicon_sm);
        }
        if com_hr >= 0 {
            CoUninitialize();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_drop_reads_all_unicode_paths() {
        use windows_sys::Win32::System::Memory::{
            GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE,
        };
        let paths = "C:\\示例 文件.js\0D:\\themes.zip\0\0"
            .encode_utf16()
            .collect::<Vec<_>>();
        // Win32 DROPFILES header, followed by a double-NUL-terminated UTF-16 list.
        let header = [20_u32, 0, 0, 0, 1];
        unsafe {
            let drop = GlobalAlloc(GMEM_MOVEABLE, 20 + paths.len() * 2);
            let data = GlobalLock(drop).cast::<u8>();
            assert!(!data.is_null());
            ptr::copy_nonoverlapping(header.as_ptr().cast(), data, 20);
            ptr::copy_nonoverlapping(paths.as_ptr().cast(), data.add(20), paths.len() * 2);
            GlobalUnlock(drop);
            assert_eq!(
                dropped_paths(drop),
                [
                    PathBuf::from(r"C:\示例 文件.js"),
                    PathBuf::from(r"D:\themes.zip")
                ]
            );
        }
    }

    #[test]
    fn switching_back_follows_the_live_client_until_a_manual_choice() {
        let mut state = AppState::new(96);
        let old = std::env::temp_dir().join("hexloom-old-client");
        let live = std::env::temp_dir().join("hexloom-live-client");
        state.selected_dir = Some(old.clone());
        state.pressed = Some(HitId::MainAction);
        assert!(state.update_running_client(std::slice::from_ref(&live)));
        assert!(state.pressed.is_none());
        assert!(!state.update_running_client(std::slice::from_ref(&live)));
        assert_eq!(state.selected_dir.as_ref(), Some(&live));
        assert!(state.client_running);

        assert!(state.update_running_client(&[old.clone(), live.clone()]));
        assert!(state.ambiguous && state.selected_dir.is_none());
        assert!(state.update_running_client(std::slice::from_ref(&live)));
        state.update_running_client(&[]);
        assert!(!state.client_running);
        state.selected_dir = Some(old.clone());
        state.manual_selection = true;
        assert!(!state.update_running_client(&[live]));
        assert_eq!(state.selected_dir.as_ref(), Some(&old));
        assert!(!state.client_running);
        assert!(!state.update_running_client(&[old]));
        assert!(state.client_running);
    }
}
