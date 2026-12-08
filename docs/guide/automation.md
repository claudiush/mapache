# Automation

English · [Español](es/automation.md)

> [!IMPORTANT]
> **Automation makes big changes easy, and OpenStreetMap has rules for
> them.** Changing many objects at once (from a macro, a program, or an
> AI agent) is an automated edit, and the community expects it to be
> agreed on first. Careless automated edits are hard to undo and are
> treated as vandalism. Before uploading changes like these:
>
> - Follow the [Automated Edits code of
>   conduct](https://wiki.openstreetmap.org/wiki/Automated_Edits_code_of_conduct).
>   Document what you plan on the wiki, discuss it with the community it
>   affects (the [OSM forum](https://community.openstreetmap.org) and
>   your country's or town's channels), and wait for consensus.
> - If the data comes from another source, the
>   [Import guidelines](https://wiki.openstreetmap.org/wiki/Import/Guidelines)
>   apply too, and its license must be compatible with OpenStreetMap's.
> - Review every change before uploading. You are responsible for what
>   you upload, whoever made the edit — including an AI agent.
>
> Fixes you review one by one are normal mapping. When in doubt, ask
> first. See also
> [Good practice](https://wiki.openstreetmap.org/wiki/Good_practice).

Everything the UI does is an action, and the same actions run headless
from an AI agent, the command line, or your own scripts. Run
`mapache-cli actions` to list them all. Neither AI agents nor
`mapache-cli` upload edits to OSM on their own — uploading always
happens from the app after you review your changes.

`mapache-cli` ships with Mapache. On Linux and Windows it sits beside
`mapache`; on macOS it lives inside the app bundle at
`/Applications/Mapache.app/Contents/MacOS/mapache-cli`. Use its full
path or add its folder to your `PATH`.

## AI agents (MCP)

`mapache-cli mcp` is a
[Model Context Protocol](https://modelcontextprotocol.io) server over
`stdio` so any MCP client can work alongside you in Mapache. You do not
run it manually in a terminal: you register the command in your MCP
client, and the client starts `mapache-cli mcp` whenever you chat with
your agent.

Open **Settings → Automation** (also **Automation → AI Agents**): under
**Connect an MCP client**, Mapache generates the exact configuration
snippet with the full path to `mapache-cli` on your computer and the
permissions you choose — either as JSON or as a command and arguments.
Copy it into your client's config and restart the client.

For a complete **step-by-step tutorial** — including exact paths, JSON
escaping, first-run security prompts, and differences across **Linux,
Windows, and macOS** — see [AI agents (MCP)](ai-agents.md).

In **Settings → Automation**, you can:

- **Enable or disable agents**: when disabled, any agent that connects
  is told so and pointed to where to turn agents on.
- **Control permissions**: choose what agents may access beyond the
  currently open data (reading/writing files and using the network). If
  an agent needs a permission you haven't granted, Mapache asks you on
  the spot.
- **Require approval on connect**: choose whether Mapache asks before
  letting each client connect (with an option to remember that client).
- **Monitor active agents**: inspect connected agents, click
  **Disconnect** on any of them (they also appear in the status bar),
  and review **Recent activity**.

When Mapache is open, the agent connects over a local token-protected
bridge and works directly on your open data (`"mode": "app"`). Its edits
appear live on the map and are labeled as the agent's in **History**. In
**Changes to upload**, each agent's edits appear in their own group
below yours with an **Undo its changes** button; a person icon flags
objects modified by both you and the agent, and the upload review notes
that an agent made part of the edits. When Mapache is closed, the agent
runs in its own standalone session (`"mode": "own"`) using the `--allow`
permissions from your client's config.

Every action and MCP tool is documented in
[Actions and MCP tools](actions-and-mcp.md).

## Lists of actions and macros

`mapache-cli do` runs a sequence of actions one after another. For
example, this command exports shops without opening hours to GeoJSON so
you can survey them on your next walk:

```sh
mapache-cli do file.open '{"path":"city.osm.pbf"}' \
               selection.query '{"query":"shop -opening_hours"}' \
               data.export_geojson '{"path":"to-visit.geojson"}'
```

On Windows PowerShell, put the whole command on one line (or use a
backtick `` ` `` instead of `\`) and escape inner double quotes as `\"`
if your shell strips them; on Command Prompt (`cmd.exe`), wrap JSON
arguments in double quotes and escape inner quotes as `\"`.

You can also record and replay lists of actions inside the app as
**macros**:

- **Automation → Save Steps as Macro…** lists your session's actions and
  saves the ones you check. File opens, saves, and downloads are
  unchecked by default so the macro works on whatever layer is open when
  you run it.
- **Automation → Run Macro…** previews what a macro does — and whether
  it touches files or the network — before running it, then reports the
  result. Its edits group into a single undoable step. When a macro
  modifies 10 or more objects, it reminds you that this counts as an
  automated edit, and **Review & Upload** offers to mark the changeset
  accordingly ([Checking and uploading](checking-and-uploading.md)).

## For programmers (`serve`)

`mapache-cli serve` reads one JSON action per line on `stdin` and writes
one JSON response per line on `stdout`, keeping the session alive
between calls. Unlike `do`, your program can inspect each response
before choosing the next step.

If you only need to read OSM data, Python already has dedicated
libraries (`pyosmium`, `osmnx`); `serve` is for tapping into what
Mapache knows — its validator (including your custom rules), editing
tools, presets, brands, and modules. This script exports every validator
issue to a CSV alongside Mapache's suggested fix:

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

When driving `serve` from an untrusted program, restrict its access with
`--allow files,network` or `--allow none`.

## `mapache-cli` commands

| Command | What it does |
| --- | --- |
| `mapache-cli actions [words]` | Lists actions (matching words in ID, name, or category) with their parameters and required permissions |
| `mapache-cli describe <action>` | Shows full details for one action: description, parameters, and access scope |
| `mapache-cli do <action> [json] …` | Runs a sequence of actions in order |
| `mapache-cli macro <file.json>` | Runs a macro saved from the app |
| `mapache-cli serve [--allow …]` | Persistent line-by-line JSON interface for scripts and programs |
| `mapache-cli mcp [--allow …]` | Starts the MCP server for AI agents |
| `mapache-cli login [--notes]`, `logout [<user>]`, `whoami` | Manages OSM accounts shared with the app (`--notes` requests permission to edit OSM notes) |
| `mapache-cli stats <file>…` | Benchmarks how long files take to load |

Running `mapache-cli` with no arguments prints this command list.

### Environment variables

- `MAPACHE_OSM_TOKEN` and `MAPACHE_OSM_SERVER`: authenticate scripted
  runs without using the saved account file (`MAPACHE_OSM_SERVER`
  accepts `"dev"`, `"live"` for openstreetmap.org, or a module server
  key).
- `MAPACHE_CONFIG_DIR`: overrides the settings folder (useful for
  isolated scripts and tests).

## Troubleshooting

- **macOS refuses to run `mapache-cli` from Terminal**: just like the
  app on first launch, allow it in **System Settings → Privacy &
  Security**.
- **Windows SmartScreen blocks `mapache-cli.exe`**: run it once from
  PowerShell and choose **More info → Run anyway**.
- **Command not found**: `mapache-cli` is not added to `PATH`
  automatically; call it with its full path (copied from **Settings →
  Automation → For scripts**) or add its folder to `PATH`.
- **Issues connecting an AI agent (MCP)**: see the OS-specific
  [MCP troubleshooting guide](ai-agents.md#troubleshooting).
