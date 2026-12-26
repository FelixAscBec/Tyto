/** Lo que viaja entre la ventana y Rust. Debe coincidir con `abierto.rs` y `revision.rs`. */

export type Aviso =
  | { evento: "abierto"; paginas: number }
  | ({ evento: "hoja" } & Hoja)
  | {
      evento: "texto";
      version: number;
      cambios: Cambio[];
      deshacer: boolean;
      rehacer: boolean;
    }
  | { evento: "pagina_leida"; pagina: number }
  | { evento: "pagina_fallida"; pagina: number; mensaje: string }
  | { evento: "terminado"; detenido: boolean }
  | { evento: "error"; mensaje: string };

export type Hoja = {
  pagina: number;
  imagen: string;
  ancho: number;
  alto: number;
  renglones_perdidos: number;
};

/** Se quitan `quitar` párrafos desde `desde` y se ponen estos. */
export type Cambio = { desde: number; quitar: number; parrafos: Parrafo[] };

export type Parrafo = {
  tipo: "titulo" | "subtitulo" | "texto" | "nota" | "imagen" | "tabla" | "formula";
  palabras: Palabra[];
  recorte: string | null;
};

export type Palabra = { id: number; texto: string; lugares: Lugar[]; duda: Duda | null };

/** En fracciones del ancho y el alto de la hoja. */
export type Lugar = { hoja: number; x: number; y: number; ancho: number; alto: number };

export type Signo = "exclamacion" | "raya";

export type Duda =
  | { clase: "desconocida" }
  | { clase: "letras"; letras: number[] }
  | { clase: "signo"; signo: Signo; texto: string };

export type Accion =
  | { accion: "escribir" | "escribir_en_todas"; id: number; texto: string }
  | { accion: "aceptar" | "agregar_al_vocabulario"; id: number }
  | { accion: "separar_parrafo" | "unir_parrafo"; id: number }
  | { accion: "aceptar_signos"; signo: Signo }
  | { accion: "reemplazar"; consulta: Consulta; elegidas: number[] }
  | { accion: "deshacer" | "rehacer" };

export type Detalle = {
  original: string | null;
  sugerencias: string[];
  iguales: number;
  signos_iguales: number;
  empieza_parrafo: boolean;
};

export type Consulta = {
  buscar: string;
  reemplazar: string;
  distinguir_mayusculas: boolean;
  palabra_completa: boolean;
};

export type Coincidencia = {
  palabras: number[];
  antes: string;
  encontrado: string;
  reemplazo: string;
  despues: string;
};
