# Selectable art and local test

The four model choices keep stable configuration values: Classic (Quake's own) `0`, QWNext
`1`, nQuake `3`, camQuake `4`. The menu shows camQuake only when its folder is there. `2`, the empty
New, is read as `1`.
Per-weapon choices can override the global selection. Weapon choices are text only.

Files are kept separate:

| Content | Folder below `qwnext/` |
|---|---|
| nQuake models/textures | `nquake/progs/`, `nquake/textures/` |
| camQuake models/textures (in the program's package, from `art/camquake`; `docs/CREDITS-camquake.txt`; what it lacks comes from nQuake) | `camquake/progs/`, `camquake/textures/` |
| QWNext (remastered) | `remaster/`, with existing QWNext assets at the legacy root |
| New | `new/` |
| User weapon sets | `arsenal/WEAPON/SET/` |
| User map texture packs | `textures/packs/MAP/SET/` or `textures/packs/all/SET/` |
| Converted WAD/HUD sets | `textures/hud_wad_NAME_ID/` |
| Converted WAD console fonts | `textures/charsets/hud_wad_NAME_ID.png` |

Original uses the Quake model. New/nQuake do not borrow a missing asset from the
remastered pack. The unfinished player remake remains disabled. The legacy remaster
currently contains 38 MD3 files in the local installation; New contains two MD3 files.
These counts do not establish complete coverage or full animation compatibility.

Simple items have a separate nQuake option (`gl_simpleitems_ours 3`), independent of
the chosen model. Signs (`1`), little models (`2`) and the player's pictures (`0`) remain.

Select `qwnext_complete` in the map-texture-pack menu to add the generated materials;
select Off to remove that override. The base map art switch remains separate. This
pack fills 4,626 named texture uses across the 216 locally audited maps with 3,088
new procedural material interpretations. It excludes engine surfaces (sky, liquids,
clip/trigger/hint/skip) and cutout textures; it is not a faithful repaint of every sign,
button or decoration. Source originals and previously completed art are untouched.
The per-map list is `texture-coverage.json` in the optional pack.

`tools/import_optional_art.py` imports the supplied nQuake installation and the portable
catalog from <https://tools.quake.world/gfx.wad/>. It retains per-set source metadata
and verifies the reconstructed WAD SHA-256 before converting pictures. Third-party
credits remain with the source creators; see `CREDITS-complementos.txt` and
`gfx-wad-sources.json` in the package. These assets are separate from QWNext-original art.

`tools/package_optional_art.py` creates the additional download ZIP. Its exact size and
SHA-256 are pinned in `src/fs/vfs.h`, like the existing optional downloads.

## Console and CSQC

Only text typed into the console is classified as automatic chat. Configs, aliases,
binds and server commands keep their command semantics. `cl_chatmode 0` disables this,
`1` always sends unprefixed text as chat, `2` recognizes known commands/cvars/aliases.
Use `/command` for an unregistered server command. Ctrl+Enter sends team chat.

The CSQC update ports relevant changes for `localsound` channels, quantized command
angles and overridden `input_timelength`. File-I/O and MenuQC changes in ezQuake are
not a claim of complete VM/API parity. The grenade mover fix covers the built-in
EZCSQC predictor; server-supplied QuakeC owns its own projectile simulation.

The high-FPS limiter spins only for the final short interval; long waits still sleep.
It cannot guarantee a fixed frame rate when an individual frame exceeds the budget.
`tests/bench_frame_wait.cpp` measures the wait in isolation. Live selftests also include
loading, resizing and menu transitions, so they are not competitive-match benchmarks.
