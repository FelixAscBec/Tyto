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
      /** Dudas por resolver, y cuántas se resolvieron ya. */
      dudas: number;
      resueltas: number;
      /** Si es la respuesta a lo que pidió la ventana, y no una página que se acaba de leer. */
      pedido: boolean;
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
export type TipoDeParrafo =
  | "titulo"
  | "subtitulo"
  | "apartado"
  | "subapartado"
  | "texto"
  | "nota"
  | "pie_de_foto";

export type Alineacion = "izquierda" | "centro" | "derecha" | "justificado";
export type Sangria = "primera" | "ninguna" | "bloque";

export type Estilo = {
  alineacion: Alineacion | null;
  sangria: Sangria | null;
  /** Un renglón en blanco antes. */
  espacio: boolean;
  /** Empieza en una página nueva. */
  salto: boolean;
  /** Qué parte del ancho del texto ocupa una imagen, de 10 a 100. Sin él, la de la foto. */
  ancho: number | null;
};

export type CambioDeEstilo =
  | { cambio: "alineacion"; valor: Alineacion | null }
  | { cambio: "sangria"; valor: Sangria | null }
  | { cambio: "espacio" | "salto"; valor: boolean }
  | { cambio: "ancho"; valor: number | null }
  | { cambio: "quitar" };

export type Parrafo = {
  /** No cambia aunque se quite su primera palabra. */
  id: number;
  estilo: Estilo;
  tipo: TipoDeParrafo | "imagen" | "tabla" | "formula";
  /** Una imagen tiene una sola, cuyo texto es su descripción. */
  palabras: Palabra[];
  recorte: string | null;
  /** Si no es la imagen de la foto, sino otra que se puso en su lugar. */
  reemplazada: boolean;
  /** Si es una imagen que no estaba en la foto. */
  agregada: boolean;
};

export type Palabra = {
  id: number;
  texto: string;
  /** El tamaño va en porcentaje del que le toca a su párrafo. Sin él, es ese. */
  enfasis: { cursiva: boolean; negrita: boolean; tamano: number | null };
  lugares: Lugar[];
  duda: Duda | null;
};

/** En fracciones del ancho y el alto de la hoja. */
export type Lugar = { hoja: number; x: number; y: number; ancho: number; alto: number };

export type Signo = "exclamacion" | "raya";

export type Duda =
  | { clase: "desconocida" }
  | { clase: "letras"; letras: number[] }
  | { clase: "signo"; signo: Signo; texto: string }
  /** Parece la llamada de una nota, y no se sabe de cuál. */
  | { clase: "llamada" };

export type Accion =
  | { accion: "escribir" | "escribir_en_todas"; id: number; texto: string }
  | { accion: "aceptar" | "agregar_al_vocabulario"; id: number }
  | { accion: "separar_parrafo" | "unir_parrafo"; id: number }
  /** Aquí los párrafos van por su número, y no por el de una palabra. */
  | { accion: "escribir_parrafos"; desde: number; hasta: number; textos: string[] }
  | { accion: "cambiar_tipo"; ids: number[]; tipo: TipoDeParrafo }
  | { accion: "dar_estilo"; ids: number[]; estilo: CambioDeEstilo }
  | { accion: "dar_enfasis"; ids: number[]; cursiva?: boolean; negrita?: boolean }
  | { accion: "dar_tamano"; ids: number[]; tamano: number | null }
  | { accion: "mover_parrafos"; ids: number[]; sentido: "arriba" | "abajo" }
  | { accion: "poner_imagen"; id: number; archivo: string | null }
  | { accion: "aceptar_signos"; signo: Signo }
  | { accion: "reemplazar"; consulta: Consulta; elegidas: number[] }
  /** Las notas se numeran solas después de cada cambio, menos mientras alguien escribe. */
  | { accion: "deshacer" | "rehacer" | "numerar_notas" };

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
  /** Cómo sale este libro, y cómo salen los que no tienen nada propio. */
  ajustes: Ajustes;
  generales: Ajustes;
};

/** En milímetros. El interior es el del lomo. */
export type Margenes = Record<"interior" | "exterior" | "superior" | "inferior", number>;

/** Una letra de la computadora. */
export type LetraInstalada = { nombre: string; cursiva: boolean };

/** Cómo es el PDF. En un EPUB lo decide quien lee. */
export type Diseno = {
  hoja: "libro" | "a5" | "media_carta" | "seis_por_nueve" | "a4" | "carta";
  margenes: Margenes;
  /** «libertinus», «computer_modern» o el nombre de una letra de la computadora. */
  letra: string;
  /** En puntos. */
  tamano: number;
  interlineado: "compacto" | "normal" | "amplio" | "doble";
  separacion: "sangria" | "espacio";
  justificar: boolean;
  guiones: boolean;
  numeros_de_pagina: boolean;
  encabezados: boolean;
  indice: boolean;
  capitulos_a_la_derecha: boolean;
};

export type Ajustes = Diseno & {
  notas_al_final: boolean;
  /** Si la portada es la foto de la primera página. Sin decirlo, decide Tyto. */
  cubierta: boolean | null;
};

export type Formato = "epub" | "pdf";

/** Lo que se elige una vez para toda la app. */
export type Configuracion = {
  exportar: Ajustes;
  formato: Formato;
  apariencia: "sistema" | "clara" | "oscura";
  /** El tamaño del texto en la ventana, en píxeles. */
  letra: number;
  al_abrir: "revisar" | "editar";
  leer_al_agregar: boolean;
  /** Las llamadas de las notas como un número elevado, y no entre paréntesis. */
  llamadas_elevadas: boolean;
};

/** Qué PDF se quiere ver. Lo que es `null` va como está guardado. */
export type PedidoDeVista = {
  ajustes: Ajustes | null;
  titulo: string | null;
  autor: string | null;
  /** La palabra en la que se está trabajando, para mostrar dónde quedó. */
  lugar: number | null;
};

export type VistaCompuesta = {
  turno: number;
  paginas: number;
  /** De cada página, en milímetros. */
  ancho: number;
  alto: number;
  lugar: LugarImpreso;
};

/** Un lugar del PDF: la página, contando desde 1, y qué tan abajo, de 0 a 1. */
export type LugarImpreso = { pagina: number; altura: number };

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
