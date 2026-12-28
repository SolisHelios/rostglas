// Wegwerf-Probe: Läuft „Fenster fließt ins Symbol“ auf schwacher Grafik flüssig?
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod genie;

use std::ffi::c_void;
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::core::{w, Interface, Result, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, BOOL, COLORREF, E_ABORT, E_FAIL, E_INVALIDARG, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap1, ID2D1DeviceContext, ID2D1Factory1, D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
    D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_INTERPOLATION_MODE_LINEAR,
};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dwm::{
    DwmFlush, DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
    DWMWA_TRANSITIONS_FORCEDISABLED,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice1, IDXGIFactory2, IDXGISurface, IDXGISwapChain1, DXGI_PRESENT, DXGI_SCALING_STRETCH,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateSolidBrush, DeleteDC, DeleteObject,
    EndPaint, FillRect, GdiFlush, SelectObject, SetBkMode, TextOutW, UpdateWindow, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, PAINTSTRUCT, TRANSPARENT,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_SPACE};
use windows::Win32::UI::WindowsAndMessaging::*;

const DAUER_MS: f32 = 400.0;
const LAEUFE: usize = 5;
// Steht nicht bei den anderen Werten in der Bibliothek, darum selbst.
const PW_GANZER_INHALT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2); // PW_RENDERFULLCONTENT

struct Lauf {
    /// Zeitpunkte der Bilder der Bewegung in ms.
    zeiten: Vec<f64>,
    foto_ms: f64,
    erstes_ms: f64,
    /// Solange steht das erste Bild, während Windows das Fenster minimiert.
    minimieren_ms: f64,
}

/// (Bilder pro Sekunde, längster Abstand in ms, Abstände über 25 ms); Pausen zwischen Läufen zählen nicht.
fn auswerten(laeufe: &[&[f64]]) -> (f64, f64, usize) {
    let abstaende: Vec<f64> = laeufe.iter().flat_map(|l| l.windows(2).map(|p| p[1] - p[0])).collect();
    let summe: f64 = abstaende.iter().sum();
    let bps = if summe > 0.0 { abstaende.len() as f64 * 1000.0 / summe } else { 0.0 };
    let laengster = abstaende.iter().copied().fold(0.0, f64::max);
    (bps, laengster, abstaende.iter().filter(|&&a| a > 25.0).count())
}

fn bericht(name: &str, laeufe: &[Lauf], hinein: bool) -> String {
    let zeiten: Vec<&[f64]> = laeufe.iter().map(|l| l.zeiten.as_slice()).collect();
    let (bps, laengster, ueber) = auswerten(&zeiten);
    let mittel = |f: fn(&Lauf) -> f64| laeufe.iter().map(f).sum::<f64>() / laeufe.len().max(1) as f64;
    let mut text = format!(
        "\n{name}\n  Bilder pro Sekunde (Schnitt): {bps:.1}\n  längster Abstand zwischen zwei Bildern: {laengster:.1} ms\n  \
         Abstände über 25 ms: {ueber}\n  Auslösen bis erstes Bild: {:.1} ms\n",
        mittel(|l| l.erstes_ms)
    );
    if hinein {
        text += &format!(
            "  Foto des Fensters: {:.1} ms\n  erstes Bild steht beim Minimieren: {:.1} ms\n",
            mittel(|l| l.foto_ms),
            mittel(|l| l.minimieren_ms)
        );
    } else {
        text += "  Foto des Fensters: keins (Bild vom Hineinfließen)\n";
    }
    text
}

fn ms_seit(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

/// Foto des ganzen Fensters. `nutzen` bekommt die BGRA-Pixel (Zeilen von oben) und das
/// Rechteck dazu; die zweite Rückgabe ist die Dauer von PrintWindow in ms.
unsafe fn foto<T>(hwnd: HWND, nutzen: impl FnOnce(&[u8], RECT) -> Result<T>) -> Result<(T, f64)> {
    let ganz = rechteck(hwnd)?;
    let (b, h) = (ganz.right - ganz.left, ganz.bottom - ganz.top);
    if b <= 0 || h <= 0 {
        return Err(E_FAIL.into());
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: b,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let dc = CreateCompatibleDC(None);
    let mut bits: *mut c_void = std::ptr::null_mut();
    let bmp = match CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0) {
        Ok(bmp) => bmp,
        Err(e) => {
            let _ = DeleteDC(dc);
            return Err(e);
        }
    };
    let alt = SelectObject(dc, bmp);
    let start = Instant::now();
    let ok = PrintWindow(hwnd, dc, PW_GANZER_INHALT).as_bool();
    let _ = GdiFlush();
    let ms = ms_seit(start);
    let ergebnis = if ok {
        nutzen(std::slice::from_raw_parts(bits as *const u8, b as usize * h as usize * 4), ganz)
    } else {
        Err(E_FAIL.into())
    };
    SelectObject(dc, alt);
    let _ = DeleteObject(bmp);
    let _ = DeleteDC(dc);
    Ok((ergebnis?, ms))
}

unsafe fn rechteck(hwnd: HWND) -> Result<RECT> {
    let mut r = RECT::default();
    GetWindowRect(hwnd, &mut r)?;
    Ok(r)
}

/// Ohne die unsichtbaren Ziehränder, die GetWindowRect mitzählt.
unsafe fn sichtbarer_rahmen(hwnd: HWND) -> Result<RECT> {
    let mut r = RECT::default();
    DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as *mut c_void, size_of::<RECT>() as u32)?;
    Ok(r)
}

unsafe fn arbeitsbereich() -> Result<RECT> {
    let mut r = RECT::default();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut RECT as *mut c_void), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))?;
    Ok(r)
}

/// Verarbeitet `ms` lang Nachrichten. Fehler, wenn inzwischen das Fenster geschlossen wurde.
unsafe fn warten(ms: u64) -> Result<()> {
    let ende = Instant::now() + Duration::from_millis(ms);
    let mut msg = MSG::default();
    while Instant::now() < ende {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            if msg.message == WM_QUIT {
                return Err(windows::core::Error::new(E_ABORT, "Abgebrochen"));
            }
            DispatchMessageW(&msg);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

unsafe extern "system" fn fenster_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            malen(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Für Symbol und Overlay: nie den Fokus nehmen.
unsafe extern "system" fn neben_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Text und Farbflächen, damit man die Verformung sieht.
unsafe fn malen(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(hwnd, &mut ps);
    let mut r = RECT::default();
    let _ = GetClientRect(hwnd, &mut r);
    let schrift = CreateFontW(28, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, w!("Segoe UI"));
    let alt = SelectObject(dc, schrift);
    SetBkMode(dc, TRANSPARENT);
    let zeilen = [
        "Leertaste oder Klick auf das blaue Symbol unten: Fenster fließt hinein, nochmal: heraus.",
        "Esc beendet alles.",
        "Franz jagt im komplett verwahrlosten Taxi quer durch Bayern. 0123456789",
        "Gerade Linien und kleine Schrift zeigen, ob beim Fließen etwas ruckelt oder stuft.",
    ];
    for (i, zeile) in zeilen.iter().enumerate() {
        let text: Vec<u16> = zeile.encode_utf16().collect();
        let _ = TextOutW(dc, 30, 25 + 42 * i as i32, &text);
    }
    // Farben als 0x00BBGGRR.
    let farben = [0x003C4CE7u32, 0x00129CF3, 0x000FC4F1, 0x0071CC2E, 0x00DB9834, 0x00B6599B];
    let schritt = (r.right - 30) / farben.len() as i32;
    for (i, &farbe) in farben.iter().enumerate() {
        let x = 30 + schritt * i as i32;
        let flaeche = RECT { left: x, top: 220, right: x + schritt - 30, bottom: r.bottom - 30 };
        let pinsel = CreateSolidBrush(COLORREF(farbe));
        FillRect(dc, &flaeche, pinsel);
        let _ = DeleteObject(pinsel);
    }
    SelectObject(dc, alt);
    let _ = DeleteObject(schrift);
    let _ = EndPaint(hwnd, &ps);
}

unsafe fn fenster_anlegen(
    klasse: PCWSTR,
    proc: WNDPROC,
    farbe: u32,
    ex: WINDOW_EX_STYLE,
    stil: WINDOW_STYLE,
    r: RECT,
) -> Result<HWND> {
    let instanz: HINSTANCE = GetModuleHandleW(None)?.into();
    let wc = WNDCLASSW {
        lpfnWndProc: proc,
        hInstance: instanz,
        lpszClassName: klasse,
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        hbrBackground: CreateSolidBrush(COLORREF(farbe)),
        ..Default::default()
    };
    if RegisterClassW(&wc) == 0 {
        return Err(windows::core::Error::from_win32());
    }
    CreateWindowExW(
        ex,
        klasse,
        w!("Fließen-Probe"),
        stil,
        r.left,
        r.top,
        r.right - r.left,
        r.bottom - r.top,
        None,
        None,
        instanz,
        None,
    )
}

struct Probe {
    fenster: HWND,
    symbol: HWND,
    overlay: HWND,
    breite: i32,
    hoehe: i32,
    dc: ID2D1DeviceContext,
    kette: IDXGISwapChain1,
    /// Müssen leben, solange das Overlay etwas zeigen soll.
    _komposition: (IDCompositionDevice, IDCompositionTarget, IDCompositionVisual),
    /// Foto und Platz des minimierten Fensters für den Weg heraus.
    gemerkt: Option<(ID2D1Bitmap1, RECT)>,
}

impl Drop for Probe {
    // Auch nach einem Fehler darf kein Overlay stehen bleiben (etwa hinter der Fehlermeldung).
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.overlay);
        }
    }
}

impl Probe {
    unsafe fn neu() -> Result<Self> {
        // shortcut: nur der Hauptbildschirm; mit zweitem Monitor das Overlay je Monitor anlegen.
        let (breite, hoehe) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let arbeit = arbeitsbereich()?;

        let (x, y) = ((arbeit.left + arbeit.right - 1200) / 2, (arbeit.top + arbeit.bottom - 800) / 2);
        let fenster = fenster_anlegen(
            w!("FliessenFenster"),
            Some(fenster_proc),
            0x00FFFFFF,
            WINDOW_EX_STYLE(0),
            WS_OVERLAPPEDWINDOW,
            RECT { left: x, top: y, right: x + 1200, bottom: y + 800 },
        )?;
        // Windows' eigene Animation nur für dieses Fenster aus, keine Systemeinstellung.
        let an = BOOL(1);
        DwmSetWindowAttribute(
            fenster,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            &an as *const BOOL as *const c_void,
            size_of::<BOOL>() as u32,
        )?;

        let x = (breite - 48) / 2;
        let symbol = fenster_anlegen(
            w!("FliessenSymbol"),
            Some(neben_proc),
            0x00E08020,
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            WS_POPUP,
            RECT { left: x, top: arbeit.bottom - 56, right: x + 48, bottom: arbeit.bottom - 8 },
        )?;

        // WS_EX_LAYERED dazu: erst damit gehen Klicks auch zu fremden Programmen durch.
        let overlay = fenster_anlegen(
            w!("FliessenOverlay"),
            Some(neben_proc),
            0,
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED
                | WS_EX_NOREDIRECTIONBITMAP,
            WS_POPUP,
            RECT { left: 0, top: 0, right: breite, bottom: hoehe },
        )?;
        let _ = SetLayeredWindowAttributes(overlay, COLORREF(0), 255, LWA_ALPHA);

        let mut geraet: Option<ID3D11Device> = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            None,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut geraet),
            None,
            None,
        )?;
        let geraet = geraet.ok_or(windows::core::Error::from(E_FAIL))?;
        let dxgi: IDXGIDevice1 = geraet.cast()?;
        // Höchstens ein Bild Vorlauf, sonst sind die gemessenen Abstände geschönt.
        dxgi.SetMaximumFrameLatency(1)?;
        let fabrik: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: breite as u32,
            Height: hoehe as u32,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            ..Default::default()
        };
        let kette = fabrik.CreateSwapChainForComposition(&geraet, &desc, None)?;

        let d2d: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dc = d2d.CreateDevice(&dxgi)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
        let flaeche: IDXGISurface = kette.GetBuffer(0)?;
        let eigenschaften = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        let ziel = dc.CreateBitmapFromDxgiSurface(&flaeche, Some(&eigenschaften))?;
        dc.SetTarget(&ziel);

        let komposition: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
        let target = komposition.CreateTargetForHwnd(overlay, true)?;
        let visual = komposition.CreateVisual()?;
        visual.SetContent(&kette)?;
        target.SetRoot(&visual)?;
        komposition.Commit()?;

        let _ = ShowWindow(fenster, SW_SHOWNORMAL);
        let _ = UpdateWindow(fenster);
        let _ = ShowWindow(symbol, SW_SHOWNOACTIVATE);
        let _ = SetForegroundWindow(fenster);

        Ok(Self {
            fenster,
            symbol,
            overlay,
            breite,
            hoehe,
            dc,
            kette,
            _komposition: (komposition, target, visual),
            gemerkt: None,
        })
    }

    /// Schneidet den sichtbaren Rahmen aus dem Foto und lädt ihn in die Grafik.
    unsafe fn hochladen(&self, pixel: &[u8], ganz: RECT, rahmen: RECT) -> Result<ID2D1Bitmap1> {
        let (breite, hoehe) = (ganz.right - ganz.left, ganz.bottom - ganz.top);
        let x = (rahmen.left - ganz.left).clamp(0, breite - 1);
        let y = (rahmen.top - ganz.top).clamp(0, hoehe - 1);
        let groesse = D2D_SIZE_U {
            width: (rahmen.right - rahmen.left).clamp(1, breite - x) as u32,
            height: (rahmen.bottom - rahmen.top).clamp(1, hoehe - y) as u32,
        };
        let eigenschaften = D2D1_BITMAP_PROPERTIES1 {
            // PrintWindow lässt den Alphakanal bei GDI-Flächen leer.
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            ..Default::default()
        };
        let ab = pixel[(y as usize * breite as usize + x as usize) * 4..].as_ptr();
        self.dc.CreateBitmap(groesse, Some(ab.cast()), breite as u32 * 4, &eigenschaften)
    }

    /// Ein Bild des Effekts: `t` 0 = am Platz des Fensters, 1 = im Symbol.
    unsafe fn bild(&self, foto: &ID2D1Bitmap1, von: RECT, zu: RECT, t: f32, deckkraft: f32) -> Result<()> {
        let (b, h) = ((von.right - von.left) as f32, (von.bottom - von.top) as f32);
        self.dc.BeginDraw();
        self.dc.Clear(None);
        let mut gezeichnet = Ok(());
        if deckkraft > 0.0 && t > 0.0 {
            let zeilen = genie::genie_strips(von, zu, t, genie::strips_for(von.bottom - von.top));
            gezeichnet = genie::draw_genie(&self.dc, foto, b, h, deckkraft, &zeilen);
        } else if deckkraft > 0.0 {
            let dort = D2D_RECT_F {
                left: von.left as f32,
                top: von.top as f32,
                right: von.right as f32,
                bottom: von.bottom as f32,
            };
            self.dc.DrawBitmap(foto, Some(&dort), deckkraft, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
        }
        self.dc.EndDraw(None, None)?;
        gezeichnet?;
        self.kette.Present(1, DXGI_PRESENT(0)).ok()
    }

    /// Erst zeichnen, dann zeigen, damit nie ein altes Bild aufblitzt.
    unsafe fn overlay_zeigen(&self) -> Result<()> {
        SetWindowPos(self.overlay, HWND_TOPMOST, 0, 0, self.breite, self.hoehe, SWP_NOACTIVATE | SWP_SHOWWINDOW)?;
        DwmFlush()
    }

    /// Die 400 ms Bewegung. Fortschritt nach Uhr, nicht nach Bildnummer.
    unsafe fn ablauf(&self, foto: &ID2D1Bitmap1, von: RECT, zu: RECT, heraus: bool) -> Result<Vec<f64>> {
        let start = Instant::now();
        let mut zeiten = Vec::new();
        loop {
            let p = (start.elapsed().as_secs_f32() * 1000.0 / DAUER_MS).min(1.0);
            let t = if heraus { 1.0 - p } else { p };
            self.bild(foto, von, zu, t, genie::picture_opacity(t, 0.0))?;
            zeiten.push(ms_seit(start));
            if p >= 1.0 {
                return Ok(zeiten);
            }
        }
    }

    unsafe fn hinein(&mut self) -> Result<Lauf> {
        let ausgeloest = Instant::now();
        let von = sichtbarer_rahmen(self.fenster)?;
        let zu = rechteck(self.symbol)?;
        let (bild, foto_ms) = foto(self.fenster, |pixel, ganz| self.hochladen(pixel, ganz, von))?;
        self.bild(&bild, von, zu, 0.0, 1.0)?;
        self.overlay_zeigen()?;
        let erstes_ms = ms_seit(ausgeloest);
        let vorher = Instant::now();
        // Ohne Aktivierungswechsel: so kommen Leertaste und Esc weiter hier an.
        let _ = ShowWindow(self.fenster, SW_SHOWMINNOACTIVE);
        let minimieren_ms = ms_seit(vorher);
        let zeiten = self.ablauf(&bild, von, zu, false)?;
        let _ = ShowWindow(self.overlay, SW_HIDE);
        self.gemerkt = Some((bild, von));
        Ok(Lauf { zeiten, foto_ms, erstes_ms, minimieren_ms })
    }

    unsafe fn heraus(&mut self) -> Result<Lauf> {
        let ausgeloest = Instant::now();
        let mut lauf = Lauf { zeiten: Vec::new(), foto_ms: 0.0, erstes_ms: 0.0, minimieren_ms: 0.0 };
        // Über die Titelleiste minimiert: es gibt kein Foto, also ohne Effekt zurück.
        let Some((bild, von)) = self.gemerkt.take() else {
            let _ = ShowWindow(self.fenster, SW_RESTORE);
            return Ok(lauf);
        };
        let zu = rechteck(self.symbol)?;
        self.bild(&bild, von, zu, 1.0, 0.0)?;
        self.overlay_zeigen()?;
        lauf.erstes_ms = ms_seit(ausgeloest);
        lauf.zeiten = self.ablauf(&bild, von, zu, true)?;
        let _ = ShowWindow(self.fenster, SW_RESTORE);
        let _ = UpdateWindow(self.fenster);
        let zurueck = Instant::now();
        loop {
            let seit = zurueck.elapsed().as_secs_f32() * 1000.0;
            self.bild(&bild, von, zu, 0.0, genie::picture_opacity(0.0, seit))?;
            if seit >= genie::RESTORE_LINGER_MS {
                break;
            }
        }
        let _ = ShowWindow(self.overlay, SW_HIDE);
        Ok(lauf)
    }

    unsafe fn bedienen(&mut self) -> Result<()> {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            // Minimiert kommen Tasten als WM_SYSKEYDOWN an.
            let taste = msg.message == WM_KEYDOWN || msg.message == WM_SYSKEYDOWN;
            if taste && msg.wParam.0 == VK_ESCAPE.0 as usize {
                break;
            }
            // Bit 30: Wiederholung durch Gedrückthalten.
            let leer = taste && msg.wParam.0 == VK_SPACE.0 as usize && msg.lParam.0 & (1 << 30) == 0;
            let klick = msg.hwnd == self.symbol && msg.message == WM_LBUTTONUP;
            if leer || klick {
                if IsIconic(self.fenster).as_bool() {
                    self.heraus()?;
                } else {
                    self.hinein()?;
                }
                continue;
            }
            // Kein TranslateMessage: sonst piept die Leertaste oder öffnet das Systemmenü.
            DispatchMessageW(&msg);
        }
        Ok(())
    }

    unsafe fn messen(&mut self) -> Result<String> {
        let arbeit = arbeitsbereich()?;
        let klein = rechteck(self.fenster)?;
        let mut text = format!(
            "Fließen-Probe: Bildschirm {}x{}, Dauer {DAUER_MS} ms, je {LAEUFE} Läufe\n",
            self.breite, self.hoehe
        );
        for (name, r) in [("1200x800", klein), ("Arbeitsbereich", arbeit)] {
            let (b, h) = (r.right - r.left, r.bottom - r.top);
            SetWindowPos(self.fenster, None, r.left, r.top, b, h, SWP_NOZORDER)?;
            let (mut hin, mut her) = (Vec::new(), Vec::new());
            for _ in 0..LAEUFE {
                warten(600)?;
                hin.push(self.hinein()?);
                warten(600)?;
                her.push(self.heraus()?);
            }
            text += &bericht(&format!("{name} ({b}x{h}), hinein"), &hin, true);
            text += &bericht(&format!("{name} ({b}x{h}), heraus"), &her, false);
        }
        Ok(text)
    }
}

unsafe extern "system" fn sammeln(hwnd: HWND, liste: LPARAM) -> BOOL {
    (*(liste.0 as *mut Vec<HWND>)).push(hwnd);
    true.into()
}

/// Nur der Programmname, nie Fenstertitel.
unsafe fn programmname(pid: u32) -> String {
    let mut name = [0u16; 1024];
    let mut laenge = name.len() as u32;
    if let Ok(prozess) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
        let ok = QueryFullProcessImageNameW(prozess, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut laenge);
        let _ = CloseHandle(prozess);
        if ok.is_ok() {
            let pfad = String::from_utf16_lossy(&name[..laenge as usize]);
            return pfad.rsplit('\\').next().unwrap_or_default().to_string();
        }
    }
    "unbekannt".into()
}

unsafe fn fotos_messen() -> Result<String> {
    let mut fenster: Vec<HWND> = Vec::new();
    EnumWindows(Some(sammeln), LPARAM(&mut fenster as *mut Vec<HWND> as isize))?;
    let mut text = String::from("Foto mit PrintWindow (PW_RENDERFULLCONTENT)\n");
    for hwnd in fenster {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let mut verdeckt = 0u32;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut verdeckt as *mut u32 as *mut c_void, 4);
        // Nur sichtbare normale Fenster anderer; hängende würden PrintWindow blockieren.
        if !IsWindowVisible(hwnd).as_bool()
            || IsIconic(hwnd).as_bool()
            || IsHungAppWindow(hwnd).as_bool()
            || GetWindowTextLengthW(hwnd) == 0
            || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0
            || GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.is_invalid())
            || verdeckt != 0
            || pid == GetCurrentProcessId()
        {
            continue;
        }
        let Ok(r) = rechteck(hwnd) else { continue };
        let dauer = match foto(hwnd, |_, _| Ok(())) {
            Ok((_, ms)) => format!("{ms:.1} ms"),
            Err(_) => "fehlgeschlagen".into(),
        };
        text += &format!("{}  {}x{}  {dauer}\n", programmname(pid), r.right - r.left, r.bottom - r.top);
    }
    Ok(text)
}

unsafe fn laufen(modus: &str, datei: Option<&Path>) -> Result<()> {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
    let text = match (modus, datei) {
        ("", None) => return Probe::neu()?.bedienen(),
        ("--messen", Some(_)) => Probe::neu()?.messen()?,
        ("--foto", Some(_)) => fotos_messen()?,
        _ => return Err(windows::core::Error::new(E_INVALIDARG, "Aufruf: fliessen.exe [--messen|--foto <Datei>]")),
    };
    if let Some(datei) = datei {
        std::fs::write(datei, text)?;
    }
    Ok(())
}

fn main() {
    let mut angaben = std::env::args_os().skip(1);
    let modus = angaben.next().unwrap_or_default();
    let datei = angaben.next().map(PathBuf::from);
    if let Err(e) = unsafe { laufen(&modus.to_string_lossy(), datei.as_deref()) } {
        match datei {
            // Unbeaufsichtigt: keine Meldung, die auf einen Klick wartet.
            Some(datei) => {
                let _ = std::fs::write(datei, format!("Fehler: {e}\n"));
            }
            None => unsafe {
                MessageBoxW(None, &HSTRING::from(e.to_string()), w!("Fließen-Probe"), MB_OK | MB_ICONERROR);
            },
        }
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abstaende_zaehlen_nur_innerhalb_eines_laufs() {
        let (bps, laengster, ueber) = auswerten(&[&[0.0, 16.0, 32.0, 72.0], &[1000.0, 1016.0]]);
        assert!((bps - 4000.0 / 88.0).abs() < 0.001);
        assert_eq!((laengster, ueber), (40.0, 1));
        assert_eq!(auswerten(&[]), (0.0, 0.0, 0));
    }
}
