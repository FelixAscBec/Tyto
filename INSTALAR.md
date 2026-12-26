# Instalar Tyto

Descarga el archivo de tu sistema desde
[la última versión](https://github.com/FelixAscBec/Tyto/releases/latest).

| Sistema | Archivo |
| --- | --- |
| Windows 10 u 11, de 64 bits | `Tyto_…_x64-setup.exe` |
| Mac con Apple Silicon (M1 o posterior) y macOS 13.4 o posterior | `Tyto_…_aarch64.dmg` |
| Ubuntu 24.04, Debian 13 o posterior | `Tyto_…_amd64.deb` |
| Fedora 40 o posterior | `Tyto-…x86_64.rpm` |
| Otra distribución de Linux reciente | `Tyto_…_amd64.AppImage` |

No funciona en Mac con procesador Intel ni en Ubuntu 22.04.

Cada archivo pesa entre 200 y 300 MB porque trae todo lo necesario para leer. Ya instalada, Tyto no
usa internet. Recomendamos 8 GB de memoria: al leer usa unos 3.7 GB.

## Por qué aparece un aviso

Windows y macOS avisan cuando una app no está firmada. La firma se paga cada año, y Tyto es gratis,
así que todavía no la tiene. El aviso no significa que encontraron algo malo.

Descárgala solo de la página de arriba. Si quieres comprobar el archivo, compara su huella con la de
`SHA256SUMS.txt`, que está junto a los instaladores.

## Windows

1. Abre el archivo que descargaste.
2. Si aparece «Windows protegió su PC», elige **Más información** y luego **Ejecutar de todas formas**.
3. Sigue los pasos. No hace falta ser administrador.

- Windows 11 y casi todos los Windows 10 ya traen WebView2, que dibuja la ventana. Si falta, el
  instalador lo descarga: solo en ese caso necesita internet.
- Si tienes activado el Control inteligente de aplicaciones, Windows 11 bloquea las apps sin firma y no
  permite hacer una excepción.

## macOS

1. Abre el archivo y arrastra Tyto a la carpeta Aplicaciones.
2. Abre Tyto. macOS dirá que no pudo verificarla. Cierra el aviso sin mover la app a la papelera.
3. Entra a **Ajustes del Sistema → Privacidad y seguridad**. En algunos países se llama
   Configuración del Sistema.
4. Baja hasta Seguridad y elige **Abrir igualmente**, junto al nombre de Tyto. El botón aparece
   durante una hora después del paso 2.
5. Confirma con tu contraseña o Touch ID.

Solo se hace una vez por versión.

## Linux

En Ubuntu o Debian:

```bash
sudo apt install ./Tyto_*_amd64.deb
```

En Fedora:

```bash
sudo dnf install ./Tyto-*.x86_64.rpm
```

El AppImage no se instala. Dale permiso para ejecutarse y ábrelo:

```bash
chmod +x Tyto_*_amd64.AppImage
```

```bash
./Tyto_*_amd64.AppImage
```

## Actualizar

Tyto no busca versiones nuevas. Descarga la más reciente e instálala encima: tus libros se quedan.

## Desinstalar

- **Windows**: Configuración → Aplicaciones. Si marcas la casilla para eliminar los datos de la app,
  también se borran tus libros.
- **macOS**: mueve Tyto a la papelera.
- **Linux**: `sudo apt remove tyto` o `sudo dnf remove tyto`. El AppImage solo se borra.

Tus libros se quedan en la computadora. [Aquí está la carpeta](README.md#dónde-se-guardan-los-libros),
por si también quieres borrarlos.
