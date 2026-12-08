# Opening hours (module)

English · [Español](../es/modules/opening-hours.md)

Edit `opening_hours` visually as a weekly calendar instead of writing
tag syntax by hand. Enable the module in **Settings → Modules**, then
select a shop, office, restaurant, museum, or any feature with opening
hours (you can also edit multiple selected objects at once). Each day
from Monday to Sunday plus public holidays (`PH`) appears as a 24-hour
bar, and additional `opening_hours:*` keys (`kitchen`, `drive_through`,
etc.) get their own tabs.

The clock button beside the **Hours** field (or another hours field) in
**Fields** unfolds the editor and scrolls to it.

The module also checks the hours: a value the OSM wiki's syntax can't
read (`asdad`, `Mo-Fr 9-17`) is an **Invalid opening hours** warning in
the **Issues** tab, and its field is outlined with the warning under it.
The detail says where the reading stops. `collection_times` and
`service_times`, written in the same syntax, are checked the same way
(times on their own, as in `Mo-Fr 09:00,17:00`, are valid there); the
editor is for opening hours only. Values richer than a week
(school holidays, sunrise, comments) are valid: the editor shows them as
text, and the check accepts them.

## Editing a week

- **Select days**: click a day to select it (`⇧` for a range, `Ctrl` /
  `⌘` to toggle individual days, or use the **Mon–Fri**, **Weekend**,
  and **Every day** shortcuts).
- **Type or pick a state**: enter hours below (`9`, `9:30`, `0930` all
  work; overnight spans like `22:00-02:00` and open-ended hours like
  `17:00+` are supported), or choose **Closed**, **All day** (setting
  every day to All day writes `24/7`), or **Leave out**. Use **Note**
  to attach a comment to the selected days.
- **Drag on the bars**: drag across a bar to add a new span, drag
  either end of a span to adjust its start or end time (snapping in
  15-minute steps), or click a span's remove button to delete it.

Every change writes a clean, normalized OSM value such as
`Mo-Fr 09:00-14:00,17:00-20:00; Sa 10:00-14:00; Su,PH off`.

## Seasons and special hours

- **Seasonal tabs**: hours that vary by month (`Jun-Sep`), specific
  dates (`Dec 24`), week of the year (`week 01-10`), or school holidays
  (`SH`) appear as tabs above the week — *Rest of the year* plus one tab
  per season (**+ Season** adds a new one). In *Rest of the year*,
  **Leave out** omits the day from the tag; inside a season tab, **Leave
  out** lets that day inherit its hours from *Rest of the year*.
- **Solar times**: sunrise and sunset times appear with `☀` and can be
  entered as `sunrise`, `sunset+0:30`, `dawn`, or `dusk`.

![A shop selected: its opening hours as a week](../images/opening-hours.jpg)

> [!TIP]
> Complex `opening_hours` values that cannot be represented in the
> weekly grid are preserved untouched so you can edit them as text.
> Clicking **Start a new week** only replaces the existing value once
> you actually enter new hours.
