# QWNext

QWNext is a QuakeWorld client for Windows and Linux with a Vulkan 1.3 renderer. Play online, run local matches, watch QTV streams, and replay QWD or MVD demos. The client is in active development.

## Install

You need a Vulkan 1.3 GPU, an up-to-date driver, and your own Quake data files. On Windows, run `QWNext-Setup.exe` from the [latest release](https://github.com/tibazera/qwnext/releases/latest), choose your Quake folder and an empty destination. The installer copies only `id1/pak0.pak` and, if present, `id1/pak1.pak`. It includes the models, HUD and other essential art; on first launch, the client downloads the larger map textures from GitHub. You can pause that download in the client. For manual installation, extract the client archive into the Quake directory containing those PAK files; the client will download both art packs from GitHub.

- **Windows** — run `qwnext.exe`.
- **Linux** — download `qwnext-linux64.tar.gz` and `install-linux.sh` from the release, then run `sh install-linux.sh /path/to/quake /path/to/new-qwnext`. Run `./qwnext.x86_64` in the new folder. The script copies only your PAKs; the package includes the essential art, and the client downloads map textures on first launch.

To use a different Quake directory, pass `--basedir PATH`.

The [optional art packs](https://github.com/tibazera/qwnext/releases/tag/arte-v2) include textures, models, skies, and HUD graphics. For manual installation, extract both ZIP files into the Quake folder.

## Play

Press **Esc** to open the menu. Choose **Home** for a local map, **Play** for online servers, or **Demos** to watch a recording. Use **Settings** to configure controls, video, and audio.

Console commands include `map dm3`, `connect HOST:PORT`, `observe HOST:PORT`, `qtvplay STREAM@HOST:PORT`, and `playdemo FILE.mvd`.

## Build from source

Use a C++20 compiler, CMake 3.20 or newer, Git, the Vulkan SDK with `glslangValidator`, and FreeType. Linux also requires SDL3 development files. CMake fetches the other dependencies.

```sh
cmake -S . -B build -DCMAKE_BUILD_TYPE=Release
cmake --build build --target qwnext
```

On Linux, build the `qwnext-tests` target and run `ctest --test-dir build --output-on-failure` for the unit tests.

[Developer documentation](docs/modulos/README.md) · [Contributing](CONTRIBUTING.md)

## License

QWNext is licensed under the [GNU GPL v2 or later](LICENSE). It includes code from QuakeWorld, MVDSV, and ZQuake. Fonts have separate licenses in `ui/fonts`. The optional artwork is distributed separately, with all rights reserved. Quake data files belong to id Software and are excluded from the distribution.
