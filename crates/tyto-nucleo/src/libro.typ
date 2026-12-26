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

#let margenes = libro.ajustes.margenes
#let interior = margenes.interior * 1mm
#let exterior = margenes.exterior * 1mm
#let superior = margenes.superior * 1mm
#let inferior = margenes.inferior * 1mm
#set page(
  width: 140mm,
  height: 210mm,
  margin: (inside: interior, outside: exterior, top: superior, bottom: inferior),
)
#let ancho-del-texto = 140mm - interior - exterior
#let alto-del-texto = 210mm - superior - inferior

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

#let letras(tramo) = {
  let cuerpo = [#tramo.texto]
  if tramo.cursiva { cuerpo = emph(cuerpo) }
  if tramo.negrita { cuerpo = strong(cuerpo) }
  cuerpo
}
#let parrafos(nota) = nota.parrafos.map(p => p.map(letras).join()).join(parbreak())

#let al-final = libro.ajustes.notas_al_final
#let destino(numero) = label("nota-" + str(numero))
#let origen(numero) = label("llamada-" + str(numero))

#let llamada(nota) = if al-final {
  [#super(link(destino(nota.numero), nota.llamada))#origen(nota.numero)]
} else {
  footnote(numbering: (..) => nota.llamada, parrafos(nota))
}
#let trozos(lista) = {
  for trozo in lista {
    if trozo.clase == "texto" { letras(trozo) } else { llamada(trozo.nota) }
  }
}

#let lados = (izquierda: left, centro: center, derecha: right, justificado: left)

// Pone el estilo que eligió quien revisó. Un renglón corto no se estira, y centrado no lleva sangría.
#let con-estilo(estilo, cuerpo) = {
  if estilo.alineacion == none and estilo.sangria == none and not estilo.espacio {
    return par(cuerpo)
  }
  let alineacion = if estilo.alineacion == none { "justificado" } else { estilo.alineacion }
  let al-lado = alineacion in ("centro", "derecha")
  let sangria = if estilo.sangria != none { estilo.sangria } else if al-lado { "ninguna" } else {
    "primera"
  }
  block(
    width: 100%,
    above: if estilo.espacio { 2em } else { auto },
    inset: if sangria == "bloque" { (x: 1.8em) } else { 0pt },
    {
      set align(lados.at(alineacion))
      set par(
        justify: alineacion == "justificado",
        first-line-indent: if sangria == "primera" { (amount: 1.3em, all: true) } else {
          sin-sangria
        },
      )
      par(cuerpo)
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
  block(width: 100%, it.body)
  v(11mm)
}
#let titulo-menor(it, ..letra) = {
  set text(hyphenate: false, ..letra)
  set par(justify: false, first-line-indent: sin-sangria)
  block(width: 100%, above: 1.6em, below: 0.9em, sticky: true, it.body)
}
#show heading.where(level: 2): it => titulo-menor(it, size: 11.5pt, weight: "semibold")
#show heading.where(level: 3): it => titulo-menor(it, size: 10.5pt, weight: "regular", style: "italic")
#show heading.where(level: 4): it => titulo-menor(it, size: 10pt, weight: "regular")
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

#let capitulo-nuevo(nombre, alineacion, cuerpo) = {
  [#metadata(nombre) <capitulo>]
  heading(level: 1, titulo-alineado(alineacion, cuerpo))
}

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
      capitulo-nuevo(
        capitulo.nombre,
        capitulo.alineacion,
        capitulo.titulo.map(trozos).join(linebreak()),
      )
    }
    for pieza in capitulo.piezas {
      if pieza.clase == "parrafo" {
        con-estilo(pieza.estilo, trozos(pieza.trozos))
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
        set text(size: 8.5pt)
        set par(first-line-indent: sin-sangria)
        block(above: 1.1em, below: 1.1em, inset: (left: 1.3em), {
          if pieza.nota.llamada != "" [#pieza.nota.llamada ]
          parrafos(pieza.nota)
        })
      }
    }
  }

  if al-final and libro.notas.len() > 0 {
    pagebreak(weak: true)
    capitulo-nuevo("Notas", none, [Notas])
    set text(size: 9pt)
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
