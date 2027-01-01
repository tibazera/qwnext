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
- Face sem luz gravada (`lightofs` -1) num mapa que tem luz é preta, não acesa: ganha um lightmap de 1x1 com zero, e as luzes dinâmicas ainda somam nela.
- `renderOffscreen(camera, w, h, rgba, err)`: desenha num alvo próprio (RGBA8 mais profundidade D32, ou D24S8 quando D32 não existe) e lê de volta com as barreiras cópia → host. Devolve RGBA com linhas compactas, a de cima primeiro.

Erros viram `VkError` dentro do módulo e saem como `false` e texto em `err`. Objetos parcialmente criados são destruídos: a pilha `cleanup_` e as funções `destroy` tratam o caso.

Limites atuais (`ponytail:`):
- paredes só do lado da frente (`texKinds_` 0) e com `wallPipeline_`, o mesmo shader compilado só para elas (`kPlain`), sem `discard`; líquidos, céu e texturas com furos aparecem dos dois lados. A frente é a que o plano da face diz (`loadBspWorld` acerta a ordem dos cantos; em 179 mapas reais, 0,16% das faces precisaram);
- céu e água desenhados como textura plana, sem animação;
- sem mipmaps.

## `qwnext-view`

Ferramenta de captura: `qwnext-view --basedir DIR --map maps/dm2.bsp --pos X Y Z --angles P Y R --size WxH --out f.ppm [--validation]`. `--item-height N` levanta o que gira (`cl_model_height`); abaixo de 0, faz oscilar (`cl_model_bobbing`). Só é compilada quando o CMake encontra Vulkan e glslangValidator. Lê o mapa e `gfx/palette.lmp` pelo `Vfs` (paks e arquivos soltos). Com `--validation`, sai com código 1 se houver qualquer mensagem. `--sky3d` liga o céu com volume e `--bench` mede o tempo de GPU da vista. A imagem volta por memória com cache da CPU: sem ela, copiar um quadro de 1920x1080 levava 37 ms. `--model NOME[#SKIN] X Y Z YAW QUADRO` (pode repetir) põe um modelo em pé no mapa, para olhar arte nova.

Primeira captura: dm2 do pak1, do spawn em (2560, -192, 54) olhando para yaw 180, em 640x480. Saíram 4631 faces, atlas de 512 e 0 mensagens de validação, com texturas, lightmaps e fullbrights corretos. Um BSP de servidor (texturas zeradas) renderiza a geometria, mas com texturas lisas.

O job `render` do CI usa o lavapipe (Vulkan por software) e as camadas de validação. O teste gera em Python uma sala BSP29 com textura e iluminação, além de uma paleta própria. A captura deve ter 160x120 pixels, pelo menos quatro cores distintas e zero mensagens de validação. Para rodar localmente após compilar o viewer, use `QWNEXT_VIEW=/caminho/para/qwnext-view sh tests/render/smoke.sh`. O caminho padrão é `build/qwnext-view` a partir da raiz do repositório.

### Câmera de demo

`qwnext-view --demo arquivo.qwd --time S [--track SLOT]` lê a demo com `QwdReader` (`src/demo/qwd.h`). O fluxo:
- passa cada `dem_read` pelo `SvcParser`, até `S` segundos depois do primeiro registro, pulando o cabeçalho de netchan de 8 bytes e ignorando pacotes connectionless;
- cada `dem_cmd` avança a sequência de saída, e `dem_set` a redefine;
- o mapa vem de `models[1]`;
- a câmera é o olho do jogador acompanhado: origem + 22 (`DEFAULT_VIEWHEIGHT`) e os ângulos de visão;
- sem `--track`, acompanha o primeiro jogador com posição.

Os ângulos vêm do usercmd `PF_COMMAND` de `svc_playerinfo`. O parser agora guarda esse usercmd em `PlayerState::viewangles`, em vez de descartá-lo. A conversão é a do ezQuake: delta a partir de um usercmd nulo, `s16 * 360/65536`, com os bits CM_ANGLE1, CM_ANGLE2 e CM_ANGLE3 lidos nessa ordem, embora não sejam consecutivos.

Conferido com `pub1b.qwd` (servidor público na França, gravado no M1): em t=60 aparece e1m2 acompanhando o slot 0, e em t=400 dm3, depois da troca de mapa. Validação limpa nos dois.

### Modelos MDL

`Renderer::loadModel(mdl, palette, err)` envia todas as poses do modelo num vertex buffer só (formato `WorldVertex`, sem lightmap) e a skin como textura. Devolve um handle. Os modelos são liberados junto com o mundo, porque os descriptor sets deles ficam no pool do mundo, que tem espaço fixo para 2048 imagens (`ponytail:`). A skin pode ser uma imagem de qualquer tamanho (`Picture`), porque as UVs se dividem pelo tamanho da skin original. O mesmo vale para as texturas do mapa.

`renderOffscreen(camera, entities, ...)` desenha o mundo e depois cada `DrawEntity`:
- usa um draw não indexado a partir de `pose * vertsPerPose`;
- monta a matriz do modelo como o `R_RotateForEntity` do GLQuake: yaw em z, -pitch em y, roll em x, depois a origem;
- aplica uma luz plana (`light`, push constant `ambient`); fullbrights continuam acesos.

A luz de cada modelo vem do chão embaixo dele (`FloorLight` em `world/lightmap`, o `R_LightPoint` do Quake): triângulos do mundo em colunas de 128 unidades, amostrados no atlas já animado. Fica entre 0,3 e 1; fogo e raio brilham sempre. `DrawEntity::fullLight` ignora também as luzes dinâmicas.

No `qwnext-view --demo`:
- as entidades vêm do último quadro válido de packet entities;
- os jogadores vêm do lote mais novo de `svc_playerinfo`; `PlayerState::sequence` marca o pacote que trouxe cada estado, e espectadores (`*spectator 1`) ficam de fora;
- o corpo do jogador inclina um terço do pitch da visão, no sentido oposto, como no `CL_LinkPlayers`;
- só modelos `.mdl` são desenhados; modelos de brush e sprites ainda não.

A câmera, quando não há `--track`, segue o primeiro jogador do lote mais novo. Conferido em `pub1b.qwd`, no e1m2: itens e caixas de munição com os fullbrights certos, validação limpa.

### Submodelos BSP

`loadBspWorld` monta todos os modelos do BSP. `BspWorld::models[i]` diz a faixa de faces de cada um: o 0 é o mundo, o 1 em diante são `*1`, `*2`... (portas, plataformas, botões). Modelos que se sobrepõem são recusados, o que limita o trabalho a uma passada pelo lump de faces. O renderizador agrupa os batches por modelo (`modelBatches_`) e desenha o mundo e depois cada `DrawEntity` com `brush > 0`, usando a mesma matriz de entidade dos MDL. O `qwnext-view --demo` manda as entidades `*N` como submodelos. No e1m2 entraram 512 faces de submodelos (5404 contra 4892 só do mundo).

## Entradas inválidas (A7): `tests/render/invalid.sh`

O script roda o `qwnext-view` com timeout de 20 s em seis casos: BSP ausente, BSP truncado, BSP Half-Life (v30), QWD truncado, `palette.lmp` ausente e MDL ausente. Nos cinco primeiros, o esperado é código de saída diferente de zero e uma mensagem com o nome do arquivo e o motivo. No do MDL ausente, a renderização continua e aparece `assets: skipping ...`. Depois de cada caso, uma renderização válida tem de funcionar. O script imprime `INVALID: PASS` e roda no job `render` da CI, logo após o `smoke.sh`. O teste revelou um defeito: o erro de QWD truncado não dizia qual era o arquivo. Corrigido em `view.cpp`.

## Overlay 2D (`Overlay`, pipeline `ui`)

O `Overlay` é desenhado no mesmo passo de renderização, depois da cena. O pipeline `ui` (`ui.vert`/`ui.frag`) não usa depth e faz blend pré-multiplicado (`ONE`, `ONE_MINUS_SRC_ALPHA`). As posições são em pixels: o push constant leva `2/w`, `2/h` e a translação.

`OverlayDraw` carrega a faixa de índices, a textura (`-1` ou `0` significam branco), a translação e um scissor opcional. O scissor é recortado ao alvo; se ficar vazio, o draw é pulado.

A geometria vai para buffers host-visible, que crescem com `vkDeviceWaitIdle` quando falta espaço. Como só há um quadro em voo, dá para sobrescrever esses buffers a cada quadro.

As texturas de overlay (`createOverlayTexture` e `releaseOverlayTexture`) têm pool próprio e sampler linear, e não são afetadas pela troca de mapa. O slot 0 é o branco 1x1, que nunca é liberado. O limite é de 1024 texturas (`ponytail:`). O pool tem 1024 lugares e o RmlUi não devolve uma imagem ao trocar de página: listas longas no menu não usam miniaturas. Se faltar lugar, a imagem só é destruída depois de `idle()`; um `vkQueueSubmit2` que falha marca `idleFailed_`, para o uso seguinte dar erro em vez de esperar para sempre por uma fence.

Agora o renderizador aceita quadros sem mundo carregado: ele limpa a tela e desenha só o overlay. É o caso do menu antes de abrir qualquer mapa. Por isso, `drawWorld` foi dividido em `drawScene` + overlay.

## Verificação por região (A6) com `tests/render/golden.sh`

- **Cenário sintético:** `make_basedir.py` gera a mesma sala, com uma parede texturizada que oculta parte da vista, em dois formatos: BSP29 e BSP2.
- `golden.sh` renderiza as duas versões com pose fixa, em 160x120. `regions.py` compara o quadro inteiro e o centro entre BSP29 e BSP2. Também compara cada formato com as mesmas referências em `tests/render/refs/`.
- Os três goldens usam a tolerância D6. Em cada região, pelo menos 99,5% dos pixels devem ter diferença de até 2 em cada canal RGB. As referências contêm apenas os bytes RGB das regiões, em ordem de linha.
- **Determinismo:** a mesma entrada, renderizada duas vezes, gera bytes idênticos.
- Para atualizar as referências após uma mudança visual intencional, rode `golden.sh`, `golden_mdl.sh` e `golden_d5.sh` com `--bless` e confira os recortes alterados. Por exemplo, `QWNEXT_VIEW=/caminho/para/qwnext-view sh tests/render/golden.sh --bless`. A execução normal só lê as referências.
- O job `render` do CI instala versões fixas de `mesa-vulkan-drivers`, `libvulkan1`, `libvulkan-dev` e `vulkan-validationlayers` no Ubuntu 24.04. O job anexa `render-env.txt` e falha se as versões registradas divergirem das fixadas no workflow. Os goldens rodam depois de `invalid.sh` e o CI anexa as capturas em caso de falha.

## Modelos MDL em cena sintética: `tests/render/golden_mdl.sh`

`make_basedir.py` gera o cubo `progs/box.mdl` (IDPO v6, uma skin 8x8 e um quadro) e a demo `scene.qwd`. A demo usa o slot 0 como câmera, uma entidade de pacote e um jogador no slot 1. A entidade e o jogador usam o mesmo MDL.

O script captura a demo em t=0,5 s a 160x120 com validação Vulkan. Confere com `--entities` se as duas origens projetadas caem nas regiões esperadas, perto de (40, 60) e (120, 60). Cada região deve ter pelo menos 100 pixels com diferença maior que 2 em algum canal RGB em relação à captura só do mapa, na mesma pose de câmera. As duas regiões também são comparadas com seus recortes em `tests/render/refs/` pela tolerância D6. A segunda captura da demo deve ser idêntica byte a byte à primeira.

O teste roda depois de `golden.sh` no job `render`. Em caso de falha, o CI anexa os PPMs e os logs. Para rodar localmente, use `QWNEXT_VIEW=/caminho/para/qwnext-view sh tests/render/golden_mdl.sh`.

## Coordenadas estendidas (M2-D5) em `tests/render/golden_d5.sh`

A demo sintética `scene-far.qwd` anuncia `kFteFloatCoords` no `serverdata` e usa uma sala BSP2 de 160 unidades centrada em x=6000. A câmera segue o jogador do slot 0. A entidade de pacote clássica e o jogador do slot 1 têm origem em x=6024 e aparecem em lados opostos da tela.

`scene-far-rd.qwd` usa a mesma sala e câmera. Ela anuncia `FTE2` com `kFte2ReplacementDeltas` e `MVD1` com `kMvdFloatCoords`. O pacote RD começa com o marcador de reinicialização do mundo e envia o cubo como entidade 33. O teste cobre o caminho de `rdEntities` e `rdValid` até a cena renderizada.

Para cada demo, o script confere as origens, a profundidade e as regiões projetadas com `--entities`. Cada região deve ter ao menos 100 pixels com diferença maior que 2 em algum canal RGB em relação ao mapa renderizado na mesma pose. O script também compara cada região de cada demo com seu recorte em `tests/render/refs/` pela tolerância D6. As capturas de 160x120 rodam com validação Vulkan e cada demo deve produzir duas capturas idênticas byte a byte. O CI roda o teste depois de `golden_mdl.sh` e anexa os PPMs e os logs em caso de falha.

## A2 com dados locais: `tests/render/a2_local.sh`

O teste usa o `pub1b.qwd` fixado (os 16 primeiros caracteres do sha256 são conferidos) e o basedir local. Não roda na CI, por causa do D7. Captura quatro quadros 320x200 com validação:

| Instante | Região | O que confere |
|---|---|---|
| t=41 | superfície | parede texturizada |
| t=41 | entidade | caixas de pregos (BSP de item) |
| t=85 | oclusão | um jogador atrás da parede: a parede tem de aparecer |
| t=135 | jogador | modelo de jogador |

As posições das regiões vêm de `qwnext-view --entities`, que imprime a projeção de cada entidade na tela. O script confere que cada entidade está mesmo onde a região espera. Confere também que um jogador muda de posição entre t=130 e t=135.

Cada região é comparada com a referência aprovada em `~/qwnext-refs/a2`, com a tolerância D6. Se a captura falhar, ela fica guardada em `/tmp/qwnext-a2`. As referências só mudam com `--bless`, e só depois de olhar as imagens.

Controle negativo: com a referência de t=41 alterada, a região `entity` falha (2200 de 4000 pixels dentro da tolerância).

## Itens BSP (`maps/b_*.bsp`)

Caixas de munição e de vida são BSPs externos. `Assets::loadMap` recebe a lista de precache, carrega cada `.bsp` dela que não seja o próprio mapa e o anexa ao mundo com `appendBspModel`. O anexo vira mais um modelo de brush, com texturas e luz rebaseadas, antes de montar o atlas. Essas entidades são desenhadas como submodelos, então o renderizador não mudou. Um item que não carrega é pulado com o aviso `assets: skipping`.


## V-sync (`Renderer::setVsync`)
Ligado: `VK_PRESENT_MODE_FIFO_KHR` (sempre suportado). Desligado: `IMMEDIATE`, senão `MAILBOX`, senão FIFO. Com `vid_tearfree 1`, `MAILBOX` vem primeiro: cada atualização da tela mostra o quadro inteiro mais novo, sem rasgo e sem segurar o jogo. O driver da AMD no Windows não oferece `MAILBOX`; ali a opção não aparece no menu. A troca recria a swapchain no próximo `present` (a mudança entra na mesma condição de recriação do tamanho). O cliente aplica o `vsync` do `qwnext.cfg` logo depois de ligar a superfície; a aba Ajustes e o comando `vsync` do console alternam.

Troca de swapchain (tamanho, V-sync, `OUT_OF_DATE`): a antiga é aposentada, não destruída na hora, porque `vkDeviceWaitIdle` não cobre os presents pendentes que esperam nos semáforos dela. Ela vai como `oldSwapchain` da nova e é liberada depois de 4 presents enfileirados (`VK_SUCCESS` ou `VK_SUBOPTIMAL_KHR`) da nova; `SUBOPTIMAL` mantém a swapchain, só `OUT_OF_DATE`, tamanho ou V-sync recriam (presents numa fila terminam em ordem), ou no encerramento. ponytail: aposentadoria por contagem de quadros; as present fences do `VK_EXT_swapchain_maintenance1` tornam isso exato onde existirem. A lista de modos de apresentação é relida se o driver devolver `VK_INCOMPLETE`.
Esperas com limite: a fence de um quadro, 10 s (`waitFor`; depois disso `idleFailed_` e o cliente sai com mensagem); a imagem da janela, 0,5 s (`acquire`; o quadro é largado, a swapchain fica e o jogo segue conectado). O `vkQueuePresentKHR` não aceita limite: se ele não voltar, `finishPresent` espera e só o `freeze.txt` conta.
Limite conhecido sem `VK_EXT_swapchain_maintenance1`: no encerramento, `vkDeviceWaitIdle` não cobre formalmente presents sem fence; fechar logo após uma troca de swapchain depende do driver já tê-los concluído.
Limite conhecido (mesma causa): a contagem de presents não prova que o motor de apresentação soltou a swapchain antiga; só as present fences do maintenance1 provam.

## Skins extras (`createSkin`/`updateSkin`)
Uma segunda skin para um modelo carregado, do mesmo tamanho da própria (cores de jogador). `DrawEntity::skin` escolhe essa skin no lugar da do modelo. `updateSkin` espera o dispositivo ficar ocioso e reescreve a imagem no lugar; as skins vivem até o mundo ser descarregado.

Se `vkDeviceWaitIdle` falhar depois de um envio de textura (`upload`), o renderer marca `idleFailed_`: daí em diante `destroy` vira no-op (os objetos ficam para o fim do processo, sem alocar nada nesse caminho), `upload`/`present`/`renderOffscreen` recusam reusar o command buffer e o destrutor não derruba nada se o dispositivo não ficar ocioso. ponytail: vazamento no caminho fatal; recuperar de device-lost exigiria recriar o renderer. `loadModel` e `createSkin` fazem todas as alocações de CPU (conversão de paleta, `reserve`) antes do primeiro objeto Vulkan.
Toda espera pelo dispositivo passa por `idle()` e toda espera de fence por `waitFence()` (que cai em `idle()` se falhar): uma falha trava `idleFailed_` para sempre. Liberações diretas (pools e sets de descritores) também pulam com a trava. O cliente chama `Renderer::settle()` antes de destruir o renderer; se falhar, mantém a janela e o SDL vivos até o fim do processo, junto com a superfície.
Dentro de um quadro ou envio (`loadWorld`, `updateSkin`, `updateLightmap`, `ensureTarget`, `destroySwapchain`, `uploadOverlay`) a espera é `idleOrThrow()`: uma falha interrompe a chamada antes de alocar, gravar ou enviar mais. `settle()` é a única espera de encerramento; o destrutor reaproveita o resultado (`settled_`) em vez de esperar de novo, e qualquer submit posterior limpa `settled_`.
`settled_` marca que não há trabalho nosso pendente na GPU: fica verdadeiro depois de uma espera de fence ou de `vkDeviceWaitIdle` bem-sucedida e falso a cada submit. Como todo submit espera o próprio fence, `idle()` normalmente não espera nada (liberar texturas da interface ao fechar não custa uma espera cada). `settle()` ainda faz uma espera real e única no encerramento, que também dá chance aos presents enfileirados.

## Escala de renderização

`Renderer::setRenderScale(percent)` (25 a 200). Abaixo de 100, `recordScene` desenha a cena 3D numa imagem menor `scene_` (o `depth_` continua do tamanho cheio; só o canto superior esquerdo é usado), amplia com `vkCmdBlitImage` NEAREST para `color_` (que por isso também tem `TRANSFER_DST`) e desenha o overlay por cima em resolução cheia, numa segunda passada com `LOAD_OP_LOAD`. Em 100 o caminho é o mesmo de antes, sem imagem extra. `scene_` é recriada quando o tamanho muda. Vale para a janela e para `renderOffscreen` (`qwnext-view --scale PERCENT`); validado em 40% sem mensagens de validação.

**Acima de 100** a cena é desenhada maior que a janela e reduzida com filtro linear (com bloom, na própria composição). `depth_` cresce junto (`ensureTarget`). Serve para monitor que só chega ao Hz mais alto numa resolução baixa: ampliar não ajuda ali, porque o sinal enviado ao monitor já é o pequeno; desenhar em dobro e reduzir tira o serrilhado. O HUD é sempre desenhado na resolução da janela. No menu Vídeo, "Upscaling and sharpness" tem os níveis prontos: 50, 59, 67 e 77% (com FSR), 100%, 150% e 200%. Validado em 150% (MSAA 4x) e 200% (bloom), com troca durante o jogo, sem mensagens de validação.

### FSR 1 (`r_fsr`, padrão 1)

Com mapa carregado e escala abaixo de 100, `drawFsr` troca a ampliação simples pelo AMD FidelityFX Super Resolution 1: `scene_` é ampliada para `easu_` seguindo as bordas (EASU) e o resultado é realçado para dentro de `color_` (RCAS, 0,2 stop, o padrão da AMD), na mesma passada que desenha o overlay em resolução cheia. Com bloom, a composição vai primeiro para `scene_`. O shader é `fsr.frag`; `src/render/fsr1/` tem os dois arquivos da AMD sem alteração, em licença MIT (`LICENSE.txt`). `r_fsr 0` volta ao caminho anterior. Validado em 50%, com e sem bloom, MSAA 4x e troca durante o jogo, sem mensagens de validação. O ganho está na tabela seguinte.

### FSR 2 (`r_fsr 2`)

Soma vários quadros, cada um desenhado uma fração de pixel ao lado do outro. O código é o oficial da AMD (2.2.1, MIT), em `src/render/fsr2/`; o `README.md` de lá lista o pouco que mudou. `temporal.cpp` é a ponte: entrega os shaders, compilados pelo nosso CMake numa só variante, e lê no SPIR-V o que cada um usa. O resto é do renderizador:

- **Deslocamento:** `clipOf` soma `jitter_` à projeção do mundo, dos modelos e dos efeitos. A sequência vem da AMD (`nextJitter`).
- **Movimento** (`drawMotion`, imagem `motion_`): uma passada de tela cheia calcula, pela profundidade, quanto a câmera moveu cada ponto. Depois o que se mexeu (jogadores, itens girando, portas, a arma) é redesenhado por cima com a posição do quadro anterior. `before` acha a mesma entidade no quadro anterior: mesmo modelo, a mais próxima. A conta parte do olho atual, para não perder precisão longe do centro do mapa.
- **Efeitos:** partículas não têm profundidade. A imagem de antes delas (`keepOpaque`) é comparada com a de depois pela própria AMD, e nesses pontos o passado pesa menos.
- **Recomeço:** mapa novo, salto da câmera de mais de 100 unidades (teleporte, corte, troca de jogador), tamanho novo ou volta de outro modo.
- **Fim:** a imagem vai para `large_` e passa pelo RCAS com 0,4 stop.

Vale a 100% também, como suavização: enquanto está ligado, MSAA e FXAA ficam de fora e as texturas ganham nitidez (`mipLodBias`, regra da AMD). Com a tela dividida, acima de 100% ou numa placa sem os recursos, vale o FSR 1.

Limites: contornos, sprites e coisas transparentes usam o movimento do que está atrás; a animação só conta entre as mesmas duas poses.

Conferido na RX 6800 XT, na dm3. Contra a imagem nativa, a 50%, o erro médio foi 2,5 (FSR 1: 3,4) parado, e 2,8 a 3,8 girando; com o vetor invertido, zerado ou dobrado sobe para 6 a 12. Sem mensagens de validação na placa e no lavapipe, com ASan, trocando de modo, escala e divisão de tela no meio da demo. `qwnext-view` aceita `--fsr N`, `--frames N` e `--pan GRAUS`.

**Custo, no jogo** (demo de 4on4 na dm3, cfg do usuário, 26/12/2026, duas execuções de 7 s, diferença de até 3%):

| Ajuste | 1920x1080: GPU, fps | 2560x1440: GPU, fps |
|---|---|---|
| nativo | 207 µs, 2060 | 268 µs, 1860 |
| FSR 1, 67% | 236 µs, 2040 | 311 µs, 1750 |
| FSR 2, 67% | 508 µs, 1240 | 828 µs, 780 |
| FSR 2, 100% | 657 µs, 955 | 1033 µs, 595 |
| MSAA 4x | 281 µs, 1870 | 434 µs, 1345 |

Numa placa forte o FSR 2 custa mais do que economiza: escolha pela imagem, não pelo fps. Só rende onde a cena sozinha leva mais tempo do que ele. Por isso o padrão continua FSR 1.

### DLSS (`r_fsr 3`, só na compilação opcional)

**Nunca rodou numa placa RTX:** o que segue foi escrito pela documentação e pelo código do Streamline e conferido só até onde uma placa AMD deixa.

`cmake -DQWNEXT_STREAMLINE=<pasta do SDK Streamline 2.14>` compila `dlss.cpp` (só Windows); sem isso o programa não tem nada da NVIDIA. As bibliotecas fechadas (`sl.interposer.dll`, `sl.common.dll`, `sl.dlss.dll`, `nvngx_dlss.dll`) ficam fora do repositório e são procuradas na pasta `dlss`, ao lado do programa. **Não distribuir esse programa** antes de resolver a licença (T5 do roteiro).

`dlss.cpp` implementa a mesma interface `Temporal` do FSR 2, então deslocamento, vetores de movimento, recomeço e realce são os mesmos. `load` vem antes da instância; `supports` diz as extensões e recursos que o dispositivo precisa ter; `attach` entrega o dispositivo e troca as seis funções da swapchain (`hook_`) pelas do Streamline, como o guia de integração manual manda. O modo (DLAA a 100%, Quality, Balanced, Performance, Ultra Performance) é o de tamanho mais próximo entre os que aceitam a escala pedida. O download automático de versões do Streamline fica desligado.

Sem a pasta, sem placa RTX ou se algo falhar, `r_fsr 3` age como FSR 2, e o menu só oferece DLSS quando ele existe. Conferido na RX 6800 XT: a biblioteca carrega, recusa a placa e sai em 86 ms; o jogo segue com imagem idêntica à do FSR 2 e sem mensagens de validação.

**Para testar numa RTX:** compilar com a opção, copiar as quatro bibliotecas para `dlss`, abrir com `r_fsr 3` a 50, 67 e 100%, parado e girando, trocar de modo e de tamanho de janela no meio e ler o que sai com `dlss:` no stderr.

### FXAA (`vid_framebuffer_fxaa`, padrão 0)

Suaviza as bordas da cena 3D pronta, antes do HUD (`fxaa.frag`, escrito aqui sobre a ideia do FXAA de Timothy Lottes). A cena vai para `scene_` e `drawSmooth` a passa para `color_`, já na escala final. Com FSR 1 ativo, roda antes dele: o resultado vai para `smooth_`, que troca de lugar com `scene_`. Qualquer valor diferente de 0 liga; os números de 1 a 17 do ezQuake não mudam a qualidade. Na RX 6800 XT, 1920x1080, dm2: 24 µs de GPU por quadro, contra 45 µs do MSAA 4x (uma execução de cada).

### Contorno de quad e pentagrama (`gl_powerupshells`, padrão 0)

`powerupShells` (scene.cpp) marca quem carrega o item e a arma na mão dele. O desenho é o mesmo casco do `gl_outline`, com 2 pixels em 1080 linhas, e a cor não passa de 1, para o bloom não a espalhar: com 4 pixels e brilho, um jogador distante virava um borrão (25/12/2026). Respeita a profundidade: não aparece através de parede.

`gl_powerupshells_weapon` (padrão 1) põe o mesmo contorno na arma da própria mão, com 6 pixels em 1080 linhas, e tinge a arma com a cor; os itens vêm de `STAT_ITEMS`. Muitas armas de mão não têm o lado que não se vê, então o casco é o modelo inteiro desenhado um pouco mais fundo. `findNormals` (mdl.cpp) mede o volume a partir do centro do modelo: a partir da origem, três armas abertas saíam do avesso.

### Jogadores através das paredes (`gl_spec_xray`, padrão 0)

`xrayPlayers` (scene.cpp) marca os vivos na cor da camisa. O renderizador os pinta com a mistura da água e a profundidade invertida (`GREATER`), logo depois do mundo e antes de todos os modelos: só a parede os esconde, e o próprio braço não mancha o corpo. A parte à vista continua normal.

### Sombras no chão (`r_shadows`, padrão 0; 1 nos ajustes prontos High e Maximum)

1 jogadores, 2 também itens. `shadowsOf` (scene.cpp) escolhe os 32 mais próximos e `world.frag` escurece o chão debaixo de cada um: sem malha extra, sem briga de profundidade, e a sombra acompanha degraus. Fica maior e mais fraca conforme a altura e some a 150 unidades. O olho do anel não faz sombra. Limite conhecido: um piso fino logo abaixo de outro também escurece um pouco, porque não há teste do que está no meio. Com sombras 2 e cáusticas 1, a GPU foi de 174 para 195 µs por quadro na dm2 (RX 6800 XT, 1920x1080, uma execução). `qwnext-view` aceita `--shadows N` e `--caustics FORÇA`.

### Luz ondulando na água (`gl_caustics`, padrão 0; 1 em High e Maximum)

`markWet` (assets.cpp) marca, ao carregar o mapa, as faces cujo lado aberto está em água ou slime. Testa quatro pontos de cada triângulo e ignora os que caem dentro de sólido (parte da face pode estar enterrada em outro bloco; com um ponto só, paredes inteiras da dm3 ficavam sem o efeito). Portas e plataformas contam na posição inicial. Parede que cruza a superfície segue a parte maior. A marca viaja na coordenada do lightmap (x + 2), porque o vértice não tem campo livre. `caustic` em `world.frag` desenha a rede de luz e multiplica a luz do mapa, mais uma parte pequena somada, para aparecer também onde o mapa é escuro; o valor da variável é a força. Com `r_fastturb 1` fica desligada.

### Custo na GPU e placas modestas

RX 6800 XT, 1920x1080, demo de 4on4 na dm2, 25/12/2026, em microssegundos por quadro (uma execução de 8 s cada; diferenças de poucos µs são ruído):

| Ajuste sobre o "Optimized" | GPU |
|---|---|
| nenhum | 223 |
| MSAA 4x / 8x | 300 / 317 |
| sem bloom | 190 |
| anisotropia 1 em vez de 16 | 180 |
| arte original | 165 |
| escala 67% com FSR | 228 |
| escala 50% com FSR / sem FSR | 209 / 162 |
| escala 200% | 509 |
| predefinição Medium | 164 |
| predefinição Competitive / Minimum | 116 / 121 |

- **FSR quase não rende nesta placa a 1080p:** a cena é tão leve que o próprio FSR gasta o que a escala economiza. A 1440p, com a cfg do usuário, também não (tabela do FSR 2). Fora da janela, a 4K (`qwnext-view --bench`, dm3), a cena simples caiu de 1071 para 715 µs a 67% e 515 µs a 50%; com MSAA 4x, brilho, sombras e cáusticas, de 2780 para 1619 e 1054 µs.
- **Nenhuma placa GTX ou RX antiga foi testada.** Quem tem uma deve começar por Medium ou Competitive e só depois baixar a escala.
- **Memória é o limite mais provável:** na mesma cena, 2081 MB de vídeo com `gl_max_size 2048`, 876 com 1024, 551 com 512 e 249 com a arte original. `textureLimit` já impõe 512 a placas com menos de 3 GB e 1024 abaixo de 5,5 GB.
- **É preciso Vulkan 1.3.** Sem ele o cliente mostra o nome da placa, a versão que ela oferece e pede para atualizar o driver.

## Céu e água animados

`Camera::time` (segundos; o cliente usa o relógio de parede, o `qwnext-view` usa `--time`) vai no push constant junto com o olho da câmera e o tipo da textura (`texKinds_`, decidido pelo nome ao carregar o mundo): `*` = água, slime e lava; `sky*` = céu. O bloco de push constants tem 100 bytes (`static_assert`). No `world.frag`:

- **Água** (GLQuake `EmitWaterPolys`): as coordenadas de textura ondulam 8 texels com `sin(st.yx * 0.125 + time)`; sem lightmap, como no Quake.
- **Céu** (GLQuake `EmitSkyPolys`; é o céu com `r_sky3d 0`): direção do olho até o ponto com `z * 3`, normalizada para 378 unidades; a camada de trás (metade direita da textura) rola a 8 unidades/s e a da frente (metade esquerda) a 16; o índice 0 na frente tem alfa 0 (`skyAlpha`) e deixa ver a de trás. Esses texels levam a cor média das nuvens e a leitura não sai da sua metade da textura; antes o filtro misturava o preto deles e desenhava contornos e riscos escuros. Usa a posição do vértice no espaço do modelo, que é o do mundo para o modelo 0.

Conferido no e1m1 (céu `sky4` e `*water0`) em dois instantes, sem mensagens de validação. ponytail: sem transparência de água (`r_wateralpha`) ; entram quando alguém pedir.

## Partículas

`Renderer::setParticles` recebe a lista do próximo quadro (`DrawParticle`: posição e índice da paleta). `drawParticles`, no fim de `drawScene`, monta dois triângulos por partícula voltados para a câmera (meio lado 0,75 unidade, crescendo 0,4% por unidade de distância, como o GLQuake) num buffer visível ao host reescrito a cada quadro, e desenha com o pipeline do mundo: textura 256x1 da paleta (criada com o mundo, `paletteTex_`), sem lightmap, com teste de profundidade e sem mistura. Até 65536 partículas por quadro.

## Efeitos QWNext (`r_particles 2`)

As partículas clássicas (acima) são o `r_particles 1`. O `2`, padrão da predefinição `qwnext`, usa um sistema próprio, dividido em duas partes:

- **`client/effects.{h,cpp}` (CPU):** recebe os mesmos eventos (temp entities, rastros, raios) e só emite os valores iniciais de cada partícula. Ver `client.md`.
- **`fx.vert` / `fx.frag` (GPU):** a partir desses valores e do relógio, o vertex shader calcula posição, arrasto, gravidade, tamanho e cor. Uma partícula viva não custa nada à CPU.

`render/fx.h` define `FxParticle` (64 bytes, um atributo de instância por partícula). As formas são calculadas no shader, sem textura:

| Forma | Aparência | Mistura |
|---|---|---|
| `Glow` | halo redondo | soma luz |
| `Smoke` | fumaça de ruído, que se desfaz com a idade | cobre |
| `Spark` | risco na direção do movimento | soma luz |
| `Ring` | onda de choque | soma luz |
| `Fire` | chama de ruído, miolo mais claro | cobre 88%, para camadas não estourarem no branco |
| `Drop` | gota com luz de cima | cobre |
| `Flame` | chama contínua das tochas: em pé, com ruído que sobe, entorta a ponta e solta línguas | cobre 88% |

| `Plasma` | bola de volume: o shader anda por dentro dela em 9 passos de ruído 3D, com veios mais quentes; rasga e queima até sumir | cobre 90% |
| `Shell` | casca de esfera, clara na borda, com fios de luz correndo | soma luz |
| `Wave` | onda deitada na superfície, que se rasga em línguas | soma luz |
| `Scar` | rachaduras em brasa que esfriam, sobre fuligem | cobre |
| `Ribbon` | pedaço de rastro: dois fios em hélice em volta de um miolo quente, que se abrem e desfiam | quase só soma |
| `Stain` | mancha na superfície, que escorre e seca | cobre |
| `Thread` | gota esticada no sentido do voo | cobre |
| `Mote` | lasca de luz que vagueia, gira e pisca | soma luz |

As oito últimas são o **visual novo** (`fx_* 1`). Cada coisa tem duas cores: a que queima e a que resta quando esfria (âmbar e violeta para fogo, gelo e índigo para raio e teleporte, ácido e petróleo para granada).

- **Deitadas (`Wave`, `Scar`, `Stain`):** ficam paradas, e `vel` guarda para onde a superfície olha. `nearestWall` (`effects.cpp`) traça 14 raios para achar a parede, porque o foguete explode algumas unidades antes dela. O shader apaga o que passa da borda (a profundidade atrás fica longe demais).
- **`Ribbon`:** um pedaço a cada 12 unidades ou mais, de `org` até `org + vel`; `drag` e `gravity` guardam o comprimento do rastro nas duas pontas, e por isso a hélice não quebra na emenda.
- **Custo:** uma explosão a 160 unidades, em 1920x1080 numa RX 6800 XT, leva 777 µs de GPU por quadro, contra 745 µs no visual de fogo e fumaça. Numa demo de dm2, 1996 fps contra 1991.
- **Ver sem jogar:** `qwnext-view --fx --nova --te 3 0.12` (100 e 101 no lugar do 3: rastro de foguete e de granada).

O alfa é pré-multiplicado, então um pipeline só atende às duas misturas (alfa 0 soma, alfa 1 cobre).

- **Anel de instâncias:** `addFx` escreve em `fxBuf_`, um anel de 32768 partículas em memória do host. `[fxTail_, fxHead_)` é o que pode estar vivo. Um lugar só é reusado quando a partícula morreu **e** nenhum quadro em voo ainda o lê (`fxDrawn_` guarda, por slot, a partícula mais antiga que o quadro lê). Com o anel cheio, as novas são descartadas.
- **Bordas suaves:** `drawFx` é uma segunda passada, com a profundidade em `DEPTH_READ_ONLY_OPTIMAL`, testada e amostrada ao mesmo tempo. O quad some aos poucos ao encostar numa parede e também perto do olho. Sem partícula viva, essa passada não existe.
- **Chama (`Flame`):** é a única forma que não nasce e morre aos olhos de quem joga. O `fx.frag` calcula a silhueta e as veias a partir do relógio e da semente da tocha, e por isso ela se move a cada quadro, em qualquer fps. `size0` é a meia largura e `size1` a meia altura; o quad fica em pé e se inclina um pouco para a câmera, para ainda aparecer visto de cima.
- **Partícula longe:** abaixo de meio pixel, ela mantém a largura e perde força, para não piscar.

ponytail: sem ordenação por distância e sem luz do mapa na fumaça; as faíscas não quicam. Entram se fizerem falta.

## Bloom (`r_bloom`)

`Renderer::setBloom(força)`; 0 desliga, e então o caminho é o de antes. Ligado:

1. A cena vai para `hdr_` (`R16G16B16A16_SFLOAT`), onde a luz pode passar de 1. Os texels fullbright (tochas, luzes, lava) recebem 80% a mais (`count.z` no `world.frag`).
2. `drawBloom` separa a luz acima de 1, reduz em 4 níveis (1/4 a 1/32; o de 1/2 saiu em 2026-12-25, ver abaixo) e soma tudo de volta com um filtro de tenda 3x3 (`post.frag`, modos 0 a 2).
3. A passada `Pass::Composite` junta cena e brilho em `color_` (modo 3), já na resolução cheia, e desenha o overlay. O HUD e o menu não brilham.

Com `r_bloom` e escala 3D abaixo de 100, a ampliação é linear, não NEAREST.

O nível de 1/2 custava mais que os outros quatro juntos. As quatro leituras lineares do primeiro passo já cobrem 4x4 pixels, então ir direto para 1/4 não perde luz; a composição multiplica a força por 1,14 para compensar o nível que falta. Mediana de 7 rodadas alternadas de `qwnext-view --bench` (RX 6800 XT, 1920x1080), quadro inteiro da GPU:

| Vista | MSAA 1 | MSAA 4 | MSAA 8 |
|---|---|---|---|
| dm4 parada | 514 → 347 µs | 802 → 716 µs | 792 → 734 µs |
| dm2, lava, demo | 717 → 558 µs | 907 → 884 µs | 900 → 866 µs |

Na lava, a vista com mais brilho, a imagem muda em média 1 nível em 255. Os valores do `--bench` são maiores que os do jogo na mesma placa; servem para comparar entre si. Não compare fps de duas conexões ao vivo: o ponto de nascimento é sorteado e a vista muda o resultado em 8% ou mais.

### Medidas (2026-12-24, RX 6800 XT, 1920x1080, `--selftest 7`, pub1b em e1m2, sem v-sync)

| Configuração | Quadros em 7 s | `present` |
|---|---|---|
| commit 321b5da | 22398 | 258 µs |
| `r_particles 1`, `r_bloom 0` | 23045 | 254 µs |
| `r_particles 2`, `r_bloom 0` | 21478 | 269 µs |
| `r_particles 2`, `r_bloom 1` | 20059 | 291 µs |

Uma execução de cada. Zero mensagens de validação (inclusive sincronização) com tudo ligado. Com os recursos desligados, as 16 capturas de `golden*.sh` e `a2_local.sh` saíram idênticas, byte a byte, às do commit 321b5da. As referências desses scripts estão desatualizadas desde antes (falham também no 321b5da) e precisam ser aprovadas de novo.

Captura: `qwnext-view ... --fx --bloom`; `--te TIPO IDADE` mostra um temp entity à frente da câmera, sem precisar de demo.

## Sprites

`loadSprFrames` (`world/mdl.h`) lê um `.spr` IDSP versão 1 e devolve cada quadro como um modelo de uma pose: um quad no plano y/z (y = esquerda, z = cima, com a origem do quadro do sprite), marcado com `kMdlSpriteFlag`. Um quadro de grupo entra com a primeira imagem. O renderer carrega esses quads pelo mesmo `loadModel`; para sprites, o alfa da textura vira 0 no índice 255 e 1 no resto. No desenho, o quad recebe os ângulos da câmera (pitch invertido, a convenção de entidade do Quake), então fica de frente (orientação parallel do Quake), e o `world.frag` com `kind 3` descarta o índice 255 e pinta o resto sem luz. O teste do sprite vem antes do teste do céu no shader (`kind > 2.5` antes de `> 1.5`). ponytail: só a orientação parallel; as outras (oriented, facing upright) entram quando aparecer um sprite que precise.

## Luzes dinâmicas

`Renderer::setLights` recebe até 32 `DrawLight` (origem, raio; o `MAX_DLIGHTS` do Quake) que vão para um uniform buffer no conjunto 2 (`std140 { vec4 count; vec4 light[32]; vec4 lightColor[32]; }`), reescrito a cada quadro depois da espera da fence. Em superfície com lightmap, o `world.frag` soma `(raio - distância) / 127,5` por luz (R_AddDynamicLights, em luxels na escala do lightmap, onde 128 é a luz normal). Num modelo alias, a mesma soma entra no ambiente, calculada na CPU pela origem da entidade e limitada a 1,5 (o teto de 192 do GLQuake). ponytail: a distância usa a posição em espaço de modelo, então uma porta ou plataforma deslocada recebe a luz no lugar errado; corrigir passando a origem do submodelo quando incomodar.

**Teto da luz nas paredes.** A luz de uma superfície para em 2 vezes a textura, como no `R_BuildLightMap`. Com o bloom ligado há ainda um limite suave para a parte dinâmica (`count.w` = 1,6): um clarão encostado na parede chega perto desse valor sem passar, na mesma cor. Sem ele, o raio batendo numa parede a 24 unidades somava 3,5 vezes a textura e a tela ficava branca. Esse limite também depende da textura: a parte dinâmica só ocupa o que falta para a parede chegar ao branco (no mínimo 0,1), então mármore claro continua com desenho debaixo do clarão e parede escura acende como antes. Sem bloom vale só o limite do Quake.

### Água transparente (`r_wateralpha`)

`Renderer::setWater(alfa)`; 0 mantém a água opaca do Quake. Com alfa acima de 0, as texturas `*` que não são lava, slime nem teleporte (`isWater_`) saem do passe opaco e são desenhadas depois dos modelos com `waterPipeline_` (mesmos shaders, mistura pré-multiplicada, sem gravar profundidade). O mapa guarda cada superfície duas vezes, uma por lado, então o descarte de faces de trás fica ligado para não misturar duas vezes. No `world.frag` (kind 7): quatro ondas que se cruzam, opacidade maior em ângulo raso (Fresnel), linhas claras nas cristas e reflexo das luzes dinâmicas.

O desenho não usa PVS, então o fundo aparece em qualquer mapa, mesmo sem `vis` para água. O servidor, porém, pode não enviar entidades submersas. Quem joga só vê através da água até onde o `watervis` do serverinfo permite (`1 - watervis` é a opacidade mínima, regra do ezQuake); demos e espectadores não têm limite. Com opacidade 1 (o que sobra para quem joga sem `watervis`), a água volta ao passe opaco e grava profundidade: nada submerso aparece por cima dela. Um `watervis` inválido ou negativo conta como 0.

**Efeitos submersos:** são desenhados depois da água, então `Effects::take` marca as partículas que nascem dentro dela (`seed` negativo) e `fx.vert` as enfraquece pela opacidade quando o olho está do outro lado (`Camera::wet`). Vale nos dois sentidos e com qualquer `r_refraction`. As partículas clássicas (`r_particles 1`) seguem com força total, como no ezQuake.

ponytail: a marca é a de onde a partícula nasceu, e não muda se ela atravessa a superfície; superfícies de água sobrepostas seguem a ordem das texturas, não a distância; em submodelos que se movem, o brilho usa a posição original.

### Refração, espuma e reflexo (`r_refraction`, padrão 0)

Menu: Mundo, "Water surface". 1 distorce o que está embaixo e faz espuma onde a água é rasa (paredes, quem está dentro); 2 também reflete a sala. Os ajustes High e Eyecandy usam 1; High eyecandy e Maximum, 2; os outros, 0. Só vale com `r_wateralpha` abaixo de 1 e sem `r_fastturb`.

- **Como:** antes da água, `beforeWater_` fecha o passe, copia a cor (`keepOpaque`) e deixa a profundidade só para leitura; o passe reabre e a água sai por `refractPipeline_`, que é `world.frag` compilado com `REFRACT` (kind 7 apenas; o set 1 vira a cópia e o set 3, a profundidade).
- **Refração:** o ponto atrás da água é deslocado pela inclinação da onda, mais quanto mais fundo, e projetado de novo. Se cair em algo na frente da água, usa o pixel sem desvio: a arma não vaza para dentro dela.
- **Reflexo:** 24 passos pelo que está na tela. O que está fora dela não reflete, e some aos poucos perto da borda.
- **Jogo justo:** a opacidade nunca fica abaixo da pedida, então nada aparece além do que `watervis` permite.
- **Janela:** com refração, as imagens da janela também servem de origem de cópia; ligar ou desligar recria o swapchain.
- **HUD com modelos 3D:** grava profundidade, então ganha um passe próprio depois da água ou dos efeitos (`overlayAlone`).
- **Custo** (RX 6800 XT, 1920x1080, 26/12/2026): demo 4on4 da dm3, média de duas execuções, 3089 fps sem, 2867 com 1, 2829 com 2. Com a água enchendo boa parte da tela, a GPU vai de 62 para 97 e 139 µs por quadro. O passe extra é pago em todo mapa com água, mesmo com ela fora da tela.
- **Limite:** com a tela dividida a água volta a ser simples.

`qwnext-view` aceita `--refraction N` junto de `--water ALFA`.

### Cores do mapa (`r_watercolor` e outras)

`Renderer::setMapColors` recebe cinco cores: água, slime, lava, teleporte e céu (negativo = a do mapa). Cada textura sabe a sua (`colorOf_`), a cor vai em `pc.tint` e `dye()` no `world.frag` troca o tom mantendo o claro e escuro do desenho. O céu com volume recebe a cor em `sky.cpp` (`dyed`). `qwnext-view --dye N R G B` mostra uma cor (N de 0 a 4, na ordem acima).

Dentro de um líquido, a tela inteira ganha um tom, desenhado antes do HUD: as cores do Quake, ou `r_underwatercolor` na água. `v_contentblend` controla a força.

### Luzes coloridas (`r_colorlights`)

Cada `DrawLight` tem uma cor que multiplica o que ela soma: explosão e foguete alaranjados, clarão de tiro amarelado, quad azul, pentagrama vermelho, os dois juntos roxo. As cores ficam em `buildScene` (`SceneLight::color`) e, para foguetes, em `Assets::lights`. Desligado, todas valem branco e a imagem é a do Quake. Ligado, o ponto de impacto do raio também ilumina (`SceneLight::extra`), o que o Quake não faz. No uniform buffer as cores vêm num segundo vetor (`lightColor[32]`); nos modelos alias, o excesso de cada canal sobre o vermelho vai em `tint` no push constant, que passou a 128 bytes.

### Quadros em voo (3)

**Present numa thread própria** (25/12/2026). No Windows, `vkQueuePresentKHR` só volta quando a GPU termina o quadro (medido na RX 6800 XT: tempo de GPU + 100 µs), e era de 24 % a 39 % do tempo da thread principal. `presentAside` entrega a chamada à thread `presenter_`, como a thread de submissão do FTE. Enquanto ela roda, a principal já processa a rede e grava a cena do quadro seguinte. Só o acquire, o blit final e o submit esperam (`takePresent`), porque a fila e a swapchain não podem ser usadas por duas threads. `finishPresent` vem antes de qualquer espera da GPU, upload ou troca de swapchain. Se o acquire falha, o quadro gravado é descartado e as linhas de lightmap que ele levava são reenviadas.

**Lightmap sem parar a GPU.** `updateLightmap` só guarda as linhas que mudaram; `flushLightmap` as copia no command buffer do próximo quadro, a partir de um buffer do slot. Antes, cada passo dos lightstyles (10 por segundo) recompunha o atlas inteiro e esperava a GPU ficar parada. `updateLightmapAtlas` agora refaz só as faces cujo estilo mudou.

**Contornos (`setOutline`).** O ezQuake acha as arestas do mapa filtrando a imagem pronta. Aqui são geometria: `worldCreases` (`world/bsp`) percorre cada reta onde faces se encontram em ângulo e guarda só os trechos vivos, e o `world.vert` (kind 9) abre cada um numa faixa de 1,5 pixel. O MSAA suaviza as linhas. Nos modelos (kind 8), o lado de trás é desenhado de novo, empurrado pelas normais que `weld` calcula. Tudo passa pelo teste de profundidade: nada aparece através de parede. No 4on4 da dm3, ligar os dois não mudou o fps medido.

**Uploads sem espera.** `UploadScope` copia texturas e geometria num command buffer próprio (`kUploads = 3`, com a memória de staging mantida entre usos). Nenhum quadro espera por ele e ele não espera quadro nenhum: a fila executa na ordem. Antes, cada textura parava a GPU e pedia memória nova ao Windows.

**Modelos e imagens preparados fora do quadro.** `stageModel` e `stagePicture` fazem em qualquer thread a parte cara: alocam a memória da GPU, copiam vértices e pixels para um staging próprio e gravam o command buffer (pool, buffer e fence próprios, em `Landing`). A thread principal recebe o resultado (`Staged`) em `loadModel`, `createSkin` ou `loadWorld` e só cria o descritor e envia à fila (`submit`). Sem `ready`, essas chamadas fazem tudo na hora, pelo mesmo caminho. O que não for usado se libera sozinho. `freeLanded`, no começo de cada quadro, devolve o staging das cópias terminadas em outra thread: no Windows, liberar 64 MB levou até 24 ms. No dm4 a 1920x1080, com a arte nova, entrar no mapa tinha 25 quadros acima de 8 ms (até 43 ms); ficaram dois durante a conexão: 41 ms da interface e 72 ms na chegada do mundo.

**Texturas do mapa.** `stageTexture` prepara do mesmo modo toda textura do BSP, também as que ainda são do jogo: antes estas iam uma a uma em `loadWorld`, com o quadro parado esperando a GPU (34 ms no schloss, 27 no e1m2). `Assets::step` entrega as cópias com `sendAhead`, ao menos uma por quadro e o que couber em 3 ms; só depois chama `loadWorld`. As arestas do contorno (`worldCreases`, 5 ms) vêm calculadas da thread em `BspWorld::creases`. Medido em servidor local: o mapa aparece sem quadro acima de 8 ms no schloss e no e1m2; no dm3, de nenhum a um de 10 a 19 ms, conforme a vez.

**Troca de mapa mais rápida (31/12/2026).** Da abertura da demo até o último modelo, na RX 6800 XT, em quatro mapas pequenos: de 290 a 480 ms para 80 a 150 ms com os arquivos do Quake, e de 1,3 a 2,1 s para 0,5 a 0,8 s com a arte nova. O tempo ia em quatro lugares:

- **Memória:** cada textura e cada modelo pedia a sua ao driver, um por vez. Agora `place` reparte blocos de 64 MB (`Block`) entre o que é do mapa; o bloco volta ao driver quando sai o último que o usa. Só entra nele o que vive tanto quanto o mapa; acima de 16 MB, memória própria. `closeBlocks` separa um mapa do outro.
- **Envio:** as texturas eram espalhadas por um décimo de segundo de propósito. Agora cada quadro entrega o que couber em 3 ms (`kBudget`).
- **Modelos:** `beginMap` lê os modelos ao lado do mapa, não depois dele. A textura vai para a placa na mesma thread que a decodificou.
- **Espera pela placa:** `loadWorld` só espera quando há um mapa anterior para soltar.

**Segunda passada (31/12/2026, noite): de 153 para 28 ms** com os arquivos do Quake (quatro rodadas; a arte nova foi de 766 para 615, quase todo o tempo em abrir JPG de 2048 a 4096). Medido chamada a chamada:

- **Blocos que crescem:** o driver limpa a memória que entrega, e três blocos de 64 MB custavam de 40 a 97 ms, com todas as threads na fila. O primeiro agora tem 8 MB (`kFirstBlock`) e cada um seguinte é quatro vezes maior, até 64.
- **Um só conjunto de comandos:** cada textura criava e gravava o seu em paralelo, disputando o driver. Agora a thread só cria a imagem e copia os pixels (`Ready`); `submit` grava todas em `batch_`, e `flush` envia antes de qualquer outro envio à fila e antes de esperar por ela. Quem criar um novo `vkQueueSubmit2` tem de chamar `flush` antes.
- **A espera gravada na demo:** uma gravação começa com o jogador conectando; o relógio agora pula de registro em registro até a lista de modelos acabar (`SvcParser::allModels`), no máximo 5 s, uma vez por mapa. Antes o mapa começava com só o primeiro pedaço da lista, e os outros modelos eram lidos no meio do quadro.
- **Modelos que ninguém anunciou:** `resolve` os lia no próprio quadro e o segurava por até 240 ms com a arte nova. Agora vão para uma thread (`late_`) e aparecem quando prontos.

**Terceira passada (31/12/2026, noite): 18 ms** com os arquivos do Quake e, com a arte nova, **de 615 para 243 ms** da segunda troca em diante (mediana de três rodadas; de 67 a 354 conforme o mapa). A primeira carga com a arte nova segue em uns 650 ms, quase tudo abrindo JPG e PNG.

- **Os modelos ficam na placa:** armas e itens são os mesmos em todo mapa, e com a arte nova só eles levavam 500 ms. `Assets::takeModels` os tira do mundo que vai sair (`reclaimModel`, `reclaimSkin`), e `Assets::keep` os entrega ao próximo, mesmo que seja outra demo ou outro servidor. Só valem com a mesma arte (`wornArt_`) e os mesmos arquivos: quem troca o `Vfs` não os passa adiante. O que o mapa novo não usa é solto em `beginMap`.
- **Blocos próprios:** `open_` separa o que é do mapa do que pode ficar (modelos, skins, imagens), para um modelo guardado não prender um bloco cheio de texturas velhas.
- **Blocos reaproveitados:** o que o mapa solta espera em `spare_` pelo próximo; o driver levava de 2 a 9 ms por bloco e atende uma thread por vez. Depois de 2 s sem uso volta ao driver, um por quadro. Se a placa encher, volta na hora (`allocateOrTakeBack`).
- **Envio ao chegar:** cada imagem vai para a placa assim que é aberta (`toSend_`), não só quando o mapa inteiro está lido, e a memória por onde ela passou já serve à seguinte.

O preço: trocando de mapa sem parar, com a arte nova, o jogo ocupa 2,8 GB de vídeo em vez de 1,5; parado, os blocos livres voltam. E são mais quadros de 10 a 50 ms durante a carga, quando ainda não há mapa na tela. `QWNEXT_TIMES=1` escreve no terminal o primeiro quadro, a abertura, o primeiro quadro do mapa e o último modelo, para um cronômetro de fora.

**Texturas com furos.** Uma textura cujo nome começa com `{` (grades, janelas, folhas, gelo) tem furos onde a do mapa usa a cor 255. `cutHoles` (`render/sky.cpp`) põe isso no alfa e dá aos furos a cor média do resto, para o rosa não vazar nas bordas; o `world.frag` (tipo 0,25) descarta alfa abaixo de 0,333, o limite do ezQuake. Uma imagem de pacote no lugar dela recebe os furos do original, então pode ser `.jpg`; a transparência e o `_luma` próprios dela não são usados.

**Skins dos jogadores.** `pictureSkin`, `tintedSkin` e `bodySkin` passam por `Assets::skinOf`: a imagem é lida, pintada e preparada em outra thread, e o jogador usa a skin do próprio modelo até ela chegar. Antes, o primeiro jogador a aparecer parava o jogo por 34 ms. Com `loadMap` (visualizador, testes) a skin é esperada, para uma imagem só já sair certa.

**Menu.** O cliente monta o menu uma vez, sem mostrar, no primeiro quadro; a primeira abertura em uma demo caiu de 67 para 12 ms.

**Buffer de índices.** Os modelos usam o seu; depois deles o do mapa é ligado de novo, para o céu 3D e a água transparente. O contador `validation messages` do cliente só funciona com `--validation`; ao ligar a camada por `VK_LOADER_LAYERS_ENABLE`, procurar `VUID` na saída.

**Modelos indexados.** `weld` (`world/mdl`) junta os cantos de triângulos que são o mesmo vértice em todas as poses; `loadModel` manda também os índices. O corpo do jogador novo, com 57 mil cantos por pose, ocupava 156 MB. Na CPU fica só a primeira pose, que o `padSkin` usa.

Entrada na dm4 ao vivo, com esses dois: todos os modelos prontos em 1,35 s (eram 3,4 s) e pior quadro depois do mapa de 49 ms (era 137 ms).

Medida (demo 4on4 na dm3, 1920x1080 em tela cheia, MSAA 8x, bloom, anisotropia 16x, com outros programas usando a GPU): de cerca de 1200 para 1520 fps. Sem MSAA e bloom: 2270. O MSAA 8x custa cerca de 130 µs de GPU por quadro e o bloom, 115.

`present()` não espera mais a GPU a cada quadro. Há `kFrames = 3` slots (eram 2 na medida abaixo) (`struct Frame`). Cada slot tem o que a CPU reescreve por quadro: command buffer, fence, semáforo de acquire, buffer de luzes e o descriptor dele, buffers do overlay e das partículas.

- `beginFrame()` espera só a fence do slot que vai ser reusado e aponta os membros de trabalho (`cmd_`, `fence_`, `acquired_`, `lightBuf_`, `lightSet_`, `uiVerts_`, `uiIdx_`, `partVerts_`) para ele. `endFrame()` guarda no slot os buffers que cresceram e passa para o próximo.
- `color_`, `depth_` e `scene_` continuam únicos: a fila é uma só e as barreiras do início do quadro cobrem a leitura (blit) do quadro anterior.
- Uploads e `renderOffscreen` chamam `idleOrThrow()` antes de usar `cmd_`, porque ele pode pertencer a um quadro ainda em voo. São raros (texturas novas, capturas).
- **Medida** (Windows, RX 6800 XT, `vsync 0`, demo pub1b.qwd em e1m2, 1280×720, 10 s): 22676 quadros (cerca de 2270 fps) com 1 quadro em voo e 38113 quadros (cerca de 3800 fps) com 2. A meta continua acima de 5-6 mil fps (ezQuake no mesmo hardware); os próximos gargalos a medir são o trabalho de UI e de entidades por quadro na CPU.
- A validação (inclusive a de sincronização) segue com zero mensagens nos testes do WSL.

### Tempo de GPU (`Renderer::gpuMicros`)

Dois timestamps por quadro (`timePool_`), do fim do quadro anterior ao fim da cena com o HUD, lidos quando o slot volta a ser usado; por isso não param a GPU. O cliente imprime a média no fim (`frame time us: ... gpu`), e o `qwnext-view --bench`, a média de 2000 quadros de uma vista parada. A cópia para a janela fica de fora.

**Medida de 2026-12-24, dm3 ao vivo, todos os efeitos, 1920x1080:** laço 88 µs, interface 35, `present` 215, GPU 149. A GPU trabalha menos da metade do quadro: o fps hoje depende da CPU e do driver, não dos efeitos.

### O que limita o fps em 2026-12-23

Medições com `--selftest`, que imprime `frame time us: loop, ui, present` ao final, mais timestamps de GPU. Configuração: Windows, RX 6800 XT, pub1b.qwd, cerca de 250 µs por quadro.

- **CPU:** cerca de 20 µs no laço do jogo e 20 µs na UI (RmlUi). Dentro de `present`, cerca de 45 µs para gravar e submeter, 20 µs no acquire e 35 µs no `vkQueuePresentKHR`.
- **GPU:** executa o quadro em cerca de 85 µs. O tempo não muda com a resolução, com a escala 3D (25%) nem com o HUD.
- **O resto é espera:** cerca de 120 µs aguardando a fence do slot. A GPU fica parada esperando a imagem da swapchain voltar do apresentador do Windows (DWM). Isso vale em janela e na tela cheia atual, e também com 3 quadros em voo e +2 imagens na swapchain.
- **Já aplicado:**
  - `IMMEDIATE` preferido a `MAILBOX` com v-sync desligado;
  - 3 quadros em voo;
  - `minImageCount + 2`;
  - geometria estática (mundo e poses de modelos) em memória do dispositivo via staging (`createStaticBuffer`).
- **Próximo:** tela cheia exclusiva ou flip independente (`VK_EXT_full_screen_exclusive`, janela sem bordas do tamanho exato da tela) para tirar o DWM do caminho, e reduzir as chamadas de driver por quadro (gravar menos, reaproveitar command buffers).

### Céu com volume (`r_sky3d`)

Nuvens de verdade no lugar da textura que rola: têm altura, espessura, lado claro e lado escuro, e ficam numa camada a 2200–4300 unidades acima do jogador. Quem anda vê as de cima passarem mais depressa que as do horizonte. Ligado no preset `qwnext` e na aba Vídeo ("Céu 3D"); desligado nos outros presets e em `qwnext.cfg` antigos que não sejam do `qwnext`. O `r_fastsky 1` vence.

**O céu continua sendo o do mapa.** `skyTones` (`sky.cpp`) lê a textura original e tira dela a cor das nuvens, das partes claras e do fundo, além de quanto da frente é nuvem. O dm3 segue lavanda, o e1m2 roxo com fundo quase preto. A luz média da tela fica perto da original (dm3: 99,6 contra 99,7; mapas `sky1`: de 85% a 96%). Uma textura que só tem estrelas ou é toda preta fica como o Quake a desenha.

**Como desenha.** O `sky.frag` anda 32 passos dentro da camada em cada raio de visão e soma nuvem e luz:

- A forma vem de um cubo de ruído 64³ que se repete (`skyNoise`, dois canais: volumes redondos e bordas desfiadas), feito uma vez na CPU, em 0,15 s, na primeira vez em que a opção liga. Se faltar memória para ele, o céu clássico fica.
- Todos os valores do cubo são igualmente comuns. Por isso um limiar vira direto a fração de céu coberta.
- Duas amostras na direção da luz dizem quanta nuvem há entre o ponto e ela; daí saem o contorno claro e a barriga escura.
- Abaixo do horizonte há outras nuvens, e as duas metades se encontram na névoa. Antes elas se espelhavam numa linha reta.
- As estrelas só aparecem onde o fundo é escuro, atrás das nuvens.
- O início de cada raio é sorteado por pixel e muda com o tempo, para trocar faixas por um grão fino que o olho não separa.

**Custo.** O céu é desenhado depois de tudo o que é sólido, então pixel escondido não custa nada. Onde a placa tem `VK_KHR_fragment_shading_rate`, a conta é feita uma vez a cada 2x2 pixels (`Kind::Sky`): a imagem é macia e a diferença não aparece. Tempo de GPU medido com `qwnext-view --bench` (RX 6800 XT, 1920x1080, bloom): vista normal do dm3 de cerca de 195 para 235 µs; tela quase só com céu, de cerca de 197 para 330 µs. No dm3 ao vivo, com todos os efeitos, são 149 µs de GPU por quadro e 3060 fps.

ponytail: sem sombra das nuvens no chão . As nuvens de um submodelo que se move usam a posição original dele.

### Céu de imagens (`r_skyname`)

Seis imagens no lugar das nuvens, com os nomes do ezQuake: `env/` ou `gfx/env/`, `NOMErt`, `bk`, `lf`, `ft`, `up` e `dn` (com ou sem `_` no meio), em `.tga`, `.png` ou `.jpg`.

- **Escolha:** menu Mapa, linha "Sky pictures", com um botão para cada céu encontrado; no console, `r_skyname NOME` ou `loadsky NOME|none` (sozinho, lista). Vazio (padrão) usa o céu que o mapa pede no `worldspawn` (`sky` ou `skyname`), quando os arquivos existem; `off` nunca usa.
- **Diferente do ezQuake:** o céu pedido por um mapa não troca a escolha do jogador, e um nome errado deixa o céu do mapa em vez de falhar.
- **Como desenha:** `loadSkybox` lê as seis em paralelo, fora do quadro, e `Renderer::setSkybox` faz um cubo com mips. O `skybox.frag` só olha a direção. Vale a ordem: `r_fastsky`, céu de imagens, `r_sky3d`, céu do Quake.
- **Teste:** `qwnext-view --sky NOME`. ponytail: sem o vento dos `_wind.cfg`.

### Céu simples (`r_fastsky`)

`Renderer::setFastSky(true)` faz as superfícies de céu (kind 2) serem desenhadas como kind 4. O `world.frag` pinta essas superfícies com a cor média da textura do céu, lida da menor mip (`textureLod` em 16), com a gama aplicada e sem as duas camadas rolando. O cliente repassa a opção a cada quadro, e ela aparece na aba Vídeo como "Céu simples".

### Visão ampla natural (`fov_natural`, padrão 0)

Com campo de visão largo a projeção comum estica o que está nos lados: a 130° um jogador na borda aparece mais de duas vezes mais largo. `fov_natural 1` (Vídeo, "Natural wide view") troca a projeção pela de Panini: linhas verticais continuam retas, o que está nos lados mantém a forma e o centro cresce. `fov_natural_scale` vai de 0 (comum) a 1 (inteira).

- **Como:** a cena, com todos os efeitos, vai para `broad_`, maior que a janela, e `wide.frag` a curva para o tamanho da janela antes da HUD, que fica como estava. A imagem maior (até 1,6 vez por lado, `Wide::zoom`) paga a nitidez do centro; perto dos lados cada pixel é a média dos que ele cobre.
- **Custo:** a 130° são 2,6 vezes mais pixels de cena. `renderscale` vale sobre a imagem maior e devolve o fps.
- **Os quatro cantos mostram o mesmo que antes**, então não se vê nada além do que o `fov` já dava. O limite do `fov` passou de 130 para 140, igual ao do ezQuake.
- **Nomes e números sobre jogadores** seguem a mesma conta (`Wide::place` em `camera.h`). Com a tela dividida a opção não vale.

### Paredes simples (`r_drawflat`)

Superfícies comuns do mundo (kind 0) viram kind 5, multiplicadas pelo lightmap e pelas luzes dinâmicas. Os valores são os do ezQuake: 1 tudo, 2 só pisos e tetos (normal com |z| > 0,5), 3 só paredes. `r_floorcolor` e `r_wallcolor` dão a cor ("R G B"); vazias, o padrão, cada superfície fica com a cor média da textura (menor mip). `setDrawFlat` leva as duas ao `world.frag` em `pc.tint` (x piso, y parede, em 0xRRGGBB; -1 cor média, -2 com textura). Água e céu continuam como antes. O `r_drawflat_mode` do ezQuake não existe. O ruleset `mtfl` desliga tudo para quem joga.

`r_drawflat_mode` escolhe como: 0 uma cor (padrão), 1 a textura multiplicada pela cor, 2 a cor com só o brilho da textura (pesos do ezQuake). Em 1 e 2 a textura continua lida, e sem cor escolhida vale branco.

### Líquidos simples (`r_fastturb`) e predefinições visuais (`gfx_preset`)

- **`r_fastturb`:** água, lava e slime (kind 1) viram kind 6, sem a ondulação, numa cor só e sem luz, como já eram antes.
- **`gfx_preset NOME`:** roda um conjunto de opções de uma vez e fica guardado no `qwnext.cfg`. No menu, cada conjunto tem a própria linha no começo da aba Vídeo, com o que ele muda escrito embaixo, em ordem do mais bonito ao mais simples e com o número do degrau no nome (8 = mais bonito); escala 3D acima de 100% volta a 100% em qualquer um deles; o console aceita também os nomes em inglês (`fastest`, `fast`, `faithful`, `clear`, `medium`, `maximum`, e os antigos `minimum`, `competitive`, `classic`, `optimized`, `high`). Logo abaixo ficam a arte inteira de uma vez (`r_newart`) e o `cfg_reset`, que volta todos os ajustes ao padrão, menos o nome, e guarda os anteriores em `qwnext.cfg.before-reset` (`cfg_reset undo` os traz de volta).
  - **A arte escolhida fica:** um preset com arte nova só mexe em `r_newart_*` quando as quatro partes estão na arte do Quake; aí põe a remodelada (1). Antes todos rodavam `r_newart 1`, e escolher "Maximum" trocava as armas novas pelas remodeladas.
  - **Escolher para este PC (`video_test`, `src/client/video_test.h`):** botão "Test" no alto de Settings > Video, e uma pergunta na Home enquanto não existir `configs/video-test.txt`. Abre um mapa daqui (dm3 ou o primeiro que houver), sem v-sync nem limite de FPS, e mede 1,5 s de cada degrau, do Maximum ao Fastest, sem Faithful e Clear view, que são gosto. Fica com o primeiro que passa do dobro da taxa da tela (no mínimo 240): o mapa está vazio, e uma briga custa mais. Se nenhum passa, com o mais rápido. Esc para e volta tudo. Nada é salvo sozinho; as medidas ficam em `configs/video-test.txt`. Não roda durante uma partida ou demo.
  - É uma escada só: do `medio` para cima cada degrau tem tudo do anterior e mais. O estilo dos efeitos é o plasma em todos; "Fogo e fumaça" é uma escolha à parte, em Effects, "Look of all the effects" (`fx_* 2`).

| Degrau | Nome no menu | `gfx_preset` | O que tem |
|---|---|---|---|
| 1 | Fastest | `minimo` | paredes lisas, sem partículas nem arma na mão |
| 2 | Fast | `competitivo` | arte do Quake, céu e líquidos simples, sem luzes dinâmicas |
| 3 | Faithful | `classico` | tudo como no Quake |
| 4 | Clear view | `limpo` | arte nova, sem clarões, halos nem brilho; efeitos pequenos |
| 5 | Medium | `medio` | arte e efeitos novos, sem bloom, luz colorida nem céu 3D |
| 6 | Eyecandy | `eyecandy` (e o antigo `qwnext`) | mais bloom, luz colorida, céu 3D e contorno dos poderes |
| 7 | High eyecandy | `higheyecandy` (e o antigo `alto`) | mais MSAA 4x, sombras, halos, cáusticas e raio com brilho 0,6 |
| 8 | Maximum | `maximo` | mais MSAA 8x |

**Ao lado dos quatro modos do ezQuake** (`misc/cfg/gfx_gl_*.cfg`):

| ezQuake | O que muda lá | Aqui |
|---|---|---|
| fastest | paredes lisas, texturas mínimas, sem partículas, luzes nem arma | `minimo` (`fastest`) |
| faithful | pontos quadrados, clarão e luz dos tiros, texturas suaves | `classico` (`faithful`) |
| eyecandy | fogo, faíscas e rastros; **sem** clarão da arma, luz de foguete ou de explosão, nem tela colorida | `eyecandy`, com o nosso plasma e com as luzes |
| high eyecandy | o mesmo com todas as luzes, halos, cáusticas e contorno dos poderes | `higheyecandy` |
| clear view | arte nova sem nada na frente do adversário: sem clarão, halo, brilho, contorno nem névoa; efeitos a 30% da quantidade, pequenos e curtos; raio fino a 60% | `limpo` (`clear`) |
| não tem | efeitos de plasma, brilho (bloom), céu 3D | do `medio` para cima |

Todos definem `cl_muzzleflash`, `r_explosionlight` e `r_rocketlight`, para sair do `limpo` devolver as luzes. As cores da tela (`v_*cshift`) ficam como o jogador deixou.

**`r_shaftlook`** (Efeitos, "Lightning bolt"): 1 desenha o nosso raio (padrão; núcleo fino e dois fios, criado em `ownBolt`, 40 formas por segundo), 0 o modelo do Quake. Vale também para os raios desenhados pelo módulo CSQC, assim como `r_shaftglow`.

O perfil não mexe em `r_shaftlook`: o raio é escolha do jogador, e os dois ficam no menu.

**Brilho sem estourar o branco:** `fx.frag` cobre o fundo na proporção da cor somada, e `world.frag` limita a luz dinâmica ao que falta para o branco; assim explosão e raio aparecem também sobre parede clara. Normal de triângulo menor que um pixel vale "para cima" (`facing`), e o raio fino tem coordenada de textura que varia ao longo dele: sem isso o filtro de textura devolvia pontos pretos.

**Cáusticas em paredes:** as duas projeções (yz e xz) são misturadas pela direção da parede. Escolher só a do eixo mais próximo chiava nas paredes a 45°, comuns em mapas redondos.

### Resolução alvo dos benchmarks

> **Correção de 2026-12-24:** as medições desta página feitas com `--selftest` não são 1920x1080 puro. Esse modo toca a 4x, pausa, abre o menu e encolhe a janela para 3/4 na metade do tempo. Servem para comparar versões entre si, não com outros clientes. A medição oficial agora é `--timedemo` (`testes.md`).

A medição oficial usa Full HD ou mais, em monitor de alta frequência. Comando: `--size 1920x1080` ou `--size 2560x1440`, com `--timedemo` em pub1b.qwd e v-sync desligado. Medições de 2026-12-23 na RX 6800 XT, em janela, ainda com `--selftest`:

| Resolução | Padrão | Mínimo (`gfx_preset minimo`) |
|---|---|---|
| 1920x1080 | 3775 fps | 4055 fps |
| 2560x1440 | 2860 fps | 3530 fps |

O tempo continua dominado pela espera da apresentação (cerca de 220 µs); a CPU fica em cerca de 40 µs.

**Onde vai o tempo (26/12/2026, RX 6800 XT, `--timedemo` de um 4on4 no dm3, Windows 11):** entre o fim de um quadro e o começo do seguinte a placa passa cerca de 160 µs sem trabalhar para nós, em qualquer resolução. O tempo está dentro de `vkQueuePresentKHR` (335 µs a 1920x1080, 155 µs a 640x360). O que foi experimentado, a 1920x1080, e não entrou:

| Tentativa | fps |
|---|---|
| como está | 2515 |
| tela cheia (sem borda) | 2510 |
| `VK_EXT_full_screen_exclusive`, permitido e controlado pelo jogo | 2503, 2516 |
| cena e cópia final em envios separados | 2425 |
| apresentar pela fila de computação | 2502 |
| as duas coisas juntas | 2622 |

Com 2, 4 ou 8 imagens e com `MAILBOX` também não houve ganho. Os 5% das duas filas juntas não pagam as imagens compartilhadas e a segunda fila. Menos trabalho da placa e do processador continua valendo: o quadro é a soma dessa espera com o maior dos dois.

Com `gfx_preset competitivo` a 1280x720 o quadro já é só essa espera mais o tempo da placa (95 µs): cerca de 4000 fps neste PC, também com as duas filas (3838 contra 3991). No mesmo dia o trabalho do processador por quadro caiu de 238 para 120 µs, sem contar a gravação dos comandos: HUD repetido por 4 ms (`ui.md`), variáveis lidas de `known` em vez de um mapa de até 4096 nomes (`Vars::version` avisa a mudança) e a luz do chão guardada por entidade parada (`Assets::lit_`). Quem tem processador mais lento ganha mais.

**Contra o ezQuake (26/12/2026):** 4on4 do dm3 em MVD (87 885 quadros), 1920x1080 em janela, mesma máquina. O ezQuake 3.7.0-dev, com a configuração padrão dele, deu 3370, 3384 e 3314 fps. Nós estávamos em 3018 e 3034 com `gfx_preset competitivo`. O que faltava era da placa:

| Mudança | `competitivo`: placa, fps | cfg de um jogador: placa, fps |
|---|---|---|
| antes | 151 µs, 3034 | 245 µs, 2507 |
| paredes só do lado da frente | 138 µs, 3145 | 217 µs, 2706 |
| e `wallPipeline_` | 127 µs, 3209 | 194 µs, 2873 |

Isso ainda deixava 5% de diferença. O resto estava na cópia final, de `color_` para a imagem da janela: 22 µs por quadro, fora do tempo de placa que o cliente mostra. Medidas alternadas, na mesma hora, com o ezQuake em 3395 fps:

| Caminho até a janela | `competitivo` | cfg de um jogador |
|---|---|---|
| com a cópia | 3215 e 3102 fps | 2857 fps |
| direto (`direct_`) | 3515 e 3594 fps | 3071 fps |

**Desenho direto na janela (`direct_`).** Sem V-sync, e quando a janela aceita RGBA8 como alvo de cor, `color_` é a própria imagem do swapchain durante o quadro (`Borrowed`). Como o quadro é gravado enquanto o anterior ainda está no `vkQueuePresentKHR`, a imagem é reservada um quadro antes (`reserveImage`), com um semáforo a mais que os quadros em voo. Com V-sync a reserva custaria um quadro de atraso, e com o módulo DLSS o swapchain passa por ele: os dois seguem com a cópia.

**O que não rende nessa cena.** Sem desenhar parede nenhuma, com a cópia: 3209 e 3364 fps. A geometria do mapa custa uns 18 µs por quadro; cortar por PVS ou pelo campo de visão recupera só uma parte disso no dm3 (mapas maiores não foram medidos).

Um passe de profundidade das paredes antes da cena foi experimentado e não entrou: 3080 fps no competitivo e 2772 na outra, contra 3145 e 2706 sem ele. A imagem das paredes foi comparada em 74 vistas de 14 mapas: no máximo 7 pixels diferentes, em junções, fora uma vista de `race32c` com 1418 pixels nas bordas, sem diferença a olho nu.

## Nitidez: `r_msaa` e `r_anisotropy`

`Renderer::setSmoothing(msaa, anisotropia)` recebe os dois valores a cada quadro e só trabalha quando mudam. Os dois descem até o que a placa oferece.

- **Anisotropia:** recria o sampler das texturas e reescreve os descriptor sets do mundo, dos modelos e do céu.
- **`gl_texturemode`** (Vídeo, "Texture pixels"; padrão `gl_linear_mipmap_linear`): qualquer valor que comece com `gl_nearest` deixa os pontos da textura quadrados de perto. De longe a redução continua suave, para não cintilar.
- **`gl_miptexlevel 0..3`** (Mundo, "Texture detail"): o mundo deixa de usar os níveis mais nítidos (`minLod` num sampler só do mundo; modelos e céu ficam inteiros).
- **MSAA:** a cena vai para `msColor_`/`msDepth_`, com várias amostras, e é resolvida na imagem que receberia a cena sem MSAA. O resto (efeitos, bloom, escala, HUD) continua com uma amostra. Trocar o número de amostras recria os seis pipelines da cena.
- **Profundidade:** as partículas leem a profundidade, então ela também é resolvida, pela primeira amostra (`SAMPLE_ZERO`, que toda placa tem). Essa escrita acontece no estágio `COLOR_ATTACHMENT_OUTPUT`, e as barreiras contam com isso.
- **Lightmap:** `lmuv` é `centroid`; sem isso, um pixel na borda da face leria o lightmap da face vizinha no atlas.

Medido em 24/12/2026, RX 6800 XT, 1920x1080, predefinição `qwnext`, `--timedemo` do e1m2, duas rodadas:

| Ajuste | fps |
|---|---|
| sem MSAA, anisotropia 1 | 2288, 2323 |
| sem MSAA, anisotropia 16 | 2297, 2460 |
| MSAA 2, anisotropia 16 | 1697, 1992 |
| MSAA 4, anisotropia 16 | 1727, 1712 |

Por isso a predefinição `qwnext` liga a anisotropia em 16 e deixa o MSAA desligado, para o jogador escolher. Não há FXAA.

## Baixa latência (`r_lowlatency`)

Vale em qualquer placa. `inputPoint()`, logo antes de ler mouse e teclado, espera a placa terminar quadros já enviados, para poucos ficarem na fila: até 3 no nível 0, 2 no nível 1 (padrão), 1 no nível 2. No nível 0 a espera também mudou de lugar: antes vinha depois da leitura, e o mouse envelhecia nela. Nos níveis 1 e 2 entra ainda o Anti-Lag 2, onde existe.

**Medição (31/12/2026, RX 6800 XT, demo, janela 1920x1080 sem foco):** do ponto em que o mouse é lido até a placa terminar o quadro (`measureDelay`, com `VK_EXT_calibrated_timestamps`; o `--selftest` e o `--timedemo` imprimem `input to finished picture`). Não inclui o caminho do mouse até o Windows nem o monitor.

- **Sem limite de fps, arte nova, 4 rodadas alternadas:** nível 0, 0,57 ms e 3776 fps; nível 1, 0,38 ms e 3641 fps (um terço a menos de atraso por uns 3% dos fps). Nível 2, uma rodada: 0,41 ms e 1777 fps, sem vantagem nesse caso.
- **Placa no limite (3D a 200%, MSAA 8x), uma rodada:** antes, 2,6 a 2,9 ms; nível 1, 1,5 ms; nível 2, 0,87 ms com uns 20% menos fps.
- **`cl_maxfps 1000`:** sem diferença (0,67 ms), a fila já está vazia.
- **Anti-Lag 2:** ligar e desligar não mudou o atraso de forma clara nesta medida; quem reduz é a nossa espera. A janela estava sem foco, o que pode influir.

**O custo do nível 1, depois:** boa parte dos 3% era o Windows demorando a acordar o cliente. Agora `inputPoint` pergunta sem dormir por até 0,5 ms antes de esperar dormindo. Sete rodadas alternadas, sem limite de fps: nível 0, 3588 fps e 0,50 ms; nível 1 dormindo, 3463 e 0,40; nível 1 agora, 3547 e 0,40 (1,2% dos fps). Repetido em nove rodadas pareadas com a pausa do processador no laço: 3534 sem e 3549 com o nível 1, diferença menor que a variação entre rodadas (6%), e 0,50 contra 0,40 ms.

### Anti-Lag 2 do driver

- **O que faz:** usa a extensão `VK_AMD_anti_lag`, sem SDK. `inputPoint()` avisa o driver logo antes de ler teclado e mouse, e o driver pode esperar ali para que nenhum quadro fique na fila da GPU. Outro aviso, com o mesmo número de quadro, vai antes do `vkQueuePresentKHR`.
- **Onde vale:** só em placas e drivers que oferecem a extensão. Nas outras a chave não tem efeito, e o console avisa. Ligado por padrão; desligado no `--timedemo`.
- **Nome:** não se chama "antilag" porque no QuakeWorld isso é a compensação de lag do servidor.
- **Medição (RX 6800 XT, dm3 ao vivo, 1920x1080, MSAA 8x, duas rodadas alternadas):** desligado, 1459 e 1507 fps, 99% em 1,79 e 1,82 ms; ligado, 1923 e 1926 fps, 99% em 1,03 e 1,13 ms. O atraso entre o clique e a tela ainda não foi medido.

### Alvos da cena antes do mapa

Enquanto não há mapa, o `recordScene` já cria as imagens do bloom (`ensureHdr`) e do MSAA (`ensureMs`). Criadas no primeiro quadro do mundo, elas custavam 51 ms na hora de entrar no servidor; agora esse custo fica no primeiro quadro da janela. Medido no dm4 em 1920x1080: o quadro que recebe o mapa foi de 69 para 18 ms (os 17 restantes eram do loop do cliente).

Esses 17 ms caíram para menos de 9 (abaixo do que o aviso de quadro lento mostra), também no dm4, com três mudanças:

- `kUploads` passou de 3 para 10: com três cópias em andamento, a paleta, o lightmap e os vértices esperavam as texturas do mapa terminarem de copiar (5 ms).
- As imagens já enviadas são liberadas na thread que lê os modelos (`Assets::step`); no Windows, liberar isso no loop custava 5 ms.
- O mapa que sai (`destroyWorld`) não é liberado na hora: `scrap` põe cada imagem e buffer na fila de `landing_`, sem fence, e `freeLanded` solta um por vez em outra thread. Trocar de demo e mapa custava um quadro de 148 ms; agora nenhum passa de 9. Por um instante os dois mapas ficam na memória da placa.
- Medido em 25/12/2026: os quadros de 15 a 20 ms perto de 0,4 s depois de abrir o jogo vêm do `present` e aparecem também no menu, sem mapa: são da janela nova, não da carga.
- Tela cheia exclusiva (`VK_EXT_full_screen_exclusive`) testada e deixada de fora: permitida ou proibida, três medidas de cada na demo 4on4 da dm2 deram 1604 a 1687 fps, contra 1600 a 1635 sem a extensão, ou seja, nenhum ganho.
- As hulls de colisão são lidas em outra thread (`hulls`, no `client.cpp`). Ao vivo, a predição começa quando elas chegam; numa demo também não se espera, só no `--timedemo`.

## Mapas livres (GPL) sem textura

O `gpl_maps` do nQuake traz os mapas da id com texturas de uma cor só; um `dm3.bsp` desses solto em `qw/maps` passa na frente do que está no `pak1.pak`. `fillBlankTextures` procura as outras cópias do mesmo mapa (`Vfs::read(..., copy)`) e pega delas os pixels, por nome e tamanho. Geometria, luz e checksum continuam os do mapa usado. Sem outra cópia (Quake sem `pak1.pak`), as paredes seguem lisas.

## Distância, luz forte e itens simples

- `Camera::reach` (`r_farclip`) é o plano distante de `viewProjection`, `fromPicture`, das partículas e dos ampliadores de imagem. Todos leem dela.
- `setBloom(força, keeps)`: com `r_bloom_tonemap 1` o modo 4 de `post.frag` comprime pelo canal maior, então a cor se mantém; sem ele, o modo 3 estoura no branco.
- `DrawEntity::stands` só vale para as figuras dos itens simples; os sprites do jogo seguem de frente para a câmera.
- `gl_flashblend 1`: `setLights` recebe lista vazia e cada luz vira uma partícula `Glow`, renovada a cada 25 ms.

**Texturas rápidas (`r_texturecache`, 01/01/2027).** Abrir JPG era quase todo o tempo de uma troca de mapa com a arte nova. `TextureCache` (`client/texcache`) guarda em `qwnext/cache/textures` cada imagem grande (512 ou mais de largura) já em BC7, com todos os tamanhos menores, e a placa a recebe como está (`recordPacked`).

- **Na primeira vez** a imagem é aberta como antes, e até quatro threads de prioridade ociosa fazem a cópia depois (`want`), cerca de 1 s por imagem de 2048. Quem fecha o jogo no meio perde só a que estava sendo feita (`.tmp`).
- **A chave** é o conteúdo dos arquivos (imagem e `_luma`) mais o `gl_max_size`: trocar a textura no disco faz outra cópia sozinho. Mudar o formato ou o empacotador pede outro `kMagic`.
- **`Picture::packed`** vai junto de uma miniatura de até 256 em `rgba`, que é o que `brightColor` lê para as lâmpadas. Quem só conhece `rgba` continua funcionando.
- **Ficam de fora:** texturas com furos (`{`), corpos dos jogadores e skins (são pintados na CPU), céu e menu.
- **Disco:** no máximo 4 GB (`kLargest`), saem as menos usadas; nada é gravado com menos de 2 GB livres. Apagar a pasta é seguro.
- **Qualidade:** só o modo 6 do BC7. De 38 a 44 dB em sete texturas; na mesma vista do dm3, diferença média de 0,5 em 255.

Medido na RX 6800 XT, 1920x1080, visual `qwnext`, rodadas alternadas: primeira carga do dm3 de 630 a 811 para 193 a 213 ms; trocas (e1m2, dm6, e1m5, dm3), mediana de 267 para 102 ms; memória de vídeo no dm3 de 2750 para 833 MB; fps na demo do benchmark, mediana de três, 3937 sem e 4039 com (dentro da variação).
