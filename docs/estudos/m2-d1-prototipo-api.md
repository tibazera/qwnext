# M2-D1: protótipo comparativo da API gráfica

Código: `proto/m2-api/` (`build.sh` compila, renderiza e compara). Ambiente: WSL Debian 13, Mesa lavapipe (llvmpipe, Vulkan 1.4.305), SDL 3.2.10, glslang para SPIR-V.

## O que foi feito

A mesma cena (um triângulo colorido, 256x256, fundo cinza) renderizada fora da tela e lida de volta para um PPM, de duas formas:

| | Vulkan 1.3 direto (`vk.cpp`) | SDL_GPU sobre Vulkan (`sdlgpu.cpp`) |
|---|---|---|
| Linhas | 110 | 44 |
| Recursos usados | dynamic rendering, synchronization2, barreiras e memória manuais | pipeline, textura, transfer buffer, fence |
| Fora da tela sem display | sim, sem nada extra | sim, mas exige `SDL_INIT_VIDEO`; usamos o driver de vídeo `offscreen` |
| Shaders | SPIR-V do glslang | o mesmo SPIR-V, sem alteração |
| Resultado | referência | idêntico byte a byte depois de inverter as linhas |

## Achados

- O SDL_GPU usa clip space com Y para cima (convenção D3D/Metal). A imagem sai espelhada na vertical em relação ao Vulkan cru. Não é defeito, mas a matriz de projeção e as capturas de referência precisam seguir uma convenção só.
- `SDL_CreateGPUDevice` falha com "Video subsystem not initialized" sem `SDL_INIT_VIDEO`. O driver `offscreen` resolve no Linux sem X/Wayland, então os testes de captura do M2 rodam no CI com lavapipe nas duas opções.
- O código Vulkan cresce com cada recurso (descriptor sets, swapchain, upload de texturas, alocação). O SDL_GPU já traz swapchain, ciclos de frame e uploads, e ainda dá D3D12 e Metal sem código extra.
- O SDL_GPU não expõe extensões Vulkan arbitrárias (ray tracing, mesh shaders, bindless). Para o M2, que é BSP29, MDL e lightmaps, nada disso faz falta.

## Recomendação

SDL_GPU para o M2, atrás da interface fina prevista na D3 da v1. Se um recurso futuro exigir Vulkan cru, a troca fica restrita ao backend. Os shaders continuam em SPIR-V (M2-D2 decide a linguagem de origem). Revisada pelo Codex antes de entrar em `docs/07-especificacao-m2.md`.

## M2-D2: Slang

`proto/m2-api/tri.slang` tem os dois estágios num arquivo só. O `slangc` 2026.24.1 (binário oficial do GitHub, Linux x86_64) gera SPIR-V que o protótipo Vulkan carrega sem mudança: a imagem sai idêntica byte a byte à versão GLSL (`slang.sh`, `M2SLANG: PASS`). O Slang chama o ponto de entrada de `main` no SPIR-V por padrão. Falta medir no SDL_GPU, que aceita o mesmo SPIR-V. Custo: o Slang não vem nos pacotes do Debian, então o build precisa baixar uma versão fixa (com checksum) ou cair no glslang.
