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

## Status: não decidido (revisão do Codex: BLOCKERS)

O triângulo mostra só que as duas APIs funcionam fora da tela. Para decidir falta:

1. **Leitura de volta no SDL 3.2.10.** O caminho de download no backend Vulkan não tem a dependência de memória transfer-write para host-read; esperar a fence não garante que o host veja os pixels. O lavapipe não expõe o problema. Antes de confiar na captura portátil via SDL, usar uma versão do SDL que corrija isso ou aplicar um patch.
2. **Relação com a D3 da v1** (`docs/decisoes-pendentes.md`, Vulkan direto aprovado). É preciso registrar se o SDL_GPU seria exceção do M2 ou substituto da D3. O SDL 3.2.10 cria a instância como Vulkan 1.0, então não garante a base Vulkan 1.3. O SPIR-V puro só vale no backend Vulkan; D3D12 e Metal precisam de artefatos próprios ou de tradução.
3. **Spike de integração** com a mesma cena nas duas APIs:
   - geometria indexada com teste de profundidade;
   - textura base e um segundo sampler de lightmap;
   - vértices de MDL atualizados a cada quadro (buffer cycling e fences no SDL);
   - layout de bindings do SPIR-V no SDL;
   - janela nativa no Windows com redimensionar e minimizar/restaurar;
   - captura fora da tela pelo mesmo caminho de desenho, com formato e row pitch conhecidos;
   - um HUD pequeno de RmlUi no mesmo device, com scissor e alpha pré-multiplicado. O RmlUi não tem backend SDL_GPU pronto.
4. **Falhas.**
   - Limpeza com escopo quando a inicialização para no meio.
   - Checar os resultados de enumeração e de criação de shaders que hoje são ignorados.
   - Rodar com a validação Vulkan ativa, incluindo synchronization validation, e provocar uma falha de inicialização.

O `build.sh` já sai com código diferente de zero em caso de divergência. Ele valida cabeçalho, tamanho, cor de fundo e um pixel do triângulo, e mantém as capturas.

## M2-D2: Slang

`proto/m2-api/tri.slang` tem os dois estágios num arquivo só. O `slangc` 2026.24.1 (binário oficial do GitHub, Linux x86_64) gera SPIR-V que o protótipo Vulkan carrega sem mudança: a imagem sai idêntica byte a byte à versão GLSL (`slang.sh`, `M2SLANG: PASS`). O Slang chama o ponto de entrada de `main` no SPIR-V por padrão. Falta medir no SDL_GPU, que aceita o mesmo SPIR-V. Custo: o Slang não vem nos pacotes do Debian, então o build precisa baixar uma versão fixa (com checksum) ou cair no glslang.
