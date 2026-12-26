// En Windows evita que se abra una consola detrás de la ventana.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod lectura;

use lectura::Estado;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Estado::default())
        .invoke_handler(tauri::generate_handler![
            lectura::leer_pdf,
            lectura::detener
        ])
        .run(tauri::generate_context!())
        .expect("no se pudo abrir la ventana de Tyto");
}
