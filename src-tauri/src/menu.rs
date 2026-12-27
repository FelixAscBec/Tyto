//! El menú de macOS, en español. En Windows y Linux la ventana no lleva menú.
//!
//! Deshacer y rehacer no pueden ser los del sistema: desharían solo lo escrito en un campo.

use tauri::menu::{Menu, MenuBuilder, MenuEvent, MenuItem, PredefinedMenuItem, SubmenuBuilder};
use tauri::{App, AppHandle, Emitter, Manager};

pub fn crear(app: &App) -> tauri::Result<Menu<tauri::Wry>> {
    let propio =
        |id: &str, texto: &str, tecla: &str| MenuItem::with_id(app, id, texto, true, Some(tecla));
    let tyto = SubmenuBuilder::new(app, "Tyto")
        .item(&MenuItem::with_id(
            app,
            "acerca",
            "Acerca de Tyto",
            true,
            None::<&str>,
        )?)
        .separator()
        .item(&propio("configuracion", "Configuración…", "Cmd+,")?)
        .separator()
        .item(&PredefinedMenuItem::hide(app, Some("Ocultar Tyto"))?)
        .item(&PredefinedMenuItem::hide_others(
            app,
            Some("Ocultar otras"),
        )?)
        .separator()
        .item(&PredefinedMenuItem::quit(app, Some("Salir de Tyto"))?)
        .build()?;
    let edicion = SubmenuBuilder::new(app, "Edición")
        .item(&propio("deshacer", "Deshacer", "Cmd+Z")?)
        .item(&propio("rehacer", "Rehacer", "Cmd+Shift+Z")?)
        .separator()
        .item(&PredefinedMenuItem::cut(app, Some("Cortar"))?)
        .item(&PredefinedMenuItem::copy(app, Some("Copiar"))?)
        .item(&PredefinedMenuItem::paste(app, Some("Pegar"))?)
        .item(&PredefinedMenuItem::select_all(
            app,
            Some("Seleccionar todo"),
        )?)
        .build()?;
    let ventana = SubmenuBuilder::new(app, "Ventana")
        .item(&PredefinedMenuItem::minimize(app, Some("Minimizar"))?)
        .item(&PredefinedMenuItem::fullscreen(
            app,
            Some("Pantalla completa"),
        )?)
        .build()?;
    MenuBuilder::new(app)
        .items(&[&tyto, &edicion, &ventana])
        .build()
}

pub fn atender(app: &AppHandle, evento: MenuEvent) {
    let Some(ventana) = app.get_webview_window("main") else {
        return;
    };
    // Si la ventana ya se está cerrando, no hay nada que hacer con el error.
    let _ = ventana.emit(evento.id().as_ref(), ());
}
