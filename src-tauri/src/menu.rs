//! El menú de macOS, en español. En Windows y Linux la ventana no lleva menú.
//!
//! Salir, deshacer y rehacer no pueden ser los del sistema: cerrarían sin preguntar por las
//! correcciones, o desharían solo lo escrito en un campo.

use tauri::menu::{Menu, MenuBuilder, MenuEvent, MenuItem, PredefinedMenuItem, SubmenuBuilder};
use tauri::{App, AppHandle, Emitter, Manager};

pub fn crear(app: &App) -> tauri::Result<Menu<tauri::Wry>> {
    let propio =
        |id: &str, texto: &str, tecla: &str| MenuItem::with_id(app, id, texto, true, Some(tecla));
    let tyto = SubmenuBuilder::new(app, "Tyto")
        .item(&PredefinedMenuItem::about(
            app,
            Some("Acerca de Tyto"),
            None,
        )?)
        .separator()
        .item(&PredefinedMenuItem::hide(app, Some("Ocultar Tyto"))?)
        .item(&PredefinedMenuItem::hide_others(
            app,
            Some("Ocultar otras"),
        )?)
        .separator()
        .item(&propio("salir", "Salir de Tyto", "Cmd+Q")?)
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
    let _ = match evento.id().as_ref() {
        // Pide cerrar en lugar de salir, para que la ventana pueda preguntar antes.
        "salir" => ventana.close(),
        orden => ventana.emit("menu", orden),
    };
}
