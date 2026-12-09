# Dibujo de precisión (módulo)

[English](../../modules/precision-shapes.md) · Español

Diseña áreas sobre una cuadrícula en metros —lados exactos, vértices
alineados, simetría y huecos— y colócalas después en el mapa. Activa el
módulo en **Ajustes → Módulos** y pulsa el icono de la brújula en la
barra superior (o ejecuta `Ctrl+K` / `⌘K` → **Dibujo de precisión**).
Cada vez que se abre empieza de cero, con las áreas seleccionadas o con
un diseño vacío (al cerrarla se descarta el diseño que tenía).

![La ventana Dibujo de precisión con un edificio abierto desde el mapa: sus lados y ángulos medidos, y su tamaño y giro en números](../images/precision-shapes.jpg)

## Dibujar

- **Crear formas**: añade un rectángulo de `A × B`, un polígono regular
  de `N` lados o dibuja una forma vértice a vértice, con huecos
  interiores si hace falta (como un patio). Un mismo diseño puede
  combinar varias formas.
- **Vértices exactos**: haz clic en cualquier vértice para introducir
  sus coordenadas, la longitud del lado siguiente y su ángulo interior;
  haz doble clic sobre un lado para insertar un vértice nuevo.
- **Alinear y transformar**: selecciona varios vértices y usa
  **Nivelar** (alinear en horizontal), **Aplomar** (alinear en vertical)
  o **Repartir** (espaciar por igual); **Reflejar** voltea la forma
  activa. También puedes ajustar numéricamente la posición, tamaño, giro
  e inclinación de toda la forma.
- **Guías y ejes**: **Cotas** muestra longitudes, ángulos y dimensiones
  generales; **Simetría** mueve vértices simétricos a la vez; **Ejes**
  gira los ejes de trabajo (al abrir un edificio existente desde el
  mapa, los ejes se alinean automáticamente con su lado mayor).

La ventana tiene su propio historial de deshacer (`Ctrl+Z` / `⌘Z` y
`Ctrl+⇧+Z` / `⇧⌘Z` mientras el puntero esté sobre ella).

## Calcar

**Debajo** muestra las imágenes actuales del mapa bajo el plano de
trabajo, y **Foto…** carga un plano o croquis propio. Usa **Calibrar**
para escalar la foto a partir de dos puntos cuya distancia real
conoces.

## Colocar y editar áreas en el mapa

**Colocar con un clic en el mapa** o **Colocar en el centro del mapa**
insertan cada forma como una vía cerrada sin etiquetas (o como un
multipolígono si tiene huecos); después elige su preajuste y etiquetas.

También puedes perfeccionar áreas que ya están en el mapa: selecciona
vías cerradas o multipolígonos y pulsa el icono de la brújula para
abrirlos aquí. **Aplicar de nuevo al mapa** vuelca tus cambios sobre
esos mismos objetos en un solo paso deshacible conservando todas sus
etiquetas. **Convertir en diseño nuevo** lo desvincula de los objetos
originales para poder colocarlo como una forma nueva.

> [!TIP]
> No se puede añadir un hueco directamente a un área mapeada como una
> sola vía cerrada; conviértela primero en multipolígono (o desvincúlala
> como diseño nuevo para que Mapache cree un multipolígono al
> colocarla).
