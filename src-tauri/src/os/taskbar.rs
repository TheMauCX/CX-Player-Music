//! Integración con la barra de tareas de Windows:
//! - Botones ⏮ ⏯ ⏭ en la vista previa del icono (`ITaskbarList3::ThumbBarAddButtons`); el de
//!   reproducir/pausar cambia de icono según el estado.
//! - Tareas en el menú del clic derecho (jump list): lanzan el ejecutable con `--cx-toggle`,
//!   `--cx-next` o `--cx-prev`, que la instancia única reenvía a la instancia en marcha.
//!
//! En otros sistemas todo es un no-op salvo el análisis de argumentos.

use std::sync::OnceLock;

use tauri::{AppHandle, Listener, Manager, Runtime, WebviewWindow};

/// Argumentos de las tareas del menú del clic derecho.
pub const ARG_TOGGLE: &str = "--cx-toggle";
pub const ARG_NEXT: &str = "--cx-next";
pub const ARG_PREV: &str = "--cx-prev";

/// Identidad de la app en Windows (AppUserModelID). Debe coincidir con `identifier` de
/// `tauri.conf.json`, que es el que el instalador NSIS pone a los accesos directos: así la
/// ventana, el icono anclado y el jump list son el mismo elemento de la barra de tareas.
pub const APP_USER_MODEL_ID: &str = "com.maucx.cxplayer";

/// Declara la identidad del proceso. Llamar al principio, antes de crear ventanas.
pub fn set_app_user_model_id() {
    platform::set_app_user_model_id();
}

/// Acción multimedia pedida desde la barra de tareas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaAction {
    Toggle,
    Next,
    Prev,
}

/// Acción pedida por argumentos de línea de comandos (tareas del jump list).
pub fn media_action_from_args(argv: &[String]) -> Option<MediaAction> {
    argv.iter().skip(1).find_map(|a| match a.as_str() {
        ARG_TOGGLE => Some(MediaAction::Toggle),
        ARG_NEXT => Some(MediaAction::Next),
        ARG_PREV => Some(MediaAction::Prev),
        _ => None,
    })
}

type Dispatcher = Box<dyn Fn(MediaAction) + Send + Sync>;
static DISPATCH: OnceLock<Dispatcher> = OnceLock::new();

/// Ejecuta la acción con los mismos comandos que el menú de la bandeja.
pub fn run_action<R: Runtime>(app: &AppHandle<R>, action: MediaAction) {
    let state = app.state::<crate::state::AppState>();
    let _ = match action {
        MediaAction::Toggle => crate::commands::player_toggle(app.clone(), state).map(|_| ()),
        MediaAction::Next => crate::commands::player_next(app.clone(), state).map(|_| ()),
        MediaAction::Prev => crate::commands::player_prev(app.clone(), state).map(|_| ()),
    };
}

/// Configura botones, jump list y seguimiento del estado. Llamar desde `setup` (hilo principal).
pub fn setup<R: Runtime>(app: &AppHandle<R>) {
    let handle = app.clone();
    let _ = DISPATCH.set(Box::new(move |action| {
        // Fuera del procedimiento de ventana: los comandos bloquean el motor y emiten eventos.
        let app = handle.clone();
        std::thread::spawn(move || run_action(&app, action));
    }));

    if let Some(window) = app.get_webview_window(crate::os::light_tray::MAIN_LABEL) {
        install_on_window(&window);
    }
    platform::build_jump_list();

    let handle = app.clone();
    app.listen("player://state", move |event| {
        if let Ok(evt) = serde_json::from_str::<crate::state::PlayerStateEvent>(event.payload()) {
            let playing = evt.status == crate::state::PlayerStatus::Playing;
            if platform::set_playing(playing) {
                let _ = handle.run_on_main_thread(platform::refresh_play_button);
            }
        }
    });
}

/// Añade los botones a la ventana (también tras recrearla al volver de la bandeja).
/// Debe llamarse en el hilo dueño de la ventana (el principal).
pub fn install_on_window<R: Runtime>(window: &WebviewWindow<R>) {
    #[cfg(windows)]
    if let Ok(hwnd) = window.hwnd() {
        platform::install(hwnd.0 as isize);
    }
    #[cfg(not(windows))]
    let _ = window;
}

// ---------------------------------------------------------------------------
// Iconos dibujados en código (sin recursos): glifos con suavizado 4×4
// ---------------------------------------------------------------------------

/// Glifo de un botón.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Play,
    Pause,
    Next,
    Prev,
}

fn inside_triangle(p: (f32, f32), a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
    let edge = |p0: (f32, f32), p1: (f32, f32)| {
        (p1.0 - p0.0) * (p.1 - p0.1) - (p1.1 - p0.1) * (p.0 - p0.0)
    };
    let (e0, e1, e2) = (edge(a, b), edge(b, c), edge(c, a));
    (e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0) || (e0 <= 0.0 && e1 <= 0.0 && e2 <= 0.0)
}

fn inside_rect(p: (f32, f32), x0: f32, x1: f32) -> bool {
    p.0 >= x0 && p.0 <= x1 && p.1 >= 0.18 && p.1 <= 0.82
}

fn glyph_covers(glyph: Glyph, p: (f32, f32)) -> bool {
    let (top, bottom) = (0.18, 0.82);
    match glyph {
        Glyph::Play => inside_triangle(p, (0.28, top), (0.28, bottom), (0.82, 0.5)),
        Glyph::Pause => inside_rect(p, 0.24, 0.42) || inside_rect(p, 0.58, 0.76),
        Glyph::Next => {
            inside_triangle(p, (0.18, top), (0.18, bottom), (0.66, 0.5))
                || inside_rect(p, 0.68, 0.82)
        }
        Glyph::Prev => {
            inside_triangle(p, (0.82, top), (0.82, bottom), (0.34, 0.5))
                || inside_rect(p, 0.18, 0.32)
        }
    }
}

/// Píxeles BGRA premultiplicados (`size × size`, fila superior primero) del glifo en `rgb`.
pub fn render_glyph(glyph: Glyph, size: usize, rgb: (u8, u8, u8)) -> Vec<u32> {
    const SS: usize = 4;
    let mut out = Vec::with_capacity(size * size);
    for y in 0..size {
        for x in 0..size {
            let mut hits = 0;
            for sy in 0..SS {
                for sx in 0..SS {
                    let p = (
                        (x as f32 + (sx as f32 + 0.5) / SS as f32) / size as f32,
                        (y as f32 + (sy as f32 + 0.5) / SS as f32) / size as f32,
                    );
                    if glyph_covers(glyph, p) {
                        hits += 1;
                    }
                }
            }
            let a = (hits * 255 / (SS * SS)) as u32;
            let pm = |c: u8| c as u32 * a / 255;
            out.push((a << 24) | (pm(rgb.0) << 16) | (pm(rgb.1) << 8) | pm(rgb.2));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Windows
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod platform {
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    use std::sync::OnceLock;

    use windows::core::{Interface, PCWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
    use windows::Win32::Storage::EnhancedStorage::PKEY_Title;
    use windows::Win32::System::Com::StructuredStorage::{
        PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    use windows::Win32::System::Variant::VT_LPWSTR;
    use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection};
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::Win32::UI::Shell::{
        DefSubclassProc, DestinationList, EnumerableObjectCollection, ICustomDestinationList,
        IShellLinkW, ITaskbarList3, SHStrDupW, SetCurrentProcessExplicitAppUserModelID,
        SetWindowSubclass, ShellLink, TaskbarList, THBF_ENABLED, THBN_CLICKED, THB_FLAGS, THB_ICON,
        THB_TOOLTIP, THUMBBUTTON,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateIconIndirect, GetSystemMetrics, RegisterWindowMessageW, HICON, ICONINFO, SM_CXSMICON,
        WM_COMMAND,
    };

    use super::{
        render_glyph, Glyph, MediaAction, APP_USER_MODEL_ID, ARG_NEXT, ARG_PREV, ARG_TOGGLE,
        DISPATCH,
    };

    const ID_PREV: u32 = 1;
    const ID_TOGGLE: u32 = 2;
    const ID_NEXT: u32 = 3;
    const SUBCLASS_ID: usize = 0xC0A7;

    /// Ventana con botones (HWND como entero; 0 = ninguna).
    static BUTTON_HWND: AtomicIsize = AtomicIsize::new(0);
    static PLAYING: AtomicBool = AtomicBool::new(false);

    struct Icons {
        play: isize,
        pause: isize,
        next: isize,
        prev: isize,
    }
    static ICONS: OnceLock<Option<Icons>> = OnceLock::new();

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Tema claro de Windows: glifos oscuros; tema oscuro: glifos blancos.
    fn system_uses_light_theme() -> bool {
        let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
        let value = wide("SystemUsesLightTheme");
        let mut data: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        let res = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                PCWSTR(key.as_ptr()),
                PCWSTR(value.as_ptr()),
                RRF_RT_REG_DWORD,
                None,
                Some(&mut data as *mut u32 as *mut _),
                Some(&mut size),
            )
        };
        res.is_ok() && data == 1
    }

    fn make_icon(glyph: Glyph, size: usize, rgb: (u8, u8, u8)) -> Option<isize> {
        let pixels = render_glyph(glyph, size, rgb);
        unsafe {
            let color = CreateBitmap(
                size as i32,
                size as i32,
                1,
                32,
                Some(pixels.as_ptr() as *const _),
            );
            let mask = CreateBitmap(size as i32, size as i32, 1, 1, None);
            let info = ICONINFO {
                fIcon: true.into(),
                xHotspot: 0,
                yHotspot: 0,
                hbmMask: mask,
                hbmColor: color,
            };
            let icon = CreateIconIndirect(&info);
            let _ = DeleteObject(color.into());
            let _ = DeleteObject(mask.into());
            icon.ok().map(|h| h.0 as isize)
        }
    }

    fn icons() -> Option<&'static Icons> {
        ICONS
            .get_or_init(|| {
                let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, 64) as usize;
                let rgb = if system_uses_light_theme() {
                    (0x1c, 0x1c, 0x1c)
                } else {
                    (0xff, 0xff, 0xff)
                };
                Some(Icons {
                    play: make_icon(Glyph::Play, size, rgb)?,
                    pause: make_icon(Glyph::Pause, size, rgb)?,
                    next: make_icon(Glyph::Next, size, rgb)?,
                    prev: make_icon(Glyph::Prev, size, rgb)?,
                })
            })
            .as_ref()
    }

    fn button(id: u32, icon: isize, tip: &str) -> THUMBBUTTON {
        let mut b = THUMBBUTTON {
            dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
            iId: id,
            hIcon: HICON(icon as *mut _),
            dwFlags: THBF_ENABLED,
            ..Default::default()
        };
        for (dst, src) in b.szTip.iter_mut().zip(tip.encode_utf16().take(259)) {
            *dst = src;
        }
        b
    }

    fn toggle_button(icons: &Icons) -> THUMBBUTTON {
        if PLAYING.load(Ordering::Acquire) {
            button(ID_TOGGLE, icons.pause, "Pausar")
        } else {
            button(ID_TOGGLE, icons.play, "Reproducir")
        }
    }

    fn taskbar() -> Option<ITaskbarList3> {
        let list: ITaskbarList3 =
            unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) }.ok()?;
        unsafe { list.HrInit() }.ok()?;
        Some(list)
    }

    /// Añade los botones (o los actualiza si la ventana ya los tenía).
    fn add_buttons(hwnd: HWND) {
        let (Some(icons), Some(list)) = (icons(), taskbar()) else {
            return;
        };
        let buttons = [
            button(ID_PREV, icons.prev, "Anterior"),
            toggle_button(icons),
            button(ID_NEXT, icons.next, "Siguiente"),
        ];
        if unsafe { list.ThumbBarAddButtons(hwnd, &buttons) }.is_ok()
            || unsafe { list.ThumbBarUpdateButtons(hwnd, &buttons) }.is_ok()
        {
            BUTTON_HWND.store(hwnd.0 as isize, Ordering::Release);
        }
    }

    fn taskbar_created_msg() -> u32 {
        static MSG: OnceLock<u32> = OnceLock::new();
        *MSG.get_or_init(|| unsafe {
            RegisterWindowMessageW(windows::core::w!("TaskbarButtonCreated"))
        })
    }

    unsafe extern "system" fn subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        _data: usize,
    ) -> LRESULT {
        if msg == taskbar_created_msg() {
            // También al reiniciarse el Explorador: el botón nuevo llega sin botones.
            add_buttons(hwnd);
        } else if msg == WM_COMMAND && ((wparam.0 >> 16) & 0xffff) as u32 == THBN_CLICKED {
            let action = match (wparam.0 & 0xffff) as u32 {
                ID_PREV => Some(MediaAction::Prev),
                ID_TOGGLE => Some(MediaAction::Toggle),
                ID_NEXT => Some(MediaAction::Next),
                _ => None,
            };
            if let (Some(action), Some(dispatch)) = (action, DISPATCH.get()) {
                dispatch(action);
                return LRESULT(0);
            }
        }
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }

    pub fn install(raw_hwnd: isize) {
        let hwnd = HWND(raw_hwnd as *mut _);
        taskbar_created_msg();
        unsafe {
            let _ = SetWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID, 0);
        }
        // Si el botón de la barra ya existe (ventana visible), no llegará el mensaje.
        add_buttons(hwnd);
    }

    /// Guarda el estado; `true` si cambió y hay que redibujar el botón.
    pub fn set_playing(playing: bool) -> bool {
        PLAYING.swap(playing, Ordering::AcqRel) != playing
    }

    /// Redibuja el botón de reproducir/pausar (hilo principal).
    pub fn refresh_play_button() {
        let raw = BUTTON_HWND.load(Ordering::Acquire);
        let (Some(icons), Some(list)) = (icons(), taskbar()) else {
            return;
        };
        if raw != 0 {
            let _ =
                unsafe { list.ThumbBarUpdateButtons(HWND(raw as *mut _), &[toggle_button(icons)]) };
        }
    }

    fn shell_link(exe: &[u16], arg: &str, title: &str) -> windows::core::Result<IShellLinkW> {
        let link: IShellLinkW =
            unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)? };
        let args = wide(arg);
        let desc = wide(title);
        unsafe {
            link.SetPath(PCWSTR(exe.as_ptr()))?;
            link.SetArguments(PCWSTR(args.as_ptr()))?;
            link.SetDescription(PCWSTR(desc.as_ptr()))?;
            link.SetIconLocation(PCWSTR(exe.as_ptr()), 0)?;
        }
        let store: IPropertyStore = link.cast()?;
        // `PROPVARIANT` libera su contenido al soltarse (`PropVariantClear` → `CoTaskMemFree`):
        // la cadena debe reservarse con el asignador COM (`SHStrDupW`), nunca ser un `Vec` de Rust.
        let title_w = wide(title);
        let title_com = unsafe { SHStrDupW(PCWSTR(title_w.as_ptr()))? };
        let value = PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
                    vt: VT_LPWSTR,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: PROPVARIANT_0_0_0 { pwszVal: title_com },
                }),
            },
        };
        unsafe {
            store.SetValue(&PKEY_Title, &value)?;
            store.Commit()?;
        }
        Ok(link)
    }

    fn try_build_jump_list() -> windows::core::Result<()> {
        let exe = std::env::current_exe().map_err(|_| windows::core::Error::from_thread())?;
        let exe_w = wide(&exe.to_string_lossy());
        let list: ICustomDestinationList =
            unsafe { CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)? };
        let app_id = wide(APP_USER_MODEL_ID);
        unsafe { list.SetAppID(PCWSTR(app_id.as_ptr()))? };
        let mut min_slots = 0u32;
        let _removed: IObjectArray = unsafe { list.BeginList(&mut min_slots)? };
        let tasks: IObjectCollection =
            unsafe { CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)? };
        for (arg, title) in [
            (ARG_TOGGLE, "Reproducir / Pausar"),
            (ARG_NEXT, "Siguiente"),
            (ARG_PREV, "Anterior"),
        ] {
            let link = shell_link(&exe_w, arg, title)?;
            unsafe { tasks.AddObject(&link)? };
        }
        let array: IObjectArray = tasks.cast()?;
        unsafe {
            list.AddUserTasks(&array)?;
            list.CommitList()?;
        }
        Ok(())
    }

    pub fn set_app_user_model_id() {
        let id = wide(APP_USER_MODEL_ID);
        let _ = unsafe { SetCurrentProcessExplicitAppUserModelID(PCWSTR(id.as_ptr())) };
    }

    #[cfg(test)]
    pub fn wide_for_tests(s: &str) -> Vec<u16> {
        wide(s)
    }

    #[cfg(test)]
    pub fn shell_link_for_tests(exe: &[u16], arg: &str, title: &str) -> windows::core::Result<()> {
        shell_link(exe, arg, title).map(|_| ())
    }

    pub fn build_jump_list() {
        if let Err(e) = try_build_jump_list() {
            eprintln!("Advertencia: no se pudo crear el jump list: {e}");
        }
    }
}

#[cfg(not(windows))]
mod platform {
    pub fn set_app_user_model_id() {}
    pub fn build_jump_list() {}
    pub fn set_playing(_playing: bool) -> bool {
        false
    }
    pub fn refresh_play_button() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn app_user_model_id_matches_tauri_identifier() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../../tauri.conf.json")).expect("tauri.conf.json");
        assert_eq!(conf["identifier"].as_str(), Some(APP_USER_MODEL_ID));
    }

    #[test]
    fn parses_jump_list_arguments() {
        assert_eq!(
            media_action_from_args(&args(&["cx.exe", "--cx-toggle"])),
            Some(MediaAction::Toggle)
        );
        assert_eq!(
            media_action_from_args(&args(&["cx.exe", "--cx-next"])),
            Some(MediaAction::Next)
        );
        assert_eq!(
            media_action_from_args(&args(&["cx.exe", "--cx-prev"])),
            Some(MediaAction::Prev)
        );
        assert_eq!(media_action_from_args(&args(&["cx.exe", "C:/a.mp3"])), None);
        // El propio ejecutable nunca cuenta como argumento.
        assert_eq!(media_action_from_args(&args(&["--cx-next"])), None);
    }

    /// Prueba de humo de los accesos directos del jump list (no publica nada). El fallo real
    /// (`0xC0000374`: el `PROPVARIANT` liberaba un búfer de Rust) no siempre se manifiesta en
    /// un proceso de pruebas; se comprobó abriendo la app compilada.
    #[cfg(windows)]
    #[test]
    fn shell_link_title_does_not_corrupt_heap() {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let exe = platform::wide_for_tests(r"C:\Windows\notepad.exe");
        for _ in 0..20 {
            platform::shell_link_for_tests(&exe, ARG_TOGGLE, "Reproducir / Pausar")
                .expect("acceso directo");
        }
        // Una reserva grande tras liberar todo: con el montón corrupto el proceso aborta.
        let big = vec![7u8; 4 << 20];
        assert_eq!(big[big.len() - 1], 7);
    }

    #[test]
    fn glyphs_are_drawn_and_distinct() {
        let alpha = |px: &[u32]| px.iter().filter(|p| (*p >> 24) > 128).count();
        let play = render_glyph(Glyph::Play, 16, (255, 255, 255));
        let pause = render_glyph(Glyph::Pause, 16, (255, 255, 255));
        let next = render_glyph(Glyph::Next, 16, (255, 255, 255));
        let prev = render_glyph(Glyph::Prev, 16, (255, 255, 255));
        for g in [&play, &pause, &next, &prev] {
            assert_eq!(g.len(), 256);
            let filled = alpha(g);
            assert!((25..180).contains(&filled), "{filled}");
        }
        assert_ne!(play, pause);
        // Anterior es el espejo horizontal de Siguiente (cobertura aproximada).
        assert!((alpha(&next) as i32 - alpha(&prev) as i32).abs() <= 8);
        // Las esquinas quedan transparentes.
        assert_eq!(play[0] >> 24, 0);
        // Píxeles premultiplicados: ningún canal supera el alfa.
        for p in &pause {
            let a = p >> 24;
            assert!((p >> 16 & 0xff) <= a && (p & 0xff) <= a);
        }
    }
}
