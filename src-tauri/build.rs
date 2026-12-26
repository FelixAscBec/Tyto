fn main() {
    // DirectML es para leer con la tarjeta de video, y Tyto no lo usa. Así Windows no lo busca al
    // abrir la app, porque los más antiguos no lo traen.
    if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|entorno| entorno == "msvc") {
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:DirectML.dll");
        println!("cargo:rustc-link-arg-bins=delayimp.lib");
    }
    tauri_build::build();
}
