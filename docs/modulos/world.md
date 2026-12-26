# Módulo `world` (src/world)

Carrega o mundo do mapa para o renderizador do M2. Não depende de GPU: produz uma malha de triângulos que o backend Vulkan só precisa enviar.

## `bsp.h` / `bsp.cpp`

`loadBspWorld(bytes)` aceita BSP29, BSP2 e 2PSB e recusa a versão 30 (Half-Life, texturas em outro formato). Também recusa vértices além de 65536 unidades ou que não sejam números: 489 mapas conhecidos passam. Monta só o modelo 0 (o mundo); entidades de brush (portas, plataformas) ficam para depois.

Saída (`BspWorld`):
- `vertices`: posição, coordenadas de textura em texels (`st`) e coordenadas de lightmap em luxels a partir da origem do lightmap da face (`lm`, já com +0,5 para cair no centro do luxel).
- `indices`: cada face em leque de triângulos.
- `faces`: faixa de índices, textura, tamanho do lightmap (`lmW` x `lmH`), `lightofs`, os 4 `styles` e as flags do texinfo. Faces especiais (flag 1: céu, água) ficam sem lightmap.
- `textures`: nome, tamanho e pixels do mip 0 em índices de paleta. Vem vazio quando a textura não está no BSP. `item` diz de qual BSP de item a textura veio (0 = do mapa) e `picture` é a imagem de um pacote que entra no lugar dela, de qualquer tamanho.
- `lighting`: o lump de luz como está, 8 bits por luxel.
- `colors`: a mesma luz em RGB, quando o mapa tem cor: do lump `RGBLIGHTING` (BSPX, depois do último lump) ou de um `MAPA.lit` ao lado do mapa (`readLit`, formato `QLIT` versão 1), que tem preferência. Um `.lit` de outro mapa é recusado pelo tamanho. O atlas passa então a 4 canais, com o cinza no último, que é o que ilumina os modelos. ponytail: `LIGHTING_E5BGR9` (HDR) não é lido.

O tamanho do lightmap segue o Quake: extents de `s` e `t` sobre os vértices, `floor(min/16)` e `ceil(max/16)`, mais 1. O cálculo usa double, como o Quake, para não deslocar luxels em mapas com coordenadas grandes.

Toda leitura confere limites. Qualquer índice, offset ou tamanho fora do arquivo faz a função devolver vazio, sem ler além do buffer.

### Texturas animadas

`textureAnims(textures)` junta as texturas que se revezam, como o `R_TextureAnimation` do GLQuake: `+0NOME` a `+9NOME`, cinco trocas por segundo, e `+aNOME` a `+jNOME`, o outro conjunto, que aparece quando a entidade está com `frame` diferente de 0 (botão apertado). `animatedTexture` escolhe a da vez. Texturas de BSPs diferentes não se misturam. Até 2026-12-24 nada disso existia aqui: telas ficavam paradas e o botão apertado não mudava.

## Testes

`testBspWorld` em `tests/test_main.cpp`:
- monta um BSP29 de uma face só e confere vértices, índices, extents do lightmap, coordenadas `lm` e a textura;
- testa todo truncamento do arquivo (com ASan, prova que não há leitura fora do buffer);
- confere que a versão 30 é recusada.

Com `QWNEXT_BSP=caminho` o teste também carrega um mapa real e imprime faces, triângulos e texturas. Conferido assim:
- dm2: 4757 faces, 14540 triângulos, 37 texturas;
- farroom (BSP29) e farroom2 (BSP2): 42 faces e 100 triângulos cada.

## `lightmap.h` / `lightmap.cpp`

`buildLightmapAtlas(world, styleScale)` junta os lightmaps de todas as faces numa textura quadrada de tons de cinza. Começa em 256 e dobra até 4096 enquanto não couber. As faces entram em prateleiras, das mais altas para as mais baixas, com 1 luxel de borda para o filtro bilinear não vazar de uma face para a outra. As coordenadas `lm` dos vértices viram UV de 0 a 1 no atlas.

Cada luxel soma os até 4 estilos da face, cada um multiplicado pela escala atual do seu lightstyle. A faixa é a do Quake: 128 é luz normal e 255 é o dobro. O shader faz `texel * lm * 2`.

`updateLightmapAtlas` recompõe os luxels com novas escalas sem mover nada, para a animação de lightstyles. `lightstyleScale(padrão, t)` converte a string do Quake na escala do instante `t` (10 passos por segundo), com `m` valendo 1,0.

O atlas do dm2 cabe em 512x512. O teste confere a posição, os valores dos luxels, as UVs e a recomposição com um estilo a 0,5.

## `mdl.h` / `mdl.cpp`

`loadMdl(bytes)` lê modelos MDL do Quake (IDPO, versão 6):
- guarda a primeira skin em `skin` e as outras em `moreSkins`; numa skin em grupo, a primeira do grupo;
- desenrola os triângulos em 3 vértices por triângulo, para cada pose;
- quando a face do triângulo é traseira e o vértice está na costura (`onseam`), soma meia largura da skin à coordenada `s`, como no Quake;
- `st` fica em texels com +0,5, como o GLQuake;
- uma frame simples vira uma pose; uma frame em grupo vira todas as poses dela, com os intervalos acumulados em `frameTimes`.

`mdlPose(model, frame, t)` escolhe a pose. Uma frame em grupo anima pelo tempo e uma frame fora da faixa cai na 0. Ainda não há interpolação entre poses nem tradução de cores do jogador (`colormap`).

`padSkin(model, skin)` dá a cada texel que nenhum triângulo usa a cor do texel usado mais próximo. O fundo das skins do Quake é azul em volta do fogo e preto em volta dos jogadores, e o filtro e os mipmaps o puxavam para as bordas do modelo visto de longe (as tochas ficavam roxas). O GLQuake e o ezQuake têm um remédio parcial (`Mod_FloodFillSkin`), que não age quando o fundo é preto. `loadMdl` já trata as skins do modelo; o cliente trata também as skins PCX. Nenhum texel usado muda. Um arquivo hostil, com triângulos enormes, fica sem o tratamento em vez de travar o carregamento.

`dropFullbright(model)` tira os triângulos com algum vértice num texel fullbright (índice 224 em diante). No `progs/flame.mdl` são exatamente os do fogo: sobra o cabo da tocha.

`loadMd3(bytes, skinFile)` lê um modelo do Quake 3 (MD3, versão 15) para a mesma estrutura: uma pose por frame, posições em 1/64 de unidade e `st` de 0 a 1 (por isso a skin vira 1x1 até a imagem chegar). `skinFile` devolve o nome da skin que o modelo pede. `ponytail:` as superfícies são juntadas e usam a imagem da primeira. O total de vértices é limitado a 16 milhões, para um arquivo pequeno não pedir gigabytes.

Os testes montam um MDL de um triângulo, com uma frame simples e uma em grupo, e conferem:
- posições escaladas e transladadas;
- o deslocamento da costura;
- a escolha da pose no tempo;
- que todo truncamento é recusado, inclusive com ASan.

Com `QWNEXT_MDL=caminho`, o teste também carrega um modelo real. Conferidos do pak0:
- player.mdl: skin 296x194, 1224 vértices por pose, 143 frames;
- armor.mdl;
- flame.mdl.

## Ponto de spawn (M2-D4)

`loadBspWorld` lê o lump de entidades (0) e guarda em `BspWorld::spawn` o primeiro `info_player_start`. Se o mapa não tiver nenhum, usa o primeiro `info_player_deathmatch`. Do spawn, guarda `origin` e `angle`. O parser em si é `findSpawn()`: lê blocos `{ "chave" "valor" ... }`. Um bloco sem `origin` válido é ignorado. Coberto por `testSpawn`.

Esse ponto serve de câmera quando ninguém está jogando, com a altura do olho (+22). No cliente, isso acontece a cada mapa novo. No `qwnext-view`, quando a demo não tem jogador e não foi passado `--pos`. O `m2mapchg.sh` confere que dm6 e dm4 usam cada um o próprio spawn.
