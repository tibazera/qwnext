# Cliente com janela (`src/app/client.cpp`, executável `qwnext`)

Primeira versão do cliente do M2: toca um QWD numa janela. O espectador ao vivo vem depois.

`qwnext --basedir DIR [--game qw] --demo FILE.qwd [--track SLOT] [--size WxH] [--validation] [--selftest S]`

- **Janela:** SDL3 (`SDL_WINDOW_VULKAN`, redimensionável). As extensões de instância vêm de `SDL_Vulkan_GetInstanceExtensions`, a superfície de `SDL_Vulkan_CreateSurface` na `VkInstance` do renderizador. `Renderer::attachSurface` assume a superfície e a destrói no final.
- **Desenho:** `Renderer::present` desenha exatamente como as capturas e copia a imagem para a swapchain com `vkCmdBlitImage`. Assim a janela e o `qwnext-view` usam o mesmo caminho (critério A6).
  - Swapchain FIFO em UNORM, para não reaplicar sRGB nas cores da paleta.
  - Recriada quando o tamanho muda ou o driver devolve `OUT_OF_DATE`/`SUBOPTIMAL`.
  - Com a janela minimizada (tamanho 0), não desenha.
  - Só um quadro em voo (`ponytail:`).
- **Demo:** `DemoPlayer` avança no tempo real.
  - A cada `svc_serverdata` (primeiro mapa ou troca), `Assets::loadMap` recarrega o mundo e esquece os modelos.
  - `buildScene` dá a câmera; sem jogador atual, a câmera fica onde estava (fallback da M2-D4).
- **Teclas:** Espaço pausa e retoma, Tab passa para o próximo jogador atual, Esc sai.
- **HUD provisório:** o título da janela mostra mapa, origem (demo), estado (playing, paused ou end), tempo da demo e nome do jogador acompanhado. O HUD em RmlUi (M2-D3) substitui isso.
- **`--selftest S`:** toca a demo em 4x durante S segundos de relógio:
  - pausa aos 25% e confere que o relógio da demo não anda até os 35%;
  - aos 50%, redimensiona a janela para 3/4;
  - sai com erro se algum quadro falhar, se a validação reclamar ou se a pausa ou o redimensionamento não acontecerem.

## `client/assets.h`

`Assets` carrega no renderizador o que a cena pede:
- `loadPalette`: lê `gfx/palette.lmp`;
- `loadMap`: carrega BSP, atlas e texturas, com o nome do arquivo e o motivo em caso de erro;
- `resolve(scene, t)`: transforma as entidades em draws. Submodelos `*N` vão direto. Um `.mdl` é carregado na primeira vez que aparece; um modelo que falha é avisado uma vez e depois pulado. Sprites ainda não.

Os lightstyles ficam fixos em normal (`ponytail:`).

## Build

- **Linux:** `libsdl3-dev`.
- **Windows:** MinGW-w64 (`C:/msys64/mingw64`) com Ninja e o Vulkan SDK, que traz o SDL3. O CMake cria `SDL3::SDL3` a partir de `$VULKAN_SDK/Lib/SDL3.lib` quando não há pacote CMake do SDL3. O runtime do MinGW é ligado estaticamente; basta o `SDL3.dll` do SDK ao lado do exe.
- No Windows ainda não compilam a rede (`udp.cpp`), o download (`download.cpp`), o `qwnext-spectate` nem os testes, porque são código POSIX. Portar para winsock antes do modo ao vivo no Windows.

Resultado: `qwnext.exe` no Windows 11, com `pub1b.qwd` e o pak0/pak1 local, em `--validation --selftest 12`: 4151 quadros, 0 mensagens de validação, `CLIENT SELFTEST: PASS`.
