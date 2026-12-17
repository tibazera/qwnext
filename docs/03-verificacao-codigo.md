# Verificação no código: itens [V] do Capítulo 2

Clones rasos (`--depth 1`) das 16 engines, feitos em 2026-12-17. Os caminhos citados são relativos à raiz de cada repositório.

| Linha (doc 02) | Afirmação | Veredito | Evidência |
|---|---|---|---|
| 14 | Daemon: GPLv3 na engine | **Incorreto** | `COPYING.txt`: a engine é **BSD-3 ("New BSD")**. Só o código herdado do ET-XreaL é GPLv3 (`GPL.txt`), e `src/libs/minizip` é zlib. |
| 30 | DarkPlaces: uma thread só, com tentativas de threads | **Impreciso** | Existem `taskqueue.c` e `thread_{pthread,sdl,win}.c`, usados em `host.c`, `sv_main.c` e `r_shadow.c`. O loop principal continua serial, mas já há uma task queue real. |
| 59 | vkQuake: Vulkan 1.0, usando 1.1/1.2 quando houver; compute para culling/indirect | **Parcial** | `Quake/renderer/video_sdl.c:830` pede 1.1 se disponível, senão 1.0. Não há pedido explícito de 1.2. Compute (`vkCmdDispatch`) e `vkCmdDrawIndexedIndirect` em `brush.c:973`: **confirmado**. |
| 71 | vkQuake2: pouca atividade há anos | **Incorreto** | Último commit em 2026-12-01. |
| 89 | OpenSpades: pouca atividade recente | **Confirmado** | Último commit em 2024-06-02. |
| 93/165 | AssaultCube: tipo zlib, assets à parte | **Confirmado** (código) | `source/README.txt`: "z-lib like", herdado do Cube. A licença dos assets não foi checada. |
| 99/166 | Surreal: licença | **Confirmado: zlib** | `LICENSE.md`. |
| 100/166 | Surreal: Vulkan, D3D11 e GL | **Confirmado** | `SurrealGPU/{Vulkan,D3D11,OpenGL}`. Tem toolkit próprio (`SurrealWidgets`). |
| 115/168 | Nebula: BSD-2 | **Confirmado** | `license.txt`: duas cláusulas de redistribuição, sem a cláusula "Neither the name". |
| 130 | Diligent: Apache-2.0; Metal já teve licença separada | **Corrigir o tempo verbal** | `License.txt` é Apache-2.0. O `README.md:5` diz que o backend Metal está disponível **só para clientes comerciais** hoje, não só no passado. |
| 138 | SDL_GPU: frames em voo configurável | **Confirmado** | `include/SDL3/SDL_gpu.h:5371`, parâmetro `allowed_frames_in_flight`. |

## Impacto
- **Daemon vira BSD**: é a fonte permissiva mais forte entre as engines Q3-like (só o código XreaL fica fora). Isso pesa na decisão de licença do QWNext.
- **Diligent**: Metal fechado. Se o macOS importar, a escolha fica entre bgfx, SDL_GPU e wgpu.
