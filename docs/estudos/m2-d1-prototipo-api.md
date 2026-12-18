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

## Decisão: Vulkan 1.3 direto (a D3 fica como está)

O SDL_GPU foi comparado como a D3 pedia e não substitui a decisão. O SDL 3.2.10 cria a instância como Vulkan 1.0, o download no backend Vulkan não tem a dependência transfer-write para host-read (revisão do Codex), e os shaders só valeriam no backend Vulkan. O SDL3 continua cuidando da janela e do input (D3).

**Referência de código:** o projeto do próprio autor, github.com/tibazera/nextquake (fork do ezQuake, GPLv2-ou-posterior, compatível com a D1). O renderizador Vulkan fica em `src/vk_*.c`, cerca de 12,4 mil linhas, com Vulkan 1.0 e render passes clássicos. Partes úteis:
- mundo e lightmaps (`vk_world.c`, `vk_lightmaps.c`);
- modelos MDL (`vk_aliasmodel.c`);
- swapchain com redimensionar e minimizar, incluindo Android e iOS (`vk_swapchain.c`);
- texturas (`vk_texture.c`);
- escolha de GPU (`vk_physical_devices.c`).

O QWNext usa dynamic rendering e sync2 do 1.3, então serve de modelo e não de cópia direta. Código aproveitado registra a proveniência no commit e no cabeçalho do arquivo.

**Próximo passo, que também cobre os itens que o Codex levantou para o caminho Vulkan:**
- cena de spike indexada com teste de profundidade, textura base, sampler de lightmap e vértices de MDL atualizados por quadro;
- captura fora da tela pelo mesmo caminho de desenho;
- validação com synchronization validation;
- limpeza com escopo e falha de inicialização provocada;
- depois, janela no Windows com redimensionar e minimizar.

## M2-D2: Slang

`proto/m2-api/tri.slang` tem os dois estágios num arquivo só. O `slangc` 2026.24.1 (binário oficial do GitHub, Linux x86_64) gera SPIR-V que o protótipo Vulkan carrega sem mudança: a imagem sai idêntica byte a byte à versão GLSL (`slang.sh`, `M2SLANG: PASS`). O Slang chama o ponto de entrada de `main` no SPIR-V por padrão. Falta medir no SDL_GPU, que aceita o mesmo SPIR-V. Custo: o Slang não vem nos pacotes do Debian, então o build precisa baixar uma versão fixa (com checksum) ou cair no glslang.

## Spike Vulkan (`spike.cpp`, `spike.sh`)

A cena roda fora da tela, em 256x256:
- geometria indexada com buffer de profundidade e dois quads sobrepostos;
- textura xadrez e lightmap em gradiente, enviados por staging buffer, em dois combined image samplers;
- vértices atualizados por quadro num buffer host-visible por frame-in-flight, com 2 frames, 3 quadros renderizados e uma fence por quadro;
- leitura de volta em R8G8B8A8_UNORM com linhas compactas;
- limpeza com escopo.

`spike.sh` roda com `VK_LAYER_KHRONOS_validation` e synchronization validation e falha a qualquer mensagem. Também confere pixels de profundidade, xadrez, lightmap e pose final, e provoca uma falha de inicialização (`--fail-init`), que precisa sair com código diferente de zero e validação limpa. Resultado no WSL com lavapipe: `SPIKE: PASS`. Requer o pacote `vulkan-validationlayers`.

## Janela no Windows (`window.cpp`, `window.ps1`)

O teste usa Vulkan 1.3 nativo no Windows: SDL3 para a janela, superfície via `SDL_Vulkan_CreateSurface`, apresentação FIFO e 2 quadros em voo. A swapchain é recriada em `OUT_OF_DATE`/`SUBOPTIMAL` e em redimensionamento; a renderização para enquanto a janela está minimizada. Compila com MinGW g++ e o Vulkan SDK 1.4.350, que traz os headers e a biblioteca do SDL3.

`window.ps1` roda `window --selftest` com validação e synchronization validation: 120 quadros, troca de tamanho, minimizar e restaurar. Resultado: 2 recriações de swapchain, 120 quadros apresentados, 0 mensagens de validação, `WINDOW: PASS`. A cena usa o triângulo (`tri.vert`/`tri.frag`).
