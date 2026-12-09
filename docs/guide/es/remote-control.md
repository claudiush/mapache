# Control remoto (enlaces «Editar en JOSM»)

[English](../remote-control.md) · Español

Mapache es compatible con el protocolo de control remoto de JOSM —activo
por defecto en el puerto local `8111` mientras Mapache está abierto—,
así que los botones «Editar en JOSM» de openstreetmap.org, Osmose,
MapRoulette, el Tasking Manager y otras herramientas se abren
directamente en Mapache.

## Qué puedes hacer

- **Abrir una zona o un objeto**: haz clic en el botón de JOSM de un
  sitio web para que Mapache se centre ahí y descargue los datos de
  openstreetmap.org. Como cualquier descarga, van a la capa activa si
  está vacía (como la que trae Mapache al abrirse) o ya tiene datos de
  openstreetmap.org, y a una capa nueva si tiene datos de otro origen,
  como el servidor de desarrollo; el enlace también puede pedir una capa
  nueva. Si tienes activado el módulo de otro mapa (como
  [OpenGeofiction](modules/geofiction.md)), los enlaces de sus sitios
  cambian a su modo y cargan sus datos. Si un enlace no indica de qué
  sitio procede, en el modo de otro mapa se asume que pertenece a ese
  mapa, y en modo normal Mapache te pregunta a cuál corresponde.
- **Avisos de seguridad**: los enlaces que solo acercan el mapa o
  descargan datos se ejecutan al instante. Los que modifican datos o
  abren recursos externos (añadir etiquetas u objetos, importar datos,
  añadir imágenes desde una URL o abrir un archivo local) esperan tu
  confirmación, ya que cualquier página web puede enviarlos.
- **Enlaces de solo lectura**: si un enlace marca los datos como no
  aptos para subir, Mapache los abre como capa de referencia de solo
  lectura.

## Tasking Manager

Al abrir una tarea del Tasking Manager, su límite se carga como capa de
referencia junto con las imágenes del proyecto, los datos de OSM
alrededor de la tarea y el comentario del conjunto de cambios ya
rellenado con los hashtags del proyecto.

La lista de **Capas** y **Revisar y subir** muestran el nombre de la
tarea y del proyecto con enlaces directos (para bloquearla, marcarla
como mapeada o validarla), y la revisión avisa si modificaste algún
objeto fuera del límite de la tarea.

## Consejos

- Si JOSM está abierto, ocupa el puerto `8111`. En **Ajustes →
  Automatización → Control remoto** puedes desactivar el control remoto
  o volver a intentar enlazar el puerto tras cerrar JOSM.
