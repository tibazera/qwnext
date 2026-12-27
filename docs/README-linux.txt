QWNext - experimental version (Linux 64 bit, Steam Deck)

You need
  - a graphics card with Vulkan 1.3, its driver, and the Vulkan loader (libvulkan1 or vulkan-icd-loader)
  - glibc 2.35 or newer (any distribution since 2022)
  - the files of your own Quake: id1/pak0.pak and id1/pak1.pak, in lower case (not included, they belong to id Software)

Install
  1. Copy qwnext.x86_64 and the qwnext folder into your Quake folder, the one with the id1 folder.
  2. Run ./qwnext.x86_64 there. On the Steam Deck: desktop mode, "Add to Steam".
  It does not touch the ezQuake that may be there.

Start
  - Esc opens the menu. Home: maps to try alone. Servers: the servers, with Play and Watch.
  - Name, keys and mouse are in Settings. They are saved only when you click Save.
  - Your ezQuake settings, in the console (` key): importcfg /path/to/ezquake/configs/config.cfg

Trouble
  Run ./qwnext.x86_64 > log.txt 2>&1 and send log.txt, your graphics card and what you did.

This is an experimental version. It updates itself: a new one is fetched when the client opens (with curl and tar, which
most systems have); the corner of the menu says which you have.
