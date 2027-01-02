# Changelog

What is new in each version, newest first. The client updates itself: `tools/release.sh` publishes the part of the version.

## Unreleased

**Fixed**

- An old config that names a file with accents (`exec configuração.cfg`, saved by another client) closed the game. Now the file is found.
- An alias that repeats its own words until memory ran out, and an `if` with a search pattern that never ended, no longer freeze or close the game.
- Demos recorded with unezQuake (.qwd) did not open. Now they play.
- Museum: every board has the same five columns, Classic, Remaster, nQuake, camQuake and QWNext. Health and ammo boxes of nQuake and camQuake were missing. A look that would only repeat another is not shown. The lightning bolt can have a Remaster look too, and so can what is left of a player. The new building, a straight hall with four rooms on each side, comes in the art package.
- Museum: the weapon no longer vanishes from your hand when you choose another look. The old one stays until the new one is read, and a look already chosen comes back at once.
- Players with color codes in the name show without the codes everywhere: scoreboard, frag list, name over the player, menus, servers. Their frags and deaths are counted again.
- A graphics card that stops answering no longer leaves a frozen picture for ever: after 10 seconds the game closes and says why. When the system gives no image for the window, the game goes on and stays connected.

**New**

- Three new HUDs without pictures of weapons: Arena, Edge and Core. Large numbers, a bar under each, weapons by name, in the color of the menu. Arena is what a new player gets; the older ones stay.
- The Classic menu is now QuakeWorld's own menu, better: words down the middle that the arrow keys and Enter walk, our Q turning beside the one chosen, brown stone, the letters of charset 21, and the game behind it. Esc goes back to the words.
- The Industrial menu is now a machine: bolted steel plates, stencil letters, a rail of keys on the left, and a Home of its own.
- Map textures: Competitive, a design of our own for the most played maps (r_newart_world 6). aerowalk, ztndm3, e1m2, dm6, dm4, schloss and dm3 so far: stone, marble, mosaic, jade, gold, ceramic and oak, each map in colors of its own, where a player stands out.
- HUD editor made again from nothing: pieces with plain names, drag to move, pull a corner to resize, things line up by themselves, undo and redo, and Cancel. No more letters to learn.
- Settings > HUD: one row, Look of the HUD, in place of Ready HUDs and HUD style, which undid each other. The pictures of the elements show only with the HUD that uses them. Long lists show the name between the arrows, without a count.
- Items on the map: one row chooses 3D models, nQuake's pictures (those of ezQuake's simple items), our signs or little models. Simple boxes rise and fall too, as in ezQuake.
- Demos in a fifth of the size: QWNext opens .mvdz files, and "Make the .mvd smaller" on the Demos page turns yours into them. Nothing is lost: each one is compared with the original before it takes its place, and `demo_unpack` brings the .mvd back. Demos you download can be kept that way too (Settings, off at first). The format is the work of the MVDZ project.
- The menu has sounds of its own: under the mouse, on a click, on a new page, when a match is found and when you enter a game. Settings, Sound, "Volume of the menu" sets how loud, down to off.
- Every look of the menu is made again: Cinematic, Esports, Industrial and Classic now have the large lit PLAY, new buttons, the maps in a list and your player standing tall before our Q, with sparks rising behind him (Settings, Interface turns them off). All of them wear the blue of our logo, with its Q behind the player, and each keeps its own order: navigation down the side, slanted plates, a bar of iron at the bottom, or the game showing through.
- The color of the menu is yours: Settings, Interface, "Menu color" has ten to pick from and three bars, red, green and blue, to mix any other. The buttons and everything chosen change at once, in every look (`menu_color R G B`).
- A mouse arrow of our own: the shard of the Q in our logo, in the color of the menu. It lights up over what can be clicked, and a ring shows where you clicked. Settings, Interface, "Mouse arrow" has a larger one and the one of the system (`menu_pointer`).
- Larger or smaller letters, in three places that do not touch each other: the menu, the messages in the game and the console. It works for fonts and charsets, and nothing else changes size (Settings, Interface, Letters; `menu_textsize`, `scr_textsize`, `con_textsize`, in percent).
- Remaster, one more look for weapons, armour, power-ups, keys, health and ammo: the shapes you know from Quake, exactly, with every surface painted again in high quality. In Settings, or in the museum beside the classic ones. It comes in the art package.
- A player model of your own can be an .md3 with a high quality picture that takes the team colors.
- Player level: every frag counts, and new player models open as you climb. Only looks, and only on your screen.
- QWLeague inside the game: sign in with your e-mail and password, or with Google or Discord, and search for a match without leaving the menu. Choose ranked or quick play, the modes, where you play from and the highest ping. When a match is found the page opens with a sound: accept, pick and ban maps, and the game joins the server by itself. Your password is never saved, only the session, outside the game folder. Google and Discord finish in your browser, which opens only when you click their button. Friends, chat, teams and tournaments are still on the site.
- The museum is easier to read: plates on the walls say what each room, board and column is, instead of words floating over everything. Columns stand closer together, with no empty one between them, and boxes get the white line too when you aim at them.
- In the museum, shooting a weapon changes all of it: in your hand, on the floor and in the hands of others. Before, the one on the floor left the one in your hand as it was.
- Pieces in the museum keep their proportions. They were stretched along one side only.
- `topcolor` and `bottomcolor` can be typed in the console, as in ezQuake.
- The player on the Home page looks at the mouse: the head follows it, and the body a little. Settings, Interface, "My player on Home" makes him turn around or stand still instead.
- Our new Ranger stands on the Home page, when its files are installed. Settings, Interface, "Who stands on Home" picks another of ours (Remaster is the closest to Quake's) or the one you play with.
- The museum runs at about twice the frame rate: only what can be seen from your room is drawn.
- Fast textures: after the first visit to a map, its new textures are kept ready for the card. In our test maps changed in a tenth of a second instead of a quarter, and dm3 took 0.8 GB of video memory instead of 2.7. On by default, up to 4 GB of disk; Settings, Video turns it off.
- Remaster HUD: the bar you know from Quake, with its own weapons, faces and numbers painted again in high quality.
- Charset `21_remaster`: number 21 redrawn twice as large, with an even outline.
- A new logo.
- If the game stops for 3 seconds or more, `freeze.txt`, in the folder of your configs, says when and what it was doing. Send it with your report.

## 0.1.11

**New**

- Tab in the console shows the value of each name it finds, and the default of those you changed.
- The picture of the map behind the console, and a mouse that walks instead of looking up and down (`freelook 0`), for who wants them. Both in Settings.
- Split screen in demos and QTV: two players one above the other, or one on the whole screen with up to three small windows in the corner you choose. The name and health of each view can go to the top or away, and each view can have a crosshair. In Settings, Watch and demos.
- Back from the game, the first page has Ready, Not ready, Join, Watch only and Leave.
- Settings, Interface: your configs can live in your user folder, so they stay when the game is deleted. They are copied, and nothing is erased. Also there, the speed of the pointer in the menu.
- What the player on camera took, in .mvd demos: armors, mega healths, weapons and powerups, deaths, and how long their lives last.
- Simple items can stand upright, turned to you or spinning.
- Health on the right and ammo on the left, and weapons by name in the frag list, for who prefers them.
- Very bright light can keep its color instead of burning to white, the light of shots can be a cheaper ball of light, and huge maps can be drawn farther.
- Ctrl and a key writes the colored symbols in the console, and a team message with colors can go out without them too, for the filter of ezQuake.
- With these, the menu covers 253 of the 254 settings of ezQuake's that apply here.
- Who holds the map, in demos and QTV: a bar with the part of each team, and one for each important item. In the broadcast HUD and in ezQuake's, in a duel too. Off until you turn it on in Settings, Watch and demos, Broadcast.

## 0.1.10

**New**

- Settings: what only the console could change now has a row. Among them: the name in team messages, skins with quad and pentagram together, the place of the weapon in hand, the opacity of the crosshair, what the frag list shows and for how long, the connection rate, weapon switching, the folders of screenshots and logs, and keys to pause, leave, quit and mute.
- The opacity of the crosshair works on the simple crosshairs too, not only on pictures.
- Settings, Sound: the quality of the sound, and on Linux how soon it reaches you. They change at once, and the console says the delay you got. On Windows it is already the shortest there is, 10 ms.
- Settings, Messages: Silence hides everybody, everybody but your team, or only your team. Your own lines and the server's always show.
- Settings, Interface: size of the console letters, and a console that slides in.
- The automatic camera can stay with one team.
- Saved consoles are plain text, without color codes. The old way is an option.
- The side of the frag list and rockets drawn as grenades have a row in Settings.

**Fixed**

- Settings: every button stands in the same columns on every page, in both languages. A long word takes two columns instead of pushing its neighbours.
- Settings, Letters: the pictures of the charsets are no longer cut at the top, with a piece of the next row below. The font names are all of one size. With more than 64 charsets, the chosen one is shown under the arrows, and none chosen shows a dash instead of the first.

## 0.1.9

**Fixed**
- The lightning bolt was invisible with an ezQuake config that had `r_shaftalpha 0`, which there means solid. No setting hides the bolt any more.
- A config with a broken number, such as `nan`, closed the client when it was loaded and each time it was opened again.

**Changed**
- The installer suggests C:\QWNext, and both folders can be typed or pasted.
- The installer goes over a QWNext that is already there, or over the configs and demos that uninstalling left: only the program's files are replaced.
- When the antivirus stops the game, the installer says so instead of showing a program error.
- qwnext.exe says what it is and its version in the Windows file properties.

## 0.1.8

**New**
- A fourth look for weapons and items, camQuake, beside the original, nQuake and ours. It comes with the client.
- With the outline of quad and pentagram on, your own weapon glows too. It has its own switch.
- Demo videos can be recorded at up to 480 frames a second.
- Settings, Interface: "Something is missing? Check the files" finds missing or damaged textures, models and menu files and downloads them again. In the console: `repair`.

**Changed**
- The looks have shorter names, the same everywhere: Classic, nQuake, camQuake and QWNext.
- Maps load much faster: about 20 ms with the original art and a quarter of a second with the new one, whose weapons and items now stay loaded from one map to the next.
- Low latency works on any card and has a Maximum level. On, the default, takes a fifth off the delay between reading the mouse and the finished picture when nothing limits the FPS, with no loss of FPS that we could measure.
- Settings, Controls: a test tells how many reports a second your mouse really delivers, from 125 to 8000 Hz, and whether some are missing.
- A model that shows up in the middle of a game no longer freezes the picture while it is read.
- A demo starts at once, without the wait of the player who was connecting when it was recorded.

**Fixed**
- Your own lightning bolt could vanish for a moment while shooting on servers with a low ping.
- After an update that brought more art, the menu asked for all of it again. Now it says how much is missing and gets only that, and goes on by itself when the connection drops.
- Maps of the art packs did not open in a local game when one of the packs was missing.
- The outline of some weapons was drawn inside out.
- The weapon's bob in a recorded video follows the video's time.

## 0.1.7

**New**
- A QWLeague page in every menu theme: its ladder by mode and region, who is waiting in each queue, live games, latest matches with their demos a click away, and tournaments.
- Join a QWLeague match found on the site: copy its command there and come back, and the menu offers to join. The token goes to that server only and is never saved.
- The League theme has a new look: a ground of dark facets, our Q behind your player, flat cards, and pages that slide in.
- A new installer: it finds your Quake on its own, shows each step, and can be removed from the Windows settings, keeping your configs and demos if you want.

**Changed**
- Downloads, updates and the QWLeague page never show a terminal window over the game.
- The empty New look is gone from the menu; a config that wore it gets QWNext remastered, and so do graphics presets chosen from the original art.

## 0.1.6

**New**
- Save, load, import, undo and reset client configurations from Settings.
- Viewers can show a minimap with players, deaths and items in the broadcast HUD.
- New QWLeague menu theme and league HUD style.
- Downloads work on exFAT and FAT32 drives.
- Imported `cl_chasecam` values now match ezQuake's setting.
- Quick re-jumps are no longer lost when jump is briefly released.
- Updated graphics presets and player model colors; client packages include charset images.

**Fixed**
- Quad and pentagram outlines are thinner and stay clear of the bloom.
- Grenades predicted by EZCSQC follow the horizontal and vertical movement of the platform they rest on.
- Sub-millisecond frame caps use an absolute deadline instead of a mandatory operating-system sleep; capped selftest timing includes the wait.
- Opening HUD and other Settings sections no longer freezes the client: previews of every HUD set filled the texture pool and lost the graphics device.
- A folder with more than 64 charsets, crosshairs or player skins is listed by name, so it cannot fill the texture pool either.
- Map and models opens without a pause of more than a second.
- The installer imports loose maps and maps stored in PAK/PK3 archives, including lighting and location sidecars.
- Local Maphub sessions enable KTX practice so the descent doors open before a match starts; the portal label now reads QWNext.

**Art and console**
- QWLeague is the default menu; weapon appearance choices use names without thumbnails.
- Original, nQuake and QWNext remastered model choices have separate sources. Missing nQuake assets fall back to the original instead of another art pack.
- nQuake simple items and 90 selectable HUD/WAD sets are available in the optional complements pack.
- Map-scoped `qwnext_complete` packs provide new procedural material interpretations for missing installed-map textures; source art remains untouched.
- A broadcast has keys of its own (Settings, Watch and demos, Broadcast keys): your binds rest while it is on screen and come back when you play.
- Your own skin and those of teammates and enemies are chosen by picture.
- The Modern Gold weapon skins are gone; a config that wore one gets Modern.
- Settings picks texture sets, HUD pictures and weapon looks by name: buttons for a few, arrows on both sides for more than 16. Off comes first, and each rocket and grenade trail shows its color. Extra map textures take one choice for every map and one for the map being played.
- Console text automatically becomes chat when it is not a command (`cl_chatmode 2`); `/` forces a command and Ctrl+Enter sends team chat.
- CSQC honours local sound channels, wire-quantized input angles and module changes to command duration, following the relevant ezQuake updates through December 30.

## 0.1.5

**New**
- Windows installer copies the player's Quake PAKs into a clean folder and includes the essential art; map textures download from GitHub.
- Linux package includes the essential art, with a script for installing from an existing Quake folder.
- Ranger is the default player model when available; the unfinished QWNext player sculpture is disabled.

## 0.1.4

**New**
- Optional art download: textures, models, skies and HUD (2.57 GB) can be downloaded from the menu, paused during a match and resumed later; the new art is available on the next map.
- QTV matches now end when the match ends, instead of staying connected.
- KTX countdown sounds play locally.
- Industrial theme redesign: new layout for the menu, Home and settings.
- Renderer: sky draws correctly after an outline pass.

## 0.1.3

**New**
- Settings are easier to find your way in: the sections are in groups (You, Picture, Screen, System), each says what it is for, and its settings are in blocks with a title, the most used first. New sections: Frags and scores, Messages, Watch and demos.
- Video: the eight graphics levels are one line of buttons, from the lightest to the prettiest.
- Servers, Demos, Speed Jump and Broadcast say in a line what they are for.
- Linux: the client updates itself too. Who has 0.1.2 on Linux downloads this one by hand, for the last time.
- `f_version` always tells the version: QWNext 0.1.3 Experimental.

## 0.1.2

**New**
- An update now shows in a box over the menu: what is new, how much of it is here, and "Restart now" or "Later". Later puts it in place when you close the client.
- Speed Jump: a green line on the floor shows the way of the best run on that course, with an arrow where it jumped, the speed it had there and the key it turned with. Off in Settings, Interface. To learn from somebody else, put their `.run` file in `qwnext/races/MAP`.
- The version is in the bottom right corner of every page of the menu.

**Fixed**
- Servers with the newest KTX: your lightning follows the crosshair again as you turn, instead of the server's word a ping later.
- Respawning or leaving a teleporter with a high ping no longer pulls the view back.
- A jump out of water is predicted as the server runs it, lifts carry the other players, and the lightning no longer shakes on stairs.

## 0.1.1

The first version on GitHub, for Windows 64 bit. It is a test version.

**New**
- The last line of Home shows the version you have. A click looks for a new one and installs it. Your settings are not touched.
- Speed Jump keeps every try, also the ones that do not get to the end. Esc right after a run opens its page, to watch it again.
- "Test" on Home, or in Settings, Video, measures your PC and chooses the graphics for it. It takes about 20 seconds.
- Museum: the pieces turn and stand further apart. The new map with a way out of the shooting range comes in the art package.

**Fixed**
- Choosing a graphics level no longer replaces the art you had chosen.
- 1000 of health was shown as 000 in the ezQuake HUD.

**You need** your own Quake (`id1\pak0.pak` and `id1\pak1.pak`) and a graphics card with Vulkan 1.3. Copy what is in the zip into the folder that has `id1`. The new textures and models are not in this package.
