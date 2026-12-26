// El diseño del libro. Los datos vienen de `edicion.rs`, y son siempre texto: nunca se evalúan.

#let libro = json("libro.json")
#let tinta-suave = luma(35%)

#set document(
  title: libro.titulo,
  author: if libro.autor == "" { () } else { (libro.autor,) },
)
#set text(font: "Libertinus Serif", size: 10.5pt, lang: "es", hyphenate: true)
// En español la sangría va en todos los párrafos, también en el primero.
#set par(
  justify: true,
  leading: 0.62em,
  spacing: 0.62em,
  first-line-indent: (amount: 1.3em, all: true),
)
#let sin-sangria = (amount: 0pt, all: true)
#set page(width: 140mm, height: 210mm, margin: (x: 18mm, top: 21mm, bottom: 20mm))

// Portada

#let en-grande = if libro.titulo.clusters().len() > 45 { 22pt } else { 30pt }

#let titulo-y-autor(color) = {
  set text(fill: color, hyphenate: false)
  set par(justify: false, first-line-indent: sin-sangria, leading: 0.5em)
  set align(center)
  if libro.autor != "" {
    text(size: 13pt, tracking: 0.04em, libro.autor)
    v(9mm)
  }
  text(size: en-grande, weight: "semibold", libro.titulo)
}

#if libro.portada.clase == "foto" {
  page(margin: 0pt, image("portada.jpg", width: 100%, height: 100%, fit: "cover", alt: "Portada"))
  page(align(horizon, titulo-y-autor(black)))
} else {
  let papel = rgb("#f4efe3")
  page(
    margin: 9mm,
    fill: rgb("#2e2748"),
    block(
      width: 100%,
      height: 100%,
      inset: 12mm,
      stroke: 0.7pt + papel.transparentize(45%),
      align(horizon, titulo-y-autor(papel)),
    ),
  )
}

// Cuerpo

#let notas(nota) = footnote(
  numbering: (..) => nota.llamada,
  nota.parrafos.map(p => [#p]).join(parbreak()),
)
#let trozos(lista) = {
  for trozo in lista {
    if trozo.clase == "texto" [#trozo.texto] else { notas(trozo.nota) }
  }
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
  header: context {
    let pagina = here().page()
    let capitulos = query(<capitulo>).filter(c => c.location().page() <= pagina)
    // La página donde empieza un capítulo va limpia.
    if capitulos.len() == 0 or capitulos.last().location().page() == pagina { return }
    set text(size: 8.5pt, style: "italic", fill: tinta-suave)
    set par(first-line-indent: sin-sangria)
    set align(center)
    if calc.even(pagina) { corto(libro.titulo) } else { corto(capitulos.last().value) }
  },
  footer: context {
    set text(size: 9pt, fill: tinta-suave)
    set par(first-line-indent: sin-sangria)
    align(center, counter(page).display())
  },
)

#show heading.where(level: 1): it => {
  set text(size: 17pt, weight: "semibold", hyphenate: false)
  set par(justify: false, first-line-indent: sin-sangria, leading: 0.5em)
  v(22mm)
  block(width: 100%, align(center, it.body))
  v(11mm)
}
#show heading.where(level: 2): it => {
  set text(size: 11.5pt, weight: "semibold", hyphenate: false)
  set par(justify: false, first-line-indent: sin-sangria)
  block(width: 100%, above: 1.6em, below: 0.9em, sticky: true, align(center, it.body))
}
#set footnote.entry(separator: line(length: 25%, stroke: 0.4pt), gap: 0.5em, indent: 0pt)
#show footnote.entry: set text(size: 8.5pt)
#show footnote.entry: set par(first-line-indent: sin-sangria)
#show figure: set block(above: 1.4em, below: 1.4em)
#show figure.caption: it => {
  set text(size: 9pt, style: "italic")
  set par(justify: false, first-line-indent: sin-sangria)
  it.body
}

#let con-titulo = libro.capitulos.filter(c => c.titulo.len() > 0)

#if not libro.solo_portada {
  if con-titulo.len() > 1 {
    set par(first-line-indent: sin-sangria)
    show outline.entry: it => {
      // El nombre va en una línea y sin las notas que tenga el título.
      let lugar = it.element.location()
      let nombre = query(selector(<capitulo>).before(lugar)).last().value
      block(above: 0.9em, link(lugar, [#nombre #box(width: 1fr, it.fill) #it.page()]))
    }
    outline(depth: 1, title: [Índice])
  }

  for capitulo in libro.capitulos {
    pagebreak(weak: true)
    if capitulo.titulo.len() > 0 {
      [#metadata(capitulo.nombre) <capitulo>]
      heading(level: 1, capitulo.titulo.map(trozos).join(linebreak()))
    }
    for pieza in capitulo.piezas {
      if pieza.clase == "parrafo" {
        par(trozos(pieza.trozos))
      } else if pieza.clase == "subtitulo" {
        heading(level: 2, trozos(pieza.trozos))
      } else if pieza.clase == "figura" {
        // Ninguna imagen es más alta que la página.
        let ancho = calc.min(104mm * pieza.ancho, 140mm / pieza.proporcion)
        figure(
          image("imagenes/" + str(pieza.imagen) + ".jpg", width: ancho, alt: pieza.descripcion),
          caption: if pieza.pie.len() > 0 { trozos(pieza.pie) },
          numbering: none,
        )
      } else if pieza.clase == "nota_suelta" {
        set text(size: 8.5pt)
        set par(first-line-indent: sin-sangria)
        block(above: 1.1em, below: 1.1em, inset: (left: 1.3em), {
          if pieza.nota.llamada != "" [#pieza.nota.llamada ]
          pieza.nota.parrafos.map(p => [#p]).join(parbreak())
        })
      }
    }
  }
}
