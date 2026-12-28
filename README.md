# QWNext

QWNext is an experimental QuakeWorld client for Windows and Linux. It combines a Vulkan 1.3 renderer built for this project with a redesigned interface and tools for playing, watching, and reviewing QuakeWorld.

## Highlights

- Custom Vulkan renderer and a responsive frame loop, with optional low-latency support where the hardware provides it.
- A redesigned menu for local games, online servers, demos, and settings.
- Live match and QTV viewing with a broadcast-focused HUD, plus MVD multiview and demo capture tools.
- Speed Jump tools for recording runs and following route guides.
- Built-in client updates and optional downloadable art packs.

QWNext is experimental and is not yet a drop-in replacement for established clients in serious competitive play. Performance and input feel depend on the system and should be compared on the same hardware. Feedback and bug reports are welcome.

## Install

You need your own Quake data files and a Vulkan 1.3 capable GPU with a current driver. Quake's `pak0.pak` is required; `pak1.pak` is copied when present. The game data files are not included.

### Windows

Download and run [QWNext-Setup.exe](https://github.com/tibazera/qwnext/releases/latest/download/QWNext-Setup.exe). Choose your existing Quake folder as the source and a new, empty folder as the destination. The installer copies only the required PAK files and includes QWNext's essential art. The client downloads the larger map texture pack on first launch; the download can be paused and resumed.

For a manual install, download and extract [qwnext-win64.zip](https://github.com/tibazera/qwnext/releases/latest/download/qwnext-win64.zip) into your Quake folder, then run `qwnext.exe` there. The client can download both optional art packs from the menu.

### Linux

Download [qwnext-linux64.tar.gz](https://github.com/tibazera/qwnext/releases/latest/download/qwnext-linux64.tar.gz) and [install-linux.sh](https://github.com/tibazera/qwnext/releases/latest/download/install-linux.sh). Run:

```sh
sh install-linux.sh /path/to/quake /path/to/new-qwnext
cd /path/to/new-qwnext
./qwnext.x86_64
```

The installer script copies only the Quake PAK files into the new destination. The package includes essential art; the client downloads map textures on first launch.

## Play

Press **Esc** to open the menu. Use **Home** for local maps, **Play** to find or join online servers, and **Demos** to browse recordings. Settings cover controls, video, audio, HUD, and player models.

Console examples: `map dm3`, `connect HOST:PORT`, `observe HOST:PORT`, `qtvplay STREAM@HOST:PORT`, and `playdemo FILE.mvd`.

## Build from source

Requirements: a C++20 compiler, CMake 3.20+, Git, the Vulkan SDK with `glslangValidator`, and FreeType. Linux also needs SDL3 development files; CMake fetches other dependencies.

```sh
cmake -S . -B build -DCMAKE_BUILD_TYPE=Release
cmake --build build --target qwnext
```

Run Linux unit tests with `cmake --build build --target qwnext-tests` and `ctest --test-dir build --output-on-failure`.

[Developer documentation](docs/modulos/README.md) · [Contributing](CONTRIBUTING.md)

## License

QWNext is licensed under the [GNU GPL v2 or later](LICENSE). It includes code from QuakeWorld, MVDSV, and ZQuake. Fonts have separate licenses in `ui/fonts`. Optional artwork is distributed separately with its own rights and credits. Quake data files are not included and remain the user's responsibility.
