// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! The window "chrome": our own title bar and resize edges (the native frame
//! is turned off so the whole window shares the app's look), the tray
//! behaviour of ✕ and —, the settings panel and the first-run install offer.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use egui::viewport::ResizeDirection;
use egui::{pos2, vec2, Align2, Color32, CursorIcon, Rect, RichText, Sense, Shape, Stroke, Ui, ViewportCommand};

use crate::install::{self, Options};
use crate::settings::{self, GuiSettings};
use crate::theme::{self, alpha, AMBER, CYAN, GREEN, MAGENTA, MUTED, RED, TEXT};
use crate::widgets;
use crate::window::{self, Instance};

pub const TITLE_H: f32 = 36.0;
const EDGE: f32 = 6.0;

type Job = Arc<Mutex<Option<Result<PathBuf, String>>>>;

pub struct Chrome {
    pub settings: GuiSettings,
    /// The tray icon exists (not in developer capture mode).
    tray: bool,
    autostart: bool,
    show_settings: bool,
    install_prompt: bool,
    /// The "what the service does" explanation is open.
    service_info: bool,
    /// The service state when the explanation was opened.
    service_state: crate::service::SvcState,
    /// The installed service is older than the one shipped with this app.
    service_update: bool,
    /// Elevated install/update of the service, run from the modals.
    svc_job: Arc<Mutex<Option<Result<(), String>>>>,
    svc_busy: bool,
    svc_error: Option<String>,
    opts: Options,
    job: Job,
    busy: bool,
    error: Option<String>,
    instance: Option<Instance>,
    resize: Option<ResizeDirection>,
    /// Started with `--minimized`: eframe shows the window after its first
    /// frame no matter what, so it is hidden again on the next one.
    pending_hide: bool,
    frames: u64,
    /// Messages for the footer log.
    pub log: Vec<(bool, String)>,
}

impl Chrome {
    pub fn new(cc: &eframe::CreationContext<'_>, instance: Option<Instance>, start_hidden: bool) -> Self {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(h) = cc.window_handle() {
            if let RawWindowHandle::Win32(w) = h.as_raw() {
                window::attach(w.hwnd.get());
            }
        }
        let capture = std::env::var("MKULTRA_SHOT").is_ok();
        let tray = !capture;
        if tray {
            window::start_tray(cc.egui_ctx.clone());
        }
        let settings = GuiSettings::load();
        let service_state = crate::service::query();
        let prompt = std::env::var("MKULTRA_PROMPT").ok();
        let at_open = prompt.is_none() && !capture && !start_hidden;
        let service_info = match &prompt {
            Some(v) => v == "service",
            None => at_open && service_state == crate::service::SvcState::NotInstalled,
        };
        let service_update = match &prompt {
            Some(v) => v == "update",
            None => at_open && service_state != crate::service::SvcState::NotInstalled && crate::service::needs_update(),
        };
        let install_prompt = match std::env::var("MKULTRA_PROMPT") {
            Ok(v) => v == "install",
            Err(_) => settings.ask_install && !capture && !start_hidden && !install::running_installed(),
        };
        let opts = Options { service: true, autostart: true, start_hidden: settings.start_hidden, desktop: false };
        Self {
            settings,
            tray,
            autostart: settings::autostart_enabled(),
            show_settings: std::env::var("MKULTRA_PROMPT").is_ok_and(|v| v == "settings"),
            install_prompt,
            service_info,
            service_state,
            service_update,
            svc_job: Arc::new(Mutex::new(None)),
            svc_busy: false,
            svc_error: None,
            opts,
            job: Arc::new(Mutex::new(None)),
            busy: false,
            error: None,
            instance,
            resize: None,
            pending_hide: start_hidden && tray,
            frames: 0,
            log: Vec::new(),
        }
    }

    fn save(&mut self) {
        if let Err(e) = self.settings.save() {
            self.log.push((false, format!("No se pudieron guardar los ajustes: {e}")));
        }
    }

    /// Hide into the tray when there is one; otherwise fall back to the taskbar.
    fn to_tray(&self, ctx: &egui::Context) {
        if self.tray {
            window::hide();
        } else {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
    }

    // --------------------------------------------------------------- frame

    pub fn begin_frame(&mut self, ctx: &egui::Context) {
        let (minimized, maximized, close) = ctx.input(|i| {
            let v = i.viewport();
            (v.minimized.unwrap_or(false), v.maximized.unwrap_or(false), v.close_requested())
        });
        self.frames += 1;
        window::MINIMIZE_TO_TRAY.store(self.settings.minimize_to_tray && self.tray, std::sync::atomic::Ordering::SeqCst);
        if self.pending_hide {
            if self.frames >= 2 {
                self.pending_hide = false;
                window::hide();
            }
            ctx.request_repaint();
            return;
        }
        window::VISIBLE.store(!minimized, std::sync::atomic::Ordering::SeqCst);
        // Minimized by Windows itself (Win+↓, taskbar click) with "minimize to tray".
        if minimized && self.settings.minimize_to_tray && self.tray {
            window::hide();
        }
        // Alt+F4, taskbar "Close window"... follow the ✕ setting.
        if close && self.settings.close_to_tray && self.tray {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            window::hide();
        }

        // Resize edges (the native frame is gone).
        self.resize = None;
        if !maximized {
            if let Some(p) = ctx.input(|i| i.pointer.hover_pos()) {
                let r = ctx.content_rect();
                let (l, rt, t, b) = (p.x - r.left() < EDGE, r.right() - p.x < EDGE, p.y - r.top() < EDGE, r.bottom() - p.y < EDGE);
                use ResizeDirection::*;
                self.resize = match (l, rt, t, b) {
                    (true, _, true, _) => Some(NorthWest),
                    (_, true, true, _) => Some(NorthEast),
                    (true, _, _, true) => Some(SouthWest),
                    (_, true, _, true) => Some(SouthEast),
                    (true, ..) => Some(West),
                    (_, true, ..) => Some(East),
                    (_, _, true, _) => Some(North),
                    (_, _, _, true) => Some(South),
                    _ => None,
                };
            }
        }
        if let Some(dir) = self.resize {
            if ctx.input(|i| i.pointer.primary_pressed()) {
                ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
            }
        }

        // Installation finished.
        let done = self.job.lock().unwrap().take();
        if let Some(result) = done {
            self.busy = false;
            match result {
                Ok(exe) => {
                    // Hand over to the installed copy.
                    if let Some(i) = self.instance.take() {
                        i.release();
                    }
                    if std::process::Command::new(&exe).spawn().is_ok() {
                        window::remove_tray();
                        std::process::exit(0);
                    }
                    self.install_prompt = false;
                    self.log.push((true, format!("Instalado en {}", install::install_dir().display())));
                }
                Err(e) => self.error = Some(e),
            }
        }
    }

    pub fn end_frame(&mut self, ctx: &egui::Context) {
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if !maximized {
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("window-outline")));
            p.rect_stroke(ctx.content_rect().shrink(0.5), 0.0, Stroke::new(1.0, alpha(CYAN, 0.22)), egui::StrokeKind::Inside);
        }
        self.poll_service_job();
        self.service_modal(ctx);
        self.settings_modal(ctx);
        self.install_modal(ctx);
        self.update_modal(ctx);
        if let Some(dir) = self.resize {
            use ResizeDirection::*;
            ctx.set_cursor_icon(match dir {
                North | South => CursorIcon::ResizeVertical,
                East | West => CursorIcon::ResizeHorizontal,
                NorthWest | SouthEast => CursorIcon::ResizeNwSe,
                NorthEast | SouthWest => CursorIcon::ResizeNeSw,
            });
        }
    }

    // ----------------------------------------------------------- title bar

    pub fn title_bar(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let ctx = ui.ctx().clone();
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let p = ui.painter().clone();
        p.rect_filled(rect, 0.0, alpha(theme::BG, 0.94));
        p.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0, alpha(CYAN, 0.14)));

        // Drag to move, double click to maximize. Added first so the buttons win.
        let drag = ui.interact(rect, ui.scope_id().with("titlebar"), Sense::click_and_drag());
        if drag.double_clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        } else if drag.drag_started_by(egui::PointerButton::Primary) && self.resize.is_none() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }

        // Emblem + name
        let icon = Rect::from_center_size(pos2(rect.left() + 24.0, rect.center().y), vec2(18.0, 18.0));
        emblem(&p, icon);
        let x = icon.right() + 10.0;
        let r = p.text(pos2(x, rect.center().y), Align2::LEFT_CENTER, "MK", theme::display(14.0), CYAN);
        let r = p.text(pos2(r.right() + 1.0, rect.center().y), Align2::LEFT_CENTER, "//", theme::display(14.0), MAGENTA);
        let r = p.text(pos2(r.right() + 1.0, rect.center().y), Align2::LEFT_CENTER, "ULTRA", theme::display(14.0), TEXT);
        let installed = install::running_installed();
        let tag = p.text(
            pos2(r.right() + 12.0, rect.center().y),
            Align2::LEFT_CENTER,
            format!("v{}  ·  {}", env!("CARGO_PKG_VERSION"), if installed { "INSTALADA" } else { "PORTÁTIL" }),
            theme::mono(10.0),
            MUTED,
        );
        // A portable copy always offers to install itself.
        if !installed {
            let label = if install::installed_exe().is_some() { "⬇ ACTUALIZAR LA INSTALACIÓN" } else { "⬇ INSTALAR EN EL SISTEMA" };
            let font = theme::mono(11.0);
            let w = p.layout_no_wrap(label.to_string(), font.clone(), TEXT).size().x + 20.0;
            let b = Rect::from_min_size(pos2(tag.right() + 14.0, rect.center().y - 11.0), vec2(w, 22.0));
            let resp = ui.interact(b, ui.scope_id().with("install-chip"), Sense::click());
            let pulse = 0.6 + 0.4 * (ctx.input(|i| i.time) as f32 * 2.0).sin().abs();
            p.rect_filled(b, 3.0, alpha(GREEN, if resp.hovered() { 0.28 } else { 0.12 }));
            p.rect_stroke(b, 3.0, Stroke::new(1.0, alpha(GREEN, pulse)), egui::StrokeKind::Inside);
            p.text(b.center(), Align2::CENTER_CENTER, label, font, TEXT);
            if resp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() {
                self.error = None;
                self.install_prompt = true;
            }
        }

        // Caption buttons, right to left.
        let w = 46.0;
        let mut right = rect.right();
        for kind in [Caption::Close, Caption::Maximize, Caption::Minimize, Caption::Settings] {
            let r = Rect::from_min_max(pos2(right - w, rect.top()), pos2(right, rect.bottom()));
            right -= w;
            let resp = ui.interact(r, ui.scope_id().with(("caption", kind as u8)), Sense::click());
            let hot = resp.hovered();
            if hot {
                let fill = if kind == Caption::Close { alpha(RED, 0.75) } else { alpha(CYAN, 0.12) };
                p.rect_filled(r, 0.0, fill);
            }
            let c = if hot { TEXT } else { theme::lerp(MUTED, TEXT, 0.35) };
            let k = r.center();
            let s = Stroke::new(1.2, c);
            match kind {
                Caption::Close => {
                    p.line_segment([k + vec2(-5.0, -5.0), k + vec2(5.0, 5.0)], s);
                    p.line_segment([k + vec2(-5.0, 5.0), k + vec2(5.0, -5.0)], s);
                }
                Caption::Maximize => {
                    if maximized {
                        p.rect_stroke(Rect::from_center_size(k + vec2(-1.5, 1.5), vec2(8.0, 8.0)), 0.0, s, egui::StrokeKind::Inside);
                        p.line_segment([k + vec2(-2.5, -4.5), k + vec2(4.5, -4.5)], s);
                        p.line_segment([k + vec2(4.5, -4.5), k + vec2(4.5, 2.5)], s);
                    } else {
                        p.rect_stroke(Rect::from_center_size(k, vec2(10.0, 10.0)), 0.0, s, egui::StrokeKind::Inside);
                    }
                }
                Caption::Minimize => {
                    p.line_segment([k + vec2(-5.0, 0.5), k + vec2(5.0, 0.5)], s);
                    if self.settings.minimize_to_tray {
                        // A small down arrow: "goes to the tray".
                        p.line_segment([k + vec2(-2.5, 3.5), k + vec2(0.0, 6.0)], s);
                        p.line_segment([k + vec2(2.5, 3.5), k + vec2(0.0, 6.0)], s);
                    }
                }
                Caption::Settings => gear(&p, k, if self.show_settings { CYAN } else { c }),
            }
            if hot {
                resp.clone().on_hover_text(kind.tooltip(&self.settings));
            }
            if resp.clicked() {
                match kind {
                    Caption::Close => {
                        if self.settings.close_to_tray && self.tray {
                            window::hide();
                        } else {
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                    }
                    Caption::Maximize => ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized)),
                    Caption::Minimize => {
                        if self.settings.minimize_to_tray {
                            self.to_tray(&ctx);
                        } else {
                            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                        }
                    }
                    Caption::Settings => self.show_settings = !self.show_settings,
                }
            }
        }
    }

    // ------------------------------------------------------------ settings

    fn settings_modal(&mut self, ctx: &egui::Context) {
        if !self.show_settings || self.install_prompt || self.service_info || self.service_update {
            return;
        }
        let resp = egui::Modal::new(egui::Id::unique("settings-modal"))
            .frame(egui::Frame::NONE)
            .backdrop_color(alpha(theme::BG, 0.72))
            .show(ctx, |ui| {
                ui.set_width(600.0);
                ui.set_max_width(600.0);
                widgets::panel(ui, "CFG", "AJUSTES DE LA APLICACIÓN", CYAN, |ui| {
                    ui.spacing_mut().item_spacing.y = 10.0;
                    section(ui, "INICIO");
                    if widgets::toggle(ui, &mut self.autostart, "Iniciar MK//ULTRA con Windows", GREEN) {
                        let ok = settings::set_autostart(self.autostart, self.settings.start_hidden, None);
                        self.autostart = settings::autostart_enabled();
                        if !ok {
                            self.log.push((false, "No se pudo cambiar el inicio con Windows".into()));
                        }
                    }
                    if !install::running_installed() && self.autostart {
                        note(ui, "Se inicia desde esta carpeta portátil. Al instalar se cambia a la copia instalada.");
                    }
                    if widgets::toggle(ui, &mut self.settings.start_hidden, "Al iniciar con Windows, arrancar oculto en la bandeja", GREEN) {
                        self.save();
                        if self.autostart {
                            settings::set_autostart(true, self.settings.start_hidden, None);
                        }
                    }
                    ui.add_space(6.0);

                    section(ui, "VENTANA");
                    ui.label(RichText::new("Botón ✕ (cerrar)").font(theme::body(13.0)).color(MUTED));
                    if widgets::segmented(ui, &mut self.settings.close_to_tray, &[(true, "OCULTAR EN LA BANDEJA"), (false, "CERRAR LA APLICACIÓN")], CYAN) {
                        self.save();
                    }
                    ui.label(RichText::new("Botón — (minimizar)").font(theme::body(13.0)).color(MUTED));
                    if widgets::segmented(ui, &mut self.settings.minimize_to_tray, &[(false, "BARRA DE TAREAS"), (true, "BANDEJA")], CYAN) {
                        self.save();
                    }
                    note(ui, "Desde la bandeja: clic en el icono para abrir, clic derecho → Salir para cerrar del todo. El servicio sigue aplicando tu configuración aunque la app esté cerrada.");
                    ui.add_space(6.0);

                    section(ui, "INSTALACIÓN");
                    if install::running_installed() {
                        ui.label(RichText::new(format!("Instalada en {}", install::install_dir().display())).font(theme::mono(12.0)).color(GREEN));
                        ui.horizontal(|ui| {
                            if widgets::button(ui, "DESINSTALAR…", RED, true).clicked() {
                                if let Ok(exe) = std::env::current_exe() {
                                    use std::os::windows::process::CommandExt;
                                    let _ = std::process::Command::new(exe).arg("--uninstall").creation_flags(0x0000_0008).spawn();
                                }
                            }
                        });
                    } else {
                        let txt = if install::installed_exe().is_some() {
                            "Estás usando una copia portátil; hay otra versión instalada."
                        } else {
                            "Copia portátil, sin instalar."
                        };
                        ui.label(RichText::new(txt).font(theme::mono(12.0)).color(AMBER));
                        ui.horizontal(|ui| {
                            let label = if install::installed_exe().is_some() { "ACTUALIZAR LA INSTALACIÓN…" } else { "INSTALAR…" };
                            if widgets::button(ui, label, GREEN, true).clicked() {
                                self.error = None;
                                self.install_prompt = true;
                            }
                        });
                        if widgets::toggle(ui, &mut self.settings.ask_install, "Preguntar al iniciar si no está instalada", CYAN) {
                            self.save();
                        }
                    }
                    ui.add_space(8.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::button(ui, "CERRAR", CYAN, true).clicked() {
                            self.show_settings = false;
                        }
                    });
                });
            });
        if resp.should_close() {
            self.show_settings = false;
        }
    }

    // ------------------------------------------------------------- service

    /// Open the explanation of the boot service (also from its panel).
    pub fn open_service_info(&mut self) {
        self.service_state = crate::service::query();
        self.service_info = true;
    }

    fn service_modal(&mut self, ctx: &egui::Context) {
        use crate::service::SvcState;
        if !self.service_info {
            return;
        }
        let state = self.service_state;
        let resp = egui::Modal::new(egui::Id::unique("service-modal"))
            .frame(egui::Frame::NONE)
            .backdrop_color(alpha(theme::BG, 0.78))
            .show(ctx, |ui| {
                ui.set_width(700.0);
                ui.set_max_width(700.0);
                widgets::panel(ui, "SVC", "EL SERVICIO DE ARRANQUE", CYAN, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    ui.label(
                        RichText::new(
                            "MK//ULTRA instala un servicio de Windows llamado «MKUltra Device Enforcer». \
                             Arranca con Windows, antes de que inicies sesión, y se ejecuta con la cuenta del sistema (LocalSystem).",
                        )
                        .font(theme::body(15.0))
                        .color(TEXT),
                    );

                    section(ui, "QUÉ HACE");
                    for line in [
                        "Lee la configuración que guardas con GUARDAR Y FORZAR (C:\\ProgramData\\MKUltra\\config.json).",
                        "Busca los ratones y teclados conectados, de cualquier marca; cualquier otro dispositivo lo ignora. Los Logitech HID++ los maneja su código nativo y el resto los drivers de OpenMouse incluidos.",
                        "A cada dispositivo guardado con «Forzar esta configuración al arrancar» le envía su configuración: modo (memoria interna o software), DPI, tasa de sondeo, rueda, brillo, iluminación y teclas desactivadas.",
                        "La vuelve a enviar cuando el dispositivo se conecta, se enciende o despierta, y cuando cambias la configuración guardada.",
                        "Si el servicio se cierra por un error, Windows lo reinicia.",
                    ] {
                        bullet(ui, line);
                    }

                    section(ui, "POR QUÉ HACE FALTA");
                    for line in [
                        "La mayoría de los ajustes que envía MK//ULTRA se quedan en la memoria temporal del dispositivo, no de forma permanente. Al apagarlo, desconectarlo o reiniciar el PC, el dispositivo vuelve a lo que tiene en su memoria interna.",
                        "Alguien tiene que volver a enviarlos cada vez. La app solo puede hacerlo mientras está abierta y con tu sesión iniciada; el servicio lo hace siempre, también en la pantalla de inicio de sesión.",
                        "Lo que escribes en la memoria interna (panel Memoria interna · Perfiles) se queda en el dispositivo y no necesita el servicio.",
                    ] {
                        bullet(ui, line);
                    }

                    section(ui, "QUÉ NO HACE");
                    for line in [
                        "No escribe en la memoria interna de los dispositivos.",
                        "No se conecta a internet.",
                        "No lee lo que escribes: las macros las ejecuta el agente, que corre en tu sesión y solo si lo inicias.",
                    ] {
                        bullet(ui, line);
                    }
                    note(ui, "Registro de actividad: C:\\ProgramData\\MKUltra\\service.log. Se detiene o se quita desde el panel Servicio de arranque.");

                    ui.add_space(4.0);
                    let (txt, color) = match state {
                        SvcState::Running => ("ESTADO: INSTALADO Y EN MARCHA".to_string(), GREEN),
                        SvcState::NotInstalled => (
                            "ESTADO: NO INSTALADO · se instala con INSTALAR en el panel Servicio de arranque o al instalar la aplicación".to_string(),
                            AMBER,
                        ),
                        SvcState::Stopped => ("ESTADO: INSTALADO PERO DETENIDO".to_string(), RED),
                        other => (format!("ESTADO: {}", other.label()), MUTED),
                    };
                    ui.label(RichText::new(txt).font(theme::mono(12.0)).color(color));

                    if self.svc_busy {
                        ui.label(RichText::new("Instalando… acepta el aviso de Windows (Control de cuentas de usuario).").font(theme::mono(12.0)).color(AMBER));
                    }
                    if let Some(e) = &self.svc_error {
                        ui.label(RichText::new(e).font(theme::mono(12.0)).color(RED));
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let can_install = state == SvcState::NotInstalled && crate::service::service_exe().is_some();
                        if can_install && widgets::button(ui, "INSTALAR EL SERVICIO", GREEN, !self.svc_busy).clicked() {
                            self.run_service("install", ctx);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::button(ui, "ENTENDIDO", CYAN, !self.svc_busy).clicked() {
                                self.service_info = false;
                            }
                        });
                    });
                });
            });
        if resp.should_close() && !self.svc_busy {
            self.service_info = false;
        }
    }

    fn run_service(&mut self, verb: &'static str, ctx: &egui::Context) {
        self.svc_busy = true;
        self.svc_error = None;
        crate::service::run_elevated(verb, self.svc_job.clone(), ctx.clone());
    }

    fn poll_service_job(&mut self) {
        let done = self.svc_job.lock().unwrap().take();
        let Some(result) = done else { return };
        self.svc_busy = false;
        self.service_state = crate::service::query();
        match result {
            Ok(()) => {
                let msg = if self.service_update { "Servicio actualizado" } else { "Servicio instalado" };
                self.log.push((true, msg.into()));
                self.service_info = false;
                self.service_update = false;
            }
            Err(e) => self.svc_error = Some(e),
        }
    }

    fn update_modal(&mut self, ctx: &egui::Context) {
        // Installing the app also updates the service: let that offer go first.
        if !self.service_update || self.install_prompt || self.service_info {
            return;
        }
        let installed = crate::service::installed_exe().map(|p| p.display().to_string()).unwrap_or_default();
        let bundled = crate::service::service_exe().map(|p| p.display().to_string()).unwrap_or_default();
        let resp = egui::Modal::new(egui::Id::unique("service-update-modal"))
            .frame(egui::Frame::NONE)
            .backdrop_color(alpha(theme::BG, 0.78))
            .show(ctx, |ui| {
                ui.set_width(660.0);
                ui.set_max_width(660.0);
                widgets::panel(ui, "SVC", "ACTUALIZAR EL SERVICIO DE ARRANQUE", AMBER, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    ui.label(
                        RichText::new("El servicio de arranque instalado no es la versión que acompaña a esta aplicación.")
                            .font(theme::body(15.0))
                            .color(TEXT),
                    );
                    bullet(ui, &format!("Instalado: {installed}"));
                    bullet(ui, &format!("Esta versión: {bundled}"));
                    bullet(ui, "Al actualizar se detiene el servicio, se registra el de esta versión y se vuelve a iniciar. Tu configuración no cambia.");
                    if self.svc_busy {
                        ui.label(RichText::new("Actualizando… acepta el aviso de Windows (Control de cuentas de usuario).").font(theme::mono(12.0)).color(AMBER));
                    }
                    if let Some(e) = &self.svc_error {
                        ui.label(RichText::new(e).font(theme::mono(12.0)).color(RED));
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if widgets::button(ui, "ACTUALIZAR", AMBER, !self.svc_busy).clicked() {
                            self.run_service("update", ctx);
                        }
                        if widgets::button(ui, "AHORA NO", MUTED, !self.svc_busy).clicked() {
                            self.service_update = false;
                        }
                    });
                });
            });
        if resp.should_close() && !self.svc_busy {
            self.service_update = false;
        }
    }

    // ------------------------------------------------------------- install

    fn install_modal(&mut self, ctx: &egui::Context) {
        if !self.install_prompt || self.service_info {
            return;
        }
        let update = install::installed_exe().is_some();
        let resp = egui::Modal::new(egui::Id::unique("install-modal"))
            .frame(egui::Frame::NONE)
            .backdrop_color(alpha(theme::BG, 0.78))
            .show(ctx, |ui| {
                ui.set_width(620.0);
                ui.set_max_width(620.0);
                let title = if update { "ACTUALIZAR LA INSTALACIÓN" } else { "INSTALAR MK//ULTRA" };
                widgets::panel(ui, "SETUP", title, GREEN, |ui| {
                    ui.spacing_mut().item_spacing.y = 10.0;
                    let lead = if update {
                        "Estás abriendo una copia portátil y ya hay una versión instalada. ¿Quieres sustituirla por esta?"
                    } else {
                        "Estás usando una copia portátil. ¿Quieres instalar MK//ULTRA en este equipo?"
                    };
                    ui.label(RichText::new(lead).font(theme::body(15.0)).color(TEXT));
                    for line in [
                        format!("Se copia en {}", install::install_dir().display()),
                        "Acceso en el menú Inicio y entrada en «Aplicaciones instaladas» para desinstalar".to_string(),
                        "Tu configuración y las copias de seguridad no se tocan".to_string(),
                    ] {
                        ui.label(RichText::new(format!("▸ {line}")).font(theme::mono(11.5)).color(MUTED));
                    }
                    ui.add_space(4.0);
                    let enabled = !self.busy;
                    ui.add_enabled_ui(enabled, |ui| {
                        widgets::toggle(ui, &mut self.opts.service, "Servicio de arranque: aplica tu configuración antes de iniciar sesión", GREEN);
                        widgets::toggle(ui, &mut self.opts.autostart, "Iniciar con Windows (oculta en la bandeja)", GREEN);
                        widgets::toggle(ui, &mut self.opts.desktop, "Acceso directo en el escritorio", GREEN);
                    });
                    if self.busy {
                        ui.label(RichText::new("Instalando… acepta el aviso de Windows (Control de cuentas de usuario).").font(theme::mono(12.0)).color(AMBER));
                    }
                    if let Some(e) = &self.error {
                        ui.label(RichText::new(e).font(theme::mono(12.0)).color(RED));
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if widgets::button(ui, if update { "ACTUALIZAR" } else { "INSTALAR" }, GREEN, enabled).clicked() {
                            self.start_install(ctx);
                        }
                        if widgets::button(ui, "AHORA NO", MUTED, enabled).clicked() {
                            self.install_prompt = false;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::button(ui, "NO VOLVER A PREGUNTAR", MUTED, enabled).clicked() {
                                self.install_prompt = false;
                                self.settings.ask_install = false;
                                self.save();
                            }
                        });
                    });
                });
            });
        if resp.should_close() && !self.busy {
            self.install_prompt = false;
        }
    }

    fn start_install(&mut self, ctx: &egui::Context) {
        self.busy = true;
        self.error = None;
        let mut opts = self.opts;
        opts.start_hidden = self.settings.start_hidden;
        let job = self.job.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = install::install(opts);
            *job.lock().unwrap() = Some(r);
            ctx.request_repaint();
        });
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Caption {
    Close,
    Maximize,
    Minimize,
    Settings,
}

impl Caption {
    fn tooltip(self, s: &GuiSettings) -> &'static str {
        match self {
            Caption::Close if s.close_to_tray => "Ocultar en la bandeja",
            Caption::Close => "Cerrar",
            Caption::Maximize => "Maximizar / restaurar",
            Caption::Minimize if s.minimize_to_tray => "Minimizar a la bandeja",
            Caption::Minimize => "Minimizar",
            Caption::Settings => "Ajustes",
        }
    }
}

fn section(ui: &mut Ui, title: &str) {
    ui.label(RichText::new(title).font(theme::mono(11.0)).color(CYAN));
}

fn bullet(ui: &mut Ui, text: &str) {
    ui.horizontal_top(|ui| {
        ui.label(RichText::new("▸").font(theme::mono(12.0)).color(CYAN));
        ui.add(egui::Label::new(RichText::new(text).font(theme::body(13.5)).color(theme::lerp(MUTED, TEXT, 0.55))).wrap());
    });
}

fn note(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(theme::body(12.0)).color(MUTED));
}

/// The app emblem, painted (matches the window/tray icon).
pub fn emblem(p: &egui::Painter, r: Rect) {
    let pts = widgets::chamfer(r, r.width() * 0.22);
    p.add(Shape::convex_polygon(pts.clone(), Color32::from_rgb(8, 12, 26), Stroke::new(1.2, CYAN)));
    let at = |fx: f32, fy: f32| pos2(r.left() + fx * r.width(), r.top() + fy * r.height());
    let s = Stroke::new(1.6, CYAN);
    p.add(Shape::line(vec![at(0.22, 0.72), at(0.22, 0.30), at(0.40, 0.52), at(0.58, 0.30), at(0.58, 0.72)], s));
    let m = Stroke::new(1.6, MAGENTA);
    p.line_segment([at(0.66, 0.74), at(0.76, 0.28)], m);
    p.line_segment([at(0.76, 0.74), at(0.86, 0.28)], m);
}

fn gear(p: &egui::Painter, c: egui::Pos2, color: Color32) {
    let s = Stroke::new(1.2, color);
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::TAU / 8.0;
        let d = vec2(a.cos(), a.sin());
        p.line_segment([c + d * 4.6, c + d * 7.0], Stroke::new(2.2, color));
    }
    p.circle_stroke(c, 4.8, s);
    p.circle_stroke(c, 1.8, s);
}
