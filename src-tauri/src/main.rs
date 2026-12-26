// En Windows evita que se abra una consola detrás de la ventana.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod abierto;
mod fotos;
mod lectura;
#[cfg(target_os = "macos")]
mod menu;

use lectura::Estado;

fn main() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Estado::default())
        .invoke_handler(tauri::generate_handler![
            lectura::leer_pdf,
            lectura::detener,
            lectura::revisar,
            lectura::detalle,
            lectura::buscar,
        ]);
    #[cfg(target_os = "macos")]
    let app = app
        .setup(|app| {
            app.set_menu(menu::crear(app)?)?;
            Ok(())
        })
        .on_menu_event(menu::atender);
    app.run(tauri::generate_context!())
        .expect("no se pudo abrir la ventana de Tyto");
}
