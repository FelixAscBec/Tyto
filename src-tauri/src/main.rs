// En Windows evita que se abra una consola detrás de la ventana.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod abierto;
mod estado;
mod fotos;
#[cfg(target_os = "macos")]
mod menu;
mod ordenes;

use std::error::Error;

use estado::Estado;
use tauri::Manager;
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

fn main() {
    let app = tauri::Builder::default()
        // Dos ventanas leyendo el mismo libro se pisarían: la segunda muestra la primera.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(ventana) = app.get_webview_window("main") {
                let _ = ventana.unminimize();
                let _ = ventana.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            match Estado::nuevo(&app.path().app_data_dir()?) {
                Ok(estado) => {
                    let configuracion = estado::abrir(&estado.biblioteca).configuracion()?;
                    ordenes::vestir(app.handle(), configuracion.apariencia);
                    app.manage(estado)
                }
                // Sin biblioteca no hay nada que mostrar: se explica y se cierra.
                Err(error) => return explicar_y_salir(app, &error),
            };
            // Solo sirven mientras se ordenan las fotos de un libro nuevo.
            let _ = std::fs::remove_dir_all(app.path().app_cache_dir()?.join("miniaturas"));
            #[cfg(target_os = "macos")]
            {
                app.set_menu(menu::crear(app)?)?;
                pintar_con_el_sistema(app);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            ordenes::biblioteca,
            ordenes::crear_de_pdf,
            ordenes::crear_de_fotos,
            ordenes::cambiar_ficha,
            ordenes::borrar_libro,
            ordenes::ordenar_fotos,
            ordenes::miniatura,
            ordenes::abrir_libro,
            ordenes::pausar,
            ordenes::seguir_leyendo,
            ordenes::agregar_fotos,
            ordenes::revisar,
            ordenes::reemplazar_imagen,
            ordenes::agregar_imagenes,
            ordenes::detalle,
            ordenes::buscar,
            ordenes::recordar_lugar,
            ordenes::resumen,
            ordenes::exportar,
            ordenes::mostrar_en_carpeta,
            ordenes::componer_vista,
            ordenes::lugar_en_vista,
            ordenes::pagina_de_vista,
            ordenes::cerrar_vista,
            ordenes::configuracion,
            ordenes::configuracion_de_fabrica,
            ordenes::configurar,
            ordenes::letras_instaladas,
            ordenes::muestra_de_letra,
            ordenes::mostrar_biblioteca,
            ordenes::licencias,
            ordenes::ver_codigo,
        ]);
    #[cfg(target_os = "macos")]
    let app = app.on_menu_event(menu::atender);
    app.run(tauri::generate_context!())
        .expect("no se pudo abrir la ventana de Tyto");
}

/// Si la computadora pasa de clara a oscura con Tyto abierto, la barra también cambia.
#[cfg(target_os = "macos")]
fn pintar_con_el_sistema(app: &tauri::App) {
    if let Some(ventana) = app.get_webview_window("main") {
        let barra = ventana.clone();
        ventana.on_window_event(move |evento| {
            if let tauri::WindowEvent::ThemeChanged(tema) = evento {
                ordenes::pintar_barra(&barra, *tema);
            }
        });
    }
}

fn explicar_y_salir(app: &tauri::App, error: &anyhow::Error) -> Result<(), Box<dyn Error>> {
    if let Some(ventana) = app.get_webview_window("main") {
        ventana.hide()?;
    }
    let salir = app.handle().clone();
    app.dialog()
        .message(format!("{error:#}"))
        .title("Tyto no puede abrir la biblioteca")
        .kind(MessageDialogKind::Error)
        .show(move |_| salir.exit(1));
    Ok(())
}
