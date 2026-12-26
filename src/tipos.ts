/** Lo que viaja entre la ventana y Rust. Debe coincidir con `abierto.rs`, `ordenes.rs` y el núcleo. */

/** Un libro como se ve en la biblioteca. */
export type Ficha = {
  id: number;
  titulo: string;
  autor: string;
  paginas: number;
  leidas: number;
  /** De las leídas, las que no se pudieron leer. */
  fallidas: number;
  pausado: boolean;
  dudas: number;
  corregidas: number;
  /** Página en la que se quedó quien revisa. */
  pagina: number | null;
  portada: string | null;
};

export type Aviso =
  | ({ evento: "hoja" } & Hoja)
  | {
      evento: "texto";
      version: number;
      cambios: Cambio[];
      deshacer: boolean;
      rehacer: boolean;
    }
  | { evento: "pagina_fallida"; pagina: number; mensaje: string }
  | { evento: "retomado"; ficha: Ficha; lugar: number | null }
  | { evento: "avance"; ficha: Ficha; leyendo: boolean }
  | { evento: "lectura_detenida"; mensaje: string }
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

/** Los que puede elegir quien revisa. */
export type TipoDeParrafo = "titulo" | "subtitulo" | "texto" | "nota" | "pie_de_foto";

export type Parrafo = {
  tipo: TipoDeParrafo | "imagen" | "tabla" | "formula";
  /** Una imagen tiene una sola, cuyo texto es su descripción. */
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
  | { accion: "cambiar_tipo"; id: number; tipo: TipoDeParrafo }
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

/** Lo que conviene saber antes de exportar. */
export type Resumen = {
  dudas: number;
  capitulos: string[];
  notas_sueltas: number;
  /** Si la portada es la foto de la primera página. */
  cubierta: boolean;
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
