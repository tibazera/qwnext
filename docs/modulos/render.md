# Módulo `render` (src/render)

Renderizador do M2 em Vulkan 1.3 direto (decisão M2-D1): dynamic rendering, synchronization2 e nenhum render pass ou framebuffer.

## Arquivos

- `camera.h`: converte a câmera do Quake em matriz de clip do Vulkan. No Quake, x aponta para frente, y para a esquerda e z para cima; os ângulos são pitch, yaw e roll em graus. `angleVectors` é o `AngleVectors` do Quake. O view space já sai com x para a direita, y para baixo e z para frente, então não é preciso inverter o viewport. A profundidade vai de 0 a 1, com near 4 e far 16384. `fovX` é o FOV horizontal.
- `world.vert` / `world.frag`: GLSL compilado para SPIR-V no build (`glslangValidator --vn`), que vira um header embutido no binário (`build/shaders/world.*.h`). O fragment faz `textura * lightmap * 2`; o alfa da textura marca os índices fullbright (224 a 254), que ignoram a luz.
- `renderer.h` / `renderer.cpp`: a classe `Renderer`.

## `Renderer`

- `create(options, err)`: instância, dispositivo, fila, pool de comandos, samplers, layouts e pipeline.
  - Prefere GPU dedicada, depois integrada, depois qualquer uma (lavapipe no CI).
  - Exige Vulkan 1.3 com dynamic rendering e synchronization2.
  - Com `validation = true`, liga `VK_LAYER_KHRONOS_validation` e a synchronization validation. Toda mensagem de aviso ou erro é contada, menos o aviso do loader sobre `VK_LOADER_LAYERS_ENABLE`.
- `loadWorld(world, atlas, palette, err)`:
  - converte cada textura da paleta para RGBA e envia por staging buffer;
  - texturas ausentes viram um xadrez cinza 8x8;
  - envia o atlas de lightmaps (R8);
  - agrupa as faces por (textura, iluminada), cada grupo vira um draw;
  - vértices e índices ficam em memória host-visible mapeada (`ponytail:` copiar para memória do dispositivo quando aparecer em profiling).
- `updateLightmap(atlas, err)`: reenvia os luxels para a animação de lightstyles.
- `renderOffscreen(camera, w, h, rgba, err)`: desenha num alvo próprio (RGBA8 mais profundidade D32, ou D24S8 quando D32 não existe) e lê de volta com as barreiras cópia → host. Devolve RGBA com linhas compactas, a de cima primeiro.

Erros viram `VkError` dentro do módulo e saem como `false` e texto em `err`. Objetos parcialmente criados são destruídos: a pilha `cleanup_` e as funções `destroy` tratam o caso.

Limites atuais (`ponytail:`):
- sem backface culling;
- céu e água desenhados como textura plana, sem animação;
- sem mipmaps;
- sem modelos (MDL) nem entidades de brush.

## `qwnext-view`

Ferramenta de captura: `qwnext-view --basedir DIR --map maps/dm2.bsp --pos X Y Z --angles P Y R --size WxH --out f.ppm [--validation]`. Só é compilada quando o CMake encontra Vulkan e glslangValidator. Lê o mapa e `gfx/palette.lmp` pelo `Vfs` (paks e arquivos soltos). Com `--validation`, sai com código 1 se houver qualquer mensagem.

Primeira captura: dm2 do pak1, do spawn em (2560, -192, 54) olhando para yaw 180, em 640x480. Saíram 4631 faces, atlas de 512 e 0 mensagens de validação, com texturas, lightmaps e fullbrights corretos. Um BSP de servidor (texturas zeradas) renderiza a geometria, mas com texturas lisas.
