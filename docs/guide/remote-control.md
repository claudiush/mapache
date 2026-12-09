# Remote control ("Edit in JOSM" links)

English · [Español](es/remote-control.md)

Mapache implements JOSM's remote control protocol — enabled by default on
local port `8111` while Mapache is running — so the "Edit in JOSM"
buttons on openstreetmap.org, Osmose, MapRoulette, the Tasking Manager,
and other tools open directly in Mapache.

## What you can do

- **Open an area or object**: click a site's JOSM button to zoom Mapache
  there and download the data from openstreetmap.org. As with any
  download, it goes into the active layer when that layer is empty (such
  as the one Mapache starts with) or already holds openstreetmap.org
  data, and into a new layer when it holds data from elsewhere, such as
  the development server; a link can also ask for a new layer. When an
  alternate-map module such as [OpenGeofiction](modules/geofiction.md)
  is enabled, links from its sites switch to its mode and load its data.
  If a link doesn't identify its source site, Mapache assumes it belongs
  to the active alternate map while in that mode, or asks which map it
  is for in normal mode.
- **Safety prompts**: links that only zoom or download data run
  immediately. Links that modify data or open external resources (adding
  tags or objects, importing data, adding imagery by URL, or opening a
  local file) wait for your confirmation first, since any web page can
  trigger them.
- **Read-only links**: links marked as non-uploadable open as a
  read-only reference layer.

## Tasking Manager

Opening a Tasking Manager task loads its boundary as a reference layer,
adds the project's imagery, downloads the surrounding OSM data, and
prefills the changeset comment with the project's hashtags. The
**Layers** list and **Review & Upload** display the task and project
names with direct links back to the task (to lock, mark as mapped, or
validate), and the upload review flags any modified objects outside the
task boundary.

## Tips

- If JOSM is already running, it holds port `8111`. Use **Settings →
  Automation → Remote control** to disable remote control or retry
  binding the port after closing JOSM.
