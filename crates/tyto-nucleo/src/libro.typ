// El diseño del libro. Los datos vienen de `edicion.rs`, y son siempre texto: nunca se evalúan.

#let libro = json("libro.json")
#let tinta-suave = luma(35%)

#set document(
  title: libro.titulo,
  author: if libro.autor == "" { () } else { (libro.autor,) },
)
#let ajustes = libro.ajustes
#let diseno = libro.diseno

// Los demás tamaños van en proporción al del texto, que de fábrica es de 10.5 puntos.
#let tamano(puntos) = ajustes.tamano * puntos / 10.5 * 1pt
#set text(font: diseno.letra.nombres, size: tamano(10.5), lang: "es", hyphenate: ajustes.guiones)
// Hay letras que no traen negrita, y sin esto saldría igual que lo demás.
#show strong: set text(stroke: if diseno.letra.sin_negrita { 0.03em })

// En español la sangría va en todos los párrafos, también en el primero.
#let con-sangria = (amount: 1.3em, all: true)
#let sin-sangria = (amount: 0pt, all: true)
#let separados = ajustes.separacion == "espacio"
#let entre-renglones = diseno.entre_renglones * 1em
#let entre-parrafos = if separados { entre-renglones + 0.75em } else { entre-renglones }
#set par(
  justify: ajustes.justificar,
  leading: entre-renglones,
  spacing: entre-parrafos,
  first-line-indent: if separados { sin-sangria } else { con-sangria },
)

#let margenes = ajustes.margenes
#let interior = margenes.interior * 1mm
#let exterior = margenes.exterior * 1mm
#let superior = margenes.superior * 1mm
#let inferior = margenes.inferior * 1mm
#let ancho-de-la-hoja = diseno.ancho * 1mm
#let alto-de-la-hoja = diseno.alto * 1mm
#set page(
  width: ancho-de-la-hoja,
  height: alto-de-la-hoja,
  margin: (inside: interior, outside: exterior, top: superior, bottom: inferior),
)
#let ancho-del-texto = ancho-de-la-hoja - interior - exterior
#let alto-del-texto = alto-de-la-hoja - superior - inferior

// Para que un capítulo empiece a la derecha puede quedar en blanco la página anterior. Esa va limpia,
// y se reconoce porque nada termina en ella y en la siguiente empieza algo.
#let a-la-derecha = ajustes.capitulos_a_la_derecha
#let empieza = if a-la-derecha [#metadata(none) <empieza>]
#let termina = if a-la-derecha [#metadata(none) <termina>]
#let en-blanco(pagina) = {
  let hay(marca, donde) = query(marca).any(m => m.location().page() == donde)
  a-la-derecha and hay(<empieza>, pagina + 1) and not hay(<termina>, pagina)
}
#let otra-pagina = {
  pagebreak(weak: true, to: if a-la-derecha { "odd" })
  empieza
}

// Portada

// En una hoja más grande, la portada también es más grande.
#let escala = ancho-de-la-hoja / 140mm
#let en-grande = if libro.titulo.clusters().len() > 45 { 22pt } else { 30pt }

#let titulo-y-autor(color) = {
  set text(fill: color, hyphenate: false)
  set par(justify: false, first-line-indent: sin-sangria, leading: 0.5em)
  set align(center)
  if libro.autor != "" {
    text(size: 13pt * escala, tracking: 0.04em, libro.autor)
    v(9mm * escala)
  }
  text(size: en-grande * escala, weight: "semibold", libro.titulo)
}

#if libro.portada.clase == "foto" {
  let foto = image.with("portada.jpg", alt: "Portada")
  let encuadre = libro.encuadre
  page(
    margin: 0pt,
    if encuadre == none {
      foto(width: 100%, height: 100%, fit: "cover")
    } else {
      let (ancho, alto, final) = if encuadre.a_los_lados {
        (50%, 100%, right)
      } else { (100%, 50%, bottom + left) }
      place(top + left, rect(width: ancho, height: alto, fill: rgb(encuadre.antes)))
      place(final, rect(width: ancho, height: alto, fill: rgb(encuadre.despues)))
      align(
        center + horizon,
        if encuadre.a_los_lados { foto(height: 100%) } else { foto(width: 100%) },
      )
    },
  )
  page(align(horizon, titulo-y-autor(black) + termina))
} else {
  let papel = rgb("#f4efe3")
  page(
    margin: 9mm * escala,
    fill: rgb("#2e2748"),
    block(
      width: 100%,
      height: 100%,
      inset: 12mm * escala,
      stroke: 0.7pt + papel.transparentize(45%),
      align(horizon, titulo-y-autor(papel) + termina),
    ),
  )
}

// Cuerpo

#let con-tamano(tamano, cuerpo) = {
  if tamano == none { cuerpo } else { text(size: tamano / 100 * 1em, cuerpo) }
}
#let letras(tramo) = {
  let cuerpo = [#tramo.texto]
  if tramo.cursiva { cuerpo = emph(cuerpo) }
  if tramo.negrita { cuerpo = strong(cuerpo) }
  con-tamano(tramo.tamano, cuerpo)
}
#let parrafos(nota) = nota.parrafos.map(p => p.map(letras).join()).join(parbreak())

#let al-final = ajustes.notas_al_final
#let destino(numero) = label("nota-" + str(numero))
#let origen(numero) = label("llamada-" + str(numero))

#let llamada(nota) = if al-final {
  [#super(link(destino(nota.numero), nota.llamada))#origen(nota.numero)]
} else {
  footnote(numbering: (..) => nota.llamada, parrafos(nota))
}
#let trozos(lista) = {
  for trozo in lista {
    if trozo.clase == "texto" {
      letras(trozo)
    } else { con-tamano(trozo.tamano, llamada(trozo.nota)) }
  }
}

#let lados = (izquierda: left, centro: center, derecha: right, justificado: left)

// Pone el estilo que eligió quien revisó. Un renglón corto no se estira, y centrado no lleva sangría.
#let con-estilo(estilo, lista) = {
  // Si todas sus letras cambian de tamaño, lo que queda libre entre los renglones cambia igual.
  let tamanos = lista.map(trozo => trozo.tamano).dedup()
  let parte = if tamanos.len() == 1 and tamanos.first() != none { tamanos.first() / 100 } else { 1 }
  let parrafo = par(
    leading: entre-renglones * parte,
    spacing: entre-parrafos * parte,
    trozos(lista),
  )
  if estilo.alineacion == none and estilo.sangria == none and not estilo.espacio {
    return parrafo
  }
  let normal = if ajustes.justificar { "justificado" } else { "izquierda" }
  let alineacion = if estilo.alineacion == none { normal } else { estilo.alineacion }
  let al-lado = alineacion in ("centro", "derecha")
  let sangria = if estilo.sangria != none { estilo.sangria } else if al-lado or separados {
    "ninguna"
  } else { "primera" }
  block(
    width: 100%,
    above: if estilo.espacio { 2em } else { auto },
    inset: if sangria == "bloque" { (x: 1.8em) } else { 0pt },
    {
      set align(lados.at(alineacion))
      set par(
        justify: alineacion == "justificado",
        first-line-indent: if sangria == "primera" { con-sangria } else { sin-sangria },
      )
      parrafo
    },
  )
}

#let titulo-alineado(alineacion, cuerpo) = {
  align(if alineacion == none { center } else { lados.at(alineacion) }, cuerpo)
}

// Lo que cabe en un renglón, sin partir palabras.
#let corto(texto) = {
  if texto.clusters().len() <= 62 { return texto }
  let corto = ""
  for palabra in texto.split(" ") {
    if (corto + palabra).clusters().len() > 60 { break }
    corto += palabra + " "
  }
  corto.trim() + "…"
}

#set page(
  header: if ajustes.encabezados {
    context {
      let pagina = here().page()
      let capitulos = query(<capitulo>).filter(c => c.location().page() <= pagina)
      // La página donde empieza un capítulo va limpia.
      if capitulos.len() == 0 or capitulos.last().location().page() == pagina { return }
      if en-blanco(pagina) { return }
      set text(size: tamano(8.5), style: "italic", fill: tinta-suave)
      set par(first-line-indent: sin-sangria)
      set align(center)
      if calc.even(pagina) { corto(libro.titulo) } else { corto(capitulos.last().value) }
    }
  },
  footer: if ajustes.numeros_de_pagina {
    context {
      if en-blanco(here().page()) { return }
      set text(size: tamano(9), fill: tinta-suave)
      set par(first-line-indent: sin-sangria)
      align(center, counter(page).display())
    }
  },
)

#show heading.where(level: 1): it => {
  set text(size: tamano(17), weight: "semibold", hyphenate: false)
  set par(justify: false, first-line-indent: sin-sangria, leading: 0.5em)
  v(22mm)
  block(width: 100%, it.body)
  v(11mm)
}
#let titulo-menor(it, ..letra) = {
  set text(hyphenate: false, ..letra)
  set par(justify: false, first-line-indent: sin-sangria)
  block(width: 100%, above: 1.6em, below: 0.9em, sticky: true, it.body)
}
#show heading.where(level: 2): it => titulo-menor(it, size: tamano(11.5), weight: "semibold")
#show heading.where(level: 3): it => titulo-menor(
  it,
  size: tamano(10.5),
  weight: "regular",
  style: "italic",
)
#show heading.where(level: 4): it => titulo-menor(it, size: tamano(10), weight: "regular")
#set footnote.entry(separator: line(length: 25%, stroke: 0.4pt), gap: 0.5em, indent: 0pt)
#show footnote.entry: set text(size: tamano(8.5))
#show footnote.entry: set par(first-line-indent: sin-sangria)
#show figure: set block(above: 1.4em, below: 1.4em)
#show figure.caption: it => {
  set text(size: tamano(9), style: "italic")
  set par(justify: false, first-line-indent: sin-sangria)
  it.body
}

#let con-titulo = libro.capitulos.filter(c => c.titulo.len() > 0)

#let capitulo-nuevo(nombre, alineacion, cuerpo) = {
  [#metadata(nombre) <capitulo>]
  heading(level: 1, titulo-alineado(alineacion, cuerpo))
}

#if not libro.solo_portada {
  if ajustes.indice and con-titulo.len() > 1 {
    set par(first-line-indent: sin-sangria)
    show outline.entry: it => {
      // El nombre va en una línea y sin las notas que tenga el título.
      let lugar = it.element.location()
      let nombre = query(selector(<capitulo>).before(lugar)).last().value
      block(above: 0.9em, link(lugar, [#nombre #box(width: 1fr, it.fill) #it.page()]))
    }
    outline(depth: 1, title: [Índice])
    termina
  }

  for capitulo in libro.capitulos {
    otra-pagina
    if capitulo.titulo.len() > 0 {
      capitulo-nuevo(
        capitulo.nombre,
        capitulo.alineacion,
        capitulo.titulo.map(trozos).join(linebreak()),
      )
    }
    for (i, pieza) in capitulo.piezas.enumerate() {
      if pieza.at("estilo", default: (:)).at("salto", default: false) { pagebreak(weak: true) }
      // Para saber en qué página quedó cada párrafo.
      if i < capitulo.parrafos.len() [#metadata(capitulo.parrafos.at(i)) <parrafo>]
      if pieza.clase == "parrafo" {
        con-estilo(pieza.estilo, pieza.trozos)
      } else if pieza.clase == "subtitulo" {
        heading(
          level: pieza.nivel,
          titulo-alineado(pieza.estilo.alineacion, trozos(pieza.trozos)),
        )
      } else if pieza.clase == "figura" {
        // Ninguna imagen es más alta que la página.
        let ancho = calc.min(
          ancho-del-texto * pieza.ancho,
          alto-del-texto * 0.82 / pieza.proporcion,
        )
        let lado = pieza.estilo.alineacion
        show figure: set align(if lado == none { center } else { lados.at(lado) })
        figure(
          image("imagenes/" + str(pieza.imagen) + ".jpg", width: ancho, alt: pieza.descripcion),
          caption: if pieza.pie.len() > 0 { trozos(pieza.pie) },
          numbering: none,
        )
      } else if pieza.clase == "nota_suelta" and not al-final {
        set text(size: tamano(8.5))
        set par(first-line-indent: sin-sangria)
        block(above: 1.1em, below: 1.1em, inset: (left: 1.3em), {
          if pieza.nota.llamada != "" [#pieza.nota.llamada ]
          parrafos(pieza.nota)
        })
      }
    }
    termina
  }

  if al-final and libro.notas.len() > 0 {
    otra-pagina
    capitulo-nuevo("Notas", none, [Notas])
    set text(size: tamano(9))
    set par(first-line-indent: sin-sangria)
    for capitulo in libro.notas {
      if capitulo.capitulo != "" {
        block(
          above: 1.6em,
          below: 0.9em,
          sticky: true,
          text(weight: "semibold", hyphenate: false, capitulo.capitulo),
        )
      }
      for (nota, enlazada) in capitulo.notas {
        let numero = if enlazada { link(origen(nota.numero), nota.llamada) } else { nota.llamada }
        [#block(
            above: 0.8em,
            below: 0.8em,
            grid(columns: (1.9em, 1fr), numero, parrafos(nota)),
          )#destino(nota.numero)]
      }
    }
  }
}
