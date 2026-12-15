//! Fenêtres natives multiplateformes (macOS AppKit/WKWebView, Windows WebView2, Linux GTK/WebKit).
//!
//! - Fenêtre principale « Magic Sand — Tableau de bord » (plus besoin de navigateur)
//! - Seconde fenêtre native « Magic Sand — Projecteur » avec détection automatique du 2e écran
//!   (ouverture directe en plein écran sans bordure sur le vidéoprojecteur si détecté)
//! - Barre de menus native macOS (`⌘Q`, `⌘P`, `⌘F`, Copier/Coller)
//! - Fermeture propre : fermer la fenêtre principale ou appuyer sur `⌘Q` arrête immédiatement
//!   le serveur et la caméra Kinect, permettant de désinstaller l'app d'un simple glisser à la Corbeille.

use std::sync::Arc;

use tao::dpi::LogicalSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopWindowTarget};
use tao::monitor::MonitorHandle;
use tao::window::{Fullscreen, Window, WindowBuilder};
use wry::{WebView, WebViewBuilder};

use crate::UiCommand;

#[derive(Debug)]
enum NativeEvent {
    Cmd(UiCommand),
    #[cfg(target_os = "macos")]
    Menu(muda::MenuEvent),
}

struct ManagedWindow {
    window: Window,
    _webview: WebView,
}

const NATIVE_INIT_SCRIPT: &str = "window.__MAGIC_SAND_NATIVE__ = true;";

/// Démarre la boucle d'événements native sur le thread principal.
///
/// `register_sender` reçoit un callback thread-safe permettant au serveur WebSocket
/// de piloter les fenêtres natives (ouvrir/fermer le projecteur, basculer le plein écran, quitter).
/// `on_shutdown` est appelé de manière idempotente à la fermeture pour sauvegarder les réglages.
pub fn run<FReg, FStop>(
    port: u16,
    dev_mode: bool,
    register_sender: FReg,
    on_shutdown: FStop,
) -> !
where
    FReg: FnOnce(Arc<dyn Fn(UiCommand) + Send + Sync>),
    FStop: Fn() + Send + Sync + 'static,
{
    let event_loop = EventLoopBuilder::<NativeEvent>::with_user_event().build();

    let proxy_for_ws = event_loop.create_proxy();
    register_sender(Arc::new(move |cmd| {
        let _ = proxy_for_ws.send_event(NativeEvent::Cmd(cmd));
    }));

    #[cfg(target_os = "macos")]
    let menu_bar = build_macos_menu(event_loop.create_proxy());

    let dashboard_url = format!("http://127.0.0.1:{port}/");
    let projector_url = format!("http://127.0.0.1:{port}/projector");

    let main_window = WindowBuilder::new()
        .with_title("Magic Sand — Tableau de bord")
        .with_inner_size(LogicalSize::new(1360.0, 860.0))
        .with_min_inner_size(LogicalSize::new(960.0, 640.0))
        .build(&event_loop)
        .expect("Impossible de créer la fenêtre principale Magic Sand");

    let main_webview = build_webview(&main_window, &dashboard_url, (15, 23, 42, 255), dev_mode)
        .expect("Impossible d'initialiser la WebView du tableau de bord");

    let main_id = main_window.id();
    let mut main_slot = Some(ManagedWindow {
        window: main_window,
        _webview: main_webview,
    });
    let mut projector_slot: Option<ManagedWindow> = None;

    let shutdown_cb = Arc::new(on_shutdown);

    event_loop.run(move |event, target, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::NewEvents(StartCause::Init) => {
                #[cfg(target_os = "macos")]
                menu_bar.init_for_nsapp();
            }
            Event::WindowEvent {
                window_id,
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if window_id == main_id {
                    projector_slot = None;
                    main_slot = None;
                    shutdown_cb();
                    *control_flow = ControlFlow::Exit;
                } else if projector_slot
                    .as_ref()
                    .is_some_and(|p| p.window.id() == window_id)
                {
                    projector_slot = None;
                }
            }
            Event::UserEvent(NativeEvent::Cmd(cmd)) => {
                handle_ui_command(
                    cmd,
                    target,
                    &projector_url,
                    dev_mode,
                    &mut main_slot,
                    &mut projector_slot,
                    &shutdown_cb,
                    control_flow,
                );
            }
            #[cfg(target_os = "macos")]
            Event::UserEvent(NativeEvent::Menu(menu_ev)) => {
                let cmd = match menu_ev.id.as_ref() {
                    "quit" => Some(UiCommand::Quit),
                    "open_projector" => Some(UiCommand::OpenProjector),
                    "toggle_projector_fs" => Some(UiCommand::ToggleProjectorFullscreen),
                    "close_projector" => Some(UiCommand::CloseProjector),
                    _ => None,
                };
                if let Some(c) = cmd {
                    handle_ui_command(
                        c,
                        target,
                        &projector_url,
                        dev_mode,
                        &mut main_slot,
                        &mut projector_slot,
                        &shutdown_cb,
                        control_flow,
                    );
                }
            }
            Event::Reopen { .. } => {
                if let Some(ref m) = main_slot {
                    m.window.set_minimized(false);
                    m.window.set_focus();
                }
            }
            Event::LoopDestroyed => {
                shutdown_cb();
            }
            _ => {}
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn handle_ui_command(
    cmd: UiCommand,
    target: &EventLoopWindowTarget<NativeEvent>,
    projector_url: &str,
    dev_mode: bool,
    main_slot: &mut Option<ManagedWindow>,
    projector_slot: &mut Option<ManagedWindow>,
    shutdown_cb: &Arc<impl Fn() + Send + Sync + 'static>,
    control_flow: &mut ControlFlow,
) {
    match cmd {
        UiCommand::OpenProjector => {
            open_or_focus_projector(target, projector_url, dev_mode, main_slot, projector_slot);
        }
        UiCommand::CloseProjector => {
            *projector_slot = None;
        }
        UiCommand::ToggleProjectorFullscreen => {
            if projector_slot.is_none() {
                open_or_focus_projector(target, projector_url, dev_mode, main_slot, projector_slot);
                return;
            }
            if let Some(ref p) = projector_slot {
                if p.window.fullscreen().is_some() {
                    p.window.set_fullscreen(None);
                } else {
                    p.window
                        .set_fullscreen(Some(Fullscreen::Borderless(None)));
                }
            }
        }
        UiCommand::ExitProjectorFullscreen => {
            if let Some(ref p) = projector_slot {
                if p.window.fullscreen().is_some() {
                    p.window.set_fullscreen(None);
                }
            }
        }
        UiCommand::Quit => {
            *projector_slot = None;
            *main_slot = None;
            shutdown_cb();
            *control_flow = ControlFlow::Exit;
        }
    }
}

fn open_or_focus_projector(
    target: &EventLoopWindowTarget<NativeEvent>,
    projector_url: &str,
    dev_mode: bool,
    main_slot: &Option<ManagedWindow>,
    projector_slot: &mut Option<ManagedWindow>,
) {
    if let Some(ref p) = projector_slot {
        p.window.set_minimized(false);
        p.window.set_focus();
        return;
    }

    let secondary_monitor = main_slot
        .as_ref()
        .and_then(|m| find_projector_monitor(&m.window));

    let mut wb = WindowBuilder::new()
        .with_title("Magic Sand — Projecteur")
        .with_inner_size(LogicalSize::new(1280.0, 720.0));

    if let Some(ref mon) = secondary_monitor {
        wb = wb.with_position(mon.position());
    }

    let proj_window = match wb.build(target) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("[ERREUR] Impossible de créer la fenêtre Projecteur : {e}");
            return;
        }
    };

    let proj_webview = match build_webview(&proj_window, projector_url, (0, 0, 0, 255), dev_mode) {
        Ok(wv) => wv,
        Err(e) => {
            eprintln!("[ERREUR] Impossible d'initialiser la WebView Projecteur : {e}");
            return;
        }
    };

    if let Some(mon) = secondary_monitor {
        // 2e écran (vidéoprojecteur) détecté : bascule directement en plein écran sans bordure dessus
        proj_window.set_fullscreen(Some(Fullscreen::Borderless(Some(mon))));
        // Garde le focus sur le tableau de bord enseignant pour piloter le bac confortablement
        if let Some(ref m) = main_slot {
            m.window.set_focus();
        }
    }

    *projector_slot = Some(ManagedWindow {
        window: proj_window,
        _webview: proj_webview,
    });
}

/// Cherche un écran différent de celui où se trouve la fenêtre principale (ex. vidéoprojecteur).
fn find_projector_monitor(main_window: &Window) -> Option<MonitorHandle> {
    let main_mon = main_window.current_monitor()?;
    let main_pos = main_mon.position();
    let main_size = main_mon.size();
    main_window
        .available_monitors()
        .find(|m| m.position() != main_pos || m.size() != main_size)
}

fn build_webview(
    window: &Window,
    url: &str,
    bg_rgba: (u8, u8, u8, u8),
    dev_mode: bool,
) -> wry::Result<WebView> {
    let builder = WebViewBuilder::new()
        .with_url(url)
        .with_background_color(bg_rgba)
        .with_initialization_script(NATIVE_INIT_SCRIPT)
        .with_devtools(dev_mode);

    #[cfg(any(
        target_os = "windows",
        target_os = "macos",
        target_os = "ios",
        target_os = "android"
    ))]
    {
        builder.build(window)
    }

    #[cfg(not(any(
        target_os = "windows",
        target_os = "macos",
        target_os = "ios",
        target_os = "android"
    )))]
    {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        let vbox = window
            .default_vbox()
            .expect("Conteneur GTK introuvable pour la WebView");
        builder.build_gtk(vbox)
    }
}

#[cfg(target_os = "macos")]
fn build_macos_menu(proxy: tao::event_loop::EventLoopProxy<NativeEvent>) -> muda::Menu {
    use muda::accelerator::{Accelerator, Code, Modifiers};
    use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};

    MenuEvent::set_event_handler(Some(Arc::new(move |event| {
        let _ = proxy.send_event(NativeEvent::Menu(event));
    })));

    let menu_bar = Menu::new();

    let quit_item = MenuItem::with_id(
        "quit",
        "Quitter Magic Sand",
        true,
        Some(Accelerator::new(Modifiers::SUPER, Code::KeyQ)),
    );
    let app_menu = Submenu::with_items(
        "Magic Sand",
        true,
        &[
            &PredefinedMenuItem::about(Some("À propos de Magic Sand"), None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::hide(Some("Masquer Magic Sand")),
            &PredefinedMenuItem::hide_others(Some("Masquer les autres")),
            &PredefinedMenuItem::show_all(Some("Tout afficher")),
            &PredefinedMenuItem::separator(),
            &quit_item,
        ],
    )
    .expect("Menu Magic Sand");

    let edit_menu = Submenu::with_items(
        "Édition",
        true,
        &[
            &PredefinedMenuItem::undo(Some("Annuler")),
            &PredefinedMenuItem::redo(Some("Rétablir")),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::cut(Some("Couper")),
            &PredefinedMenuItem::copy(Some("Copier")),
            &PredefinedMenuItem::paste(Some("Coller")),
            &PredefinedMenuItem::select_all(Some("Tout sélectionner")),
        ],
    )
    .expect("Menu Édition");

    let open_proj_item = MenuItem::with_id(
        "open_projector",
        "Ouvrir le Projecteur",
        true,
        Some(Accelerator::new(Modifiers::SUPER, Code::KeyP)),
    );
    let fs_proj_item = MenuItem::with_id(
        "toggle_projector_fs",
        "Plein écran Projecteur",
        true,
        Some(Accelerator::new(Modifiers::SUPER, Code::KeyF)),
    );
    let close_proj_item = MenuItem::with_id("close_projector", "Fermer le Projecteur", true, None);
    let projector_menu = Submenu::with_items(
        "Projecteur",
        true,
        &[&open_proj_item, &fs_proj_item, &close_proj_item],
    )
    .expect("Menu Projecteur");

    let window_menu = Submenu::with_items(
        "Fenêtre",
        true,
        &[
            &PredefinedMenuItem::minimize(Some("Réduire")),
            &PredefinedMenuItem::zoom(Some("Zoomer")),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::bring_all_to_front(Some("Tout ramener au premier plan")),
        ],
    )
    .expect("Menu Fenêtre");

    let _ = menu_bar.append_items(&[&app_menu, &edit_menu, &projector_menu, &window_menu]);
    menu_bar
}
