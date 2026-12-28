# Contributing to QWNext

Contributions are welcome. QWNext is an experimental QuakeWorld client, so changes should preserve protocol compatibility and avoid adding input latency or disrupting established competitive workflows.

## Before you start

- Open an issue before beginning a large change so we can agree on the approach.
- For a bug report, include steps to reproduce, expected and actual behavior, platform, GPU, driver, and relevant logs. Never attach Quake PAK files or other copyrighted game data.
- Search existing issues and pull requests before opening a new one.

## Development workflow

1. Fork the repository and create a focused branch for your change.
2. Keep the pull request small. Explain the user-visible effect, relevant design choices, and how you tested it.
3. Follow the existing C++20 and project conventions. Avoid unrelated refactors and new dependencies unless the change needs them.
4. Update the relevant module documentation in `docs/modulos/` when behavior, commands, settings, or architecture change.
5. Add or update focused tests for behavior changes. Run the checks below and report results; if a check cannot run on your system, say why.
6. Open a pull request against `main`. A maintainer reviews changes before merge; CI runs sanitizer tests, render checks, fuzzing, and the Linux package job.

## Build and test

Requirements: a C++20 compiler, CMake 3.20 or newer, Git, Vulkan SDK with `glslangValidator`, and FreeType. Linux also needs SDL3 development files. CMake fetches the remaining dependencies.

```sh
cmake -S . -B build -DCMAKE_BUILD_TYPE=RelWithDebInfo
cmake --build build -j
./build/qwnext-tests
```

For the sanitizer build used by CI:

```sh
cmake -S . -B build -DQWNEXT_SANITIZE=ON -DCMAKE_BUILD_TYPE=RelWithDebInfo
cmake --build build -j
./build/qwnext-tests
```

Renderer validation needs a Vulkan-capable environment. See the render job in `.github/workflows/ci.yml` for its setup and checks.

## Third-party material

- Do not commit Quake data files, including PAKs, maps, models, textures, sounds, or other files from commercial game installations.
- Do not add third-party artwork, fonts, or media unless their license allows the intended use and redistribution. Include clear credits and license details.
- Identify the source and license for third-party code in the pull request and in the appropriate project documentation.
- Do not include personal data, private server credentials, or machine-specific paths in commits, tests, logs, or screenshots.

Pull requests may need changes before they are accepted.
