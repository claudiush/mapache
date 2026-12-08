# Automatización

[English](../automation.md) · Español

> [!IMPORTANT]
> **Con la automatización es fácil hacer cambios grandes, y OpenStreetMap
> tiene reglas para ellos.** Cambiar muchos objetos a la vez (con una
> macro, un programa o un agente de IA) es una edición automatizada, y la
> comunidad espera que se acuerde antes. Las ediciones automatizadas
> hechas sin cuidado son difíciles de deshacer y se tratan como
> vandalismo. Antes de subir cambios así, ten en cuenta lo siguiente:
>
> - Sigue el [código de conducta de ediciones
>   automatizadas](https://wiki.openstreetmap.org/wiki/ES:Automated_Edits_code_of_conduct).
>   Documenta en la wiki lo que piensas hacer, coméntalo con la comunidad
>   a la que afecta (el [foro de OSM](https://community.openstreetmap.org)
>   y los canales de tu país o tu ciudad) y espera a que haya consenso.
> - Si los datos vienen de otra fuente, también se aplican las [guías de
>   importación](https://wiki.openstreetmap.org/wiki/ES:Import/Guidelines),
>   y su licencia tiene que ser compatible con la de OpenStreetMap.
> - Revisa cada cambio antes de subirlo. Eres responsable de lo que
>   subes, sin importar quién hizo la edición —aunque haya sido un agente
>   de IA.
>
> Las correcciones que revisas una a una son mapeo normal. Si tienes
> dudas, pregunta antes. Consulta también las [buenas
> prácticas](https://wiki.openstreetmap.org/wiki/ES:Good_practice).

Todo lo que hace la interfaz es una acción, y esas mismas acciones
funcionan sin ventana desde un agente de IA, desde la línea de comandos
o desde tus propios scripts. Ejecuta `mapache-cli actions` para verlas
todas. Ni los agentes de IA ni `mapache-cli` suben ediciones a OSM por
su cuenta: subir cambios siempre se hace desde la aplicación después de
revisarlos.

`mapache-cli` viene incluido con Mapache. En Linux y Windows está junto
a `mapache`; en macOS se encuentra dentro del paquete de la app, en
`/Applications/Mapache.app/Contents/MacOS/mapache-cli`. Usa su ruta
completa o añade esa carpeta a tu `PATH`.

## Agentes de IA (MCP)

`mapache-cli mcp` es un servidor de
[Model Context Protocol](https://modelcontextprotocol.io) sobre `stdio`
para que cualquier cliente MCP pueda trabajar contigo en Mapache. No lo
ejecutas a mano en una terminal: registras el comando en tu cliente MCP
y es el cliente quien lanza `mapache-cli mcp` cuando hablas con el
agente.

En **Ajustes → Automatización** (también en **Automatización → Agentes
de IA**), bajo **Conectar un cliente MCP**, Mapache genera la
configuración exacta con la ruta completa de `mapache-cli` en tu equipo
y los permisos que elijas —tanto en JSON como en formato de comando y
argumentos—. Cópiala en la configuración del cliente y reinícialo.

Para ver el **tutorial paso a paso completo** —con rutas exactas, escape
de JSON, avisos de seguridad en el primer arranque y diferencias entre
**Linux, Windows y macOS**—, consulta [Agentes de IA
(MCP)](ai-agents.md).

Desde **Ajustes → Automatización** puedes:

- **Activar o desactivar los agentes**: si están desactivados, cualquier
  agente que intente conectarse recibe un aviso indicando dónde
  activarlos.
- **Controlar permisos**: elige qué pueden hacer además de trabajar con
  los datos abiertos actualmente (leer o guardar archivos y usar la
  red). Si un agente necesita un permiso que no le diste, Mapache te lo
  pregunta en ese instante.
- **Pedir confirmación al conectar**: decide si Mapache pregunta antes
  de aceptar cada cliente (con opción de recordar esa decisión).
- **Supervisar agentes activos**: consulta los agentes conectados, pulsa
  **Desconectar** en cualquiera de ellos (también figuran en la barra de
  estado) y revisa **Actividad reciente**.

Con Mapache abierto, el agente se conecta mediante un puente local
protegido con token y trabaja directamente sobre los datos que tienes
cargados (`"mode": "app"`). Sus ediciones aparecen en vivo en el mapa y
se marcan como suyas en **Historial**. En **Cambios por subir**, las
ediciones de cada agente se agrupan aparte debajo de las tuyas, con un
botón **Deshacer sus cambios**; un icono de persona marca los objetos
modificados tanto por ti como por el agente, y la ventana de revisión te
avisa de que un agente realizó parte de los cambios. Si Mapache está
cerrado, el agente trabaja en una sesión independiente (`"mode": "own"`)
con los permisos `--allow` configurados en tu cliente MCP.

Todas las acciones y herramientas MCP están documentadas en
[Acciones y herramientas MCP](actions-and-mcp.md).

## Listas de acciones y macros

`mapache-cli do` ejecuta una secuencia de acciones una tras otra. Por
ejemplo, este comando exporta a GeoJSON las tiendas sin horario de
apertura para comprobarlas en tu próximo paseo:

```sh
mapache-cli do file.open '{"path":"city.osm.pbf"}' \
               selection.query '{"query":"shop -opening_hours"}' \
               data.export_geojson '{"path":"to-visit.geojson"}'
```

En Windows PowerShell, escribe el comando en una sola línea (o usa la
tilde grave `` ` `` en lugar de `\`) y escapa las comillas dobles
internas con `\"` si tu consola las elimina; en Símbolo del sistema
(`cmd.exe`), encierra cada JSON entre comillas dobles escapando las
internas como `\"`.

También puedes grabar y repetir listas de acciones dentro de la app como
**macros**:

- **Automatización → Guardar pasos como macro…** muestra las acciones de
  tu sesión y guarda las que marques. Abrir o guardar archivos y las
  descargas vienen desmarcadas por defecto para que la macro funcione
  sobre la capa que tengas abierta al ejecutarla.
- **Automatización → Ejecutar macro…** te muestra qué hace la macro —y
  si toca archivos o la red— antes de ejecutarla, y después informa del
  resultado. Sus ediciones se agrupan en un único paso que puedes
  deshacer. Si una macro modifica 10 objetos o más, te recuerda que se
  trata de una edición automatizada, y **Revisar y subir** ofrece marcar
  así el conjunto de cambios
  ([Comprobar y subir](checking-and-uploading.md)).

## Para programadores (`serve`)

`mapache-cli serve` lee una acción en JSON por cada línea de `stdin` y
devuelve una respuesta en JSON por cada línea de `stdout`, manteniendo
viva la sesión entre llamadas. A diferencia de `do`, tu programa puede
inspeccionar cada respuesta antes de decidir el siguiente paso.

Si solo necesitas leer datos de OSM, Python ya cuenta con bibliotecas
dedicadas (`pyosmium`, `osmnx`); `serve` resulta útil para aprovechar lo
que sabe Mapache: su validador (con tus reglas), sus herramientas de
edición, los preajustes, las marcas y los módulos. Este script guarda en
un CSV cada problema detectado por el validador junto con la corrección
propuesta:

```python
import csv
import json
import subprocess

proc = subprocess.Popen(
    ['mapache-cli', 'serve'],
    stdin=subprocess.PIPE,
    stdout=subprocess.PIPE,
    text=True,
)


def call_action(action, **params):
    proc.stdin.write(json.dumps({'action': action, 'params': params}) + '\n')
    proc.stdin.flush()
    return json.loads(proc.stdout.readline())['ok']


call_action('file.open', path='city.osm')
with open('issues.csv', 'w', newline='') as handle:
    writer = csv.writer(handle)
    writer.writerow(['severity', 'message', 'objects', 'fix'])
    for issue in call_action('data.validate', scope='all'):
        fix = issue['fix']['label'] if issue['fix'] else ''
        writer.writerow([issue['severity'], issue['message'], ' '.join(issue['ids']), fix])
```

Si ejecutas `serve` desde un programa que no escribiste tú, limita su
acceso con `--allow files,network` o `--allow none`.

## Comandos de `mapache-cli`

| Comando | Qué hace |
| --- | --- |
| `mapache-cli actions [palabras]` | Lista las acciones (que coinciden en ID, nombre o categoría) con sus parámetros y permisos necesarios |
| `mapache-cli describe <acción>` | Muestra el detalle completo de una acción: descripción, parámetros y alcance |
| `mapache-cli do <acción> [json] …` | Ejecuta una secuencia de acciones en orden |
| `mapache-cli macro <archivo.json>` | Ejecuta una macro guardada desde la app |
| `mapache-cli serve [--allow …]` | Interfaz JSON línea a línea persistente para scripts y programas |
| `mapache-cli mcp [--allow …]` | Inicia el servidor MCP para agentes de IA |
| `mapache-cli login [--notes]`, `logout [<usuario>]`, `whoami` | Gestiona tus cuentas de OSM compartidas con la app (`--notes` solicita permiso para editar notas de OSM) |
| `mapache-cli stats <archivo>…` | Mide cuánto tardan en cargarse los archivos |

Ejecutar `mapache-cli` sin argumentos imprime esta lista de comandos.

### Variables de entorno

- `MAPACHE_OSM_TOKEN` y `MAPACHE_OSM_SERVER`: autentican ejecuciones en
  scripts sin usar el archivo de cuentas guardado (`MAPACHE_OSM_SERVER`
  acepta `"dev"`, `"live"` para openstreetmap.org o la clave del
  servidor de un módulo).
- `MAPACHE_CONFIG_DIR`: cambia la carpeta de ajustes (útil para scripts
  y pruebas aisladas).

## Solución de problemas

- **macOS no deja ejecutar `mapache-cli` desde Terminal**: igual que con
  la app la primera vez, permítelo en **Ajustes del Sistema → Privacidad
  y seguridad**.
- **Windows SmartScreen bloquea `mapache-cli.exe`**: ejecútalo una vez
  desde PowerShell y elige **Más información → Ejecutar de todas
  formas**.
- **No se encuentra el comando**: `mapache-cli` no se añade al `PATH`
  automáticamente; usa su ruta completa (cópiala en **Ajustes →
  Automatización → Para scripts**) o añade su carpeta al `PATH`.
- **Problemas al conectar un agente de IA (MCP)**: consulta la sección
  de [solución de problemas de MCP](ai-agents.md#solución-de-problemas)
  con detalles por sistema operativo.
