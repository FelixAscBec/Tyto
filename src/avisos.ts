/** Lo que cuenta el lector en Rust. Debe coincidir con `Aviso` en `src-tauri/src/lectura.rs`. */
export type Aviso =
  | { evento: "abierto"; paginas: number }
  | {
      evento: "pagina";
      numero: number;
      imagenes: string[];
      desde: number;
      parrafos: Parrafo[];
      renglones_perdidos: number;
    }
  | { evento: "pagina_fallida"; numero: number; mensaje: string }
  | { evento: "terminado"; detenido: boolean }
  | { evento: "error"; mensaje: string };

export type Parrafo = {
  tipo: "titulo" | "subtitulo" | "texto" | "nota" | "imagen" | "tabla" | "formula";
  texto: string;
  recorte: string | null;
};
