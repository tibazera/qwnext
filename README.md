<p align="center"><img src="docs/images/logo.png" alt="QWNext" width="720"></p>

QWNext is an experimental QuakeWorld client for Windows and Linux. It combines a Vulkan 1.3 renderer with tools for playing, watching, and reviewing QuakeWorld.

## Highlights

- Redesigned menus for local games, online servers, demos, and settings, including saved configurations and import.
- Live match and QTV viewing with a broadcast HUD and optional viewer minimap, plus MVD multiview and demo capture.
- Speed Jump tools for recording runs and following route guides.
- Built-in client updates and optional downloadable art packs.

QWNext is not yet a drop-in replacement for established clients in serious competitive play. Performance and input feel depend on the system. Feedback and bug reports are welcome.

## Performance

<p align="center"><img src="docs/images/benchmark.png" alt="Frames per second, map change and start time of QWNext, FTE, QSS-M, ezQuake and Ironwail" width="820"></p>

Measured on one computer, each client with its own default look. Your results depend on your hardware and settings. In frames per second, the clients come close to what the window system can take, and FTE was ahead of us in an earlier run. [How it was measured](docs/08-roteiro-superar-ezquake-fte.md) (in Portuguese).

## Install

You need your own Quake data files and a Vulkan 1.3 capable GPU with a current driver. Quake's `pak0.pak` is required; `pak1.pak` is copied when present. Game data files are not included.

### Windows

Download [QWNext-Setup.exe](https://github.com/tibazera/qwnext/releases/latest/download/QWNext-Setup.exe). It looks for your Quake on its own and installs in a new folder; both can be changed. The installer copies the required PAK files and your maps, leaves your Quake as it was, and includes QWNext's essential art. The client downloads larger map textures on first launch; the download can be paused and resumed.

For a manual install, extract [qwnext-win64.zip](https://github.com/tibazera/qwnext/releases/latest/download/qwnext-win64.zip) into your Quake folder and run `qwnext.exe` there. The client can download both optional art packs from the menu.

### Linux

Download [qwnext-linux64.tar.gz](https://github.com/tibazera/qwnext/releases/latest/download/qwnext-linux64.tar.gz) and [install-linux.sh](https://github.com/tibazera/qwnext/releases/latest/download/install-linux.sh). Run:

```sh
sh install-linux.sh /path/to/quake /path/to/new-qwnext
cd /path/to/new-qwnext
./qwnext.x86_64
```

The script copies only the Quake PAK files. The package includes essential art; the client downloads map textures on first launch.

## Play

Press **Esc** to open the menu. Use **Home** for local maps, **Play** to find or join servers, and **Demos** to browse recordings. Settings cover controls, video, audio, HUD, and player models.

Console examples: `map dm3`, `connect HOST:PORT`, `observe HOST:PORT`, `qtvplay STREAM@HOST:PORT`, and `playdemo FILE.mvd`.

## Build from source

Requirements: a C++20 compiler, CMake 3.20 or newer, Git, Vulkan SDK with `glslangValidator`, and FreeType. Linux also needs SDL3 development files; CMake fetches other dependencies.

```sh
cmake -S . -B build -DCMAKE_BUILD_TYPE=Release
cmake --build build --target qwnext
```

Run Linux unit tests with `cmake --build build --target qwnext-tests` and `ctest --test-dir build --output-on-failure`.

[Developer documentation](docs/modulos/README.md) · [Contributing](CONTRIBUTING.md)

## License

QWNext is licensed under the [GNU GPL v2 or later](LICENSE). It includes code from QuakeWorld, MVDSV, and ZQuake. Fonts have separate licenses in `ui/fonts`. Optional artwork is distributed separately with its own rights and credits. Quake data files are not included and remain the user's responsibility.
