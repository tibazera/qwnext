# Módulo `client` (src/client)

Liga o estado do protocolo ao renderizador. É usado tanto na demo quanto no espectador ao vivo.

## `scene.h` / `scene.cpp`

- `Scene`: o mapa (`models[1]`), o slot acompanhado, o olho e os ângulos da câmera, e as entidades visíveis (`SceneEntity`: nome do modelo, frame, origem, ângulos). Submodelos BSP aparecem como `*N`.
- `playerCurrent(parser, slot)`: diz se o jogador está no lote mais novo de `svc_playerinfo` (`PlayerState::sequence`) e não é espectador (`*spectator 1`). Um jogador fora desse lote não é desenhado e não pode ser acompanhado.
- `playerPresent(parser, slot)`: há um jogador nesse slot, visível agora ou não. É por ele que o espectador escolhe quem seguir.
- `buildScene(parser, track, out)`:
  - segue `track` se ele estiver atual; senão, segue o primeiro jogador atual; sem nenhum, `tracked = -1` e quem chamou mantém a câmera livre (M2-D4);
  - o olho fica na origem + 22, com os ângulos do usercmd;
  - as entidades vêm do último quadro válido de packet entities, mais os outros jogadores atuais, com o corpo inclinado `-pitch/3`.

# Reprodução de demo (`src/demo/player.h`)

`DemoPlayer(path)` toca um QWD no tempo da demo:
- `advance(dt)` soma `dt` ao relógio, só quando não está pausado, e passa ao `SvcParser` todo registro com tempo até o relógio. Guarda um registro lido adiantado para saber o tempo dele.
- `dem_cmd` avança a sequência de saída e `dem_set` a redefine. Cada `dem_read` vai ao parser sem os 8 bytes do netchan.
- Um pacote connectionless com `svc_disconnect` (o EndOfDemo) marca o fim. O fim do arquivo também.
- `serverdataCount()` sobe a cada `svc_serverdata`, que é como quem chama percebe a troca de mapa.
- Um erro de arquivo ou de parse fica em `error()`, com o tempo e o motivo; depois disso, `advance` devolve `false`.

Testes (`testDemoPlayer`):
- um arquivo inexistente gera erro;
- com `QWNEXT_QWD=demo`, a demo toca até o fim em passos de 0,1 s, pausando uma vez (o relógio não anda pausado);
- depois, cópias truncadas em 3 bytes, um terço e metade precisam terminar ou dar erro com motivo.

Resultado com ASan:
- `m1.qwd`: 8 s, 1 mapa;
- `pub1b.qwd`: 599 s, 2 serverdata (e1m2 e depois dm3) e 4088 quadros com jogador acompanhado.

## Arte nova: `textures.{h,cpp}` e `Assets::art`

O mapa tem uma sexta arte, **6 competitiva** (`r_newart_world 6`, pasta `competitive/textures/MAPA/`): paredes calmas, feitas só para os dez mapas mais jogados, para o jogador aparecer mais. São montadas por medida em `tools/art/noble.py`, com os materiais do Undertow (pedra, mármore, ouro, mosaico), fiadas de 16 unidades que continuam de uma parede para a outra e nenhuma cópia do desenho do Quake; um mundo por mapa. O que ela não tem vem da remodelada, e a opção só aparece no menu com a pasta instalada. O jogador escolhe, por categoria, entre cinco artes: 0 a do Quake, 1 remodelada, 3 nQuake, 4 camQuake e 5 fiel; no menu e no museu chamam-se Classic, QWNext, nQuake, camQuake e Remaster. A Remaster (`faithful/textures/models` e `faithful/textures/bmodels`) é só pintura: os modelos e as caixas são os do próprio jogo do jogador, com a mesma forma, e a peça sem pintura fica como a Classic. Vale para armas e itens; no mapa e no corpo o 5 vira 1. O menu só a oferece quando a pasta existe (`setFaithful`). A do camQuake (`camquake/`) só tem modelos e o que falta nela vem do nQuake, sobre o qual foi feita; ela não é distribuída com o cliente, e o menu só a oferece quando `camquake/progs` existe. A 2, "New", ficou vazia e saiu do menu em 0.1.6: cfg, comando e `model_art` que a pedem recebem a remodelada. São quatro chaves, em Ajustes, Vídeo: `r_newart_world` (texturas do mapa), `r_newart_weapons` (armas na mão e no chão e seus projéteis), `r_newart_items` (caixas, armaduras, poderes e o resto) e `r_newart_players` (corpo, cabeça e pedaços). `r_newart 0|1|3|4|5` muda as quatro. A remodelada fica em `remaster/` e a nova em `new/`, com os mesmos nomes da tabela abaixo dentro de cada pasta; o que está fora das duas (os pacotes da comunidade) fica entre elas, e uma coleção incompleta é completada pela outra (`artFolders`). A predefinição `qwnext` liga todas e as outras desligam. Num arquivo de ajustes antigo, sem as chaves, vale o que a predefinição diz. O importador traduz `gl_no24bit 1` do ezQuake para `r_newart 0`. Com tudo desligado, as 16 imagens de `tests/render` saem idênticas às do commit anterior.

Os nomes são os do ezQuake, para os pacotes da comunidade funcionarem e a nossa arte também servir em outros clientes:

| O quê | Onde se procura, nesta ordem |
|---|---|
| Textura do mapa | `textures/MAPA/NOME`, `textures/NOME` (o `*` dos líquidos vira `#`) |
| Caixas (`maps/b_*.bsp`) | modelo `maps/b_NOME.md3` com `textures/models/b_NOME_0`; sem ele, o BSP com `textures/bmodels/NOME`, `textures/NOME` |
| Skin de modelo | só no `.md3`: a que ele pede e `progs/MODELO`; depois `textures/models/MODELO_SKIN`, `textures/MODELO_SKIN` e a pedida em `textures/models/` (as armas nas mãos usam as imagens das do chão) |
| Modelo | `progs/MODELO.md3`, depois o `.mdl` do pacote, depois o do Quake |

Cada nome vale como `.tga`, `.png` ou `.jpg`, com `NOME_luma` para o que brilha sozinho. `loadPicture` junta as duas numa imagem só: cor somada e, no alfa, a parte que vem da luma, que é o que o `world.frag` já usa para os texels fullbright. As imagens são lidas em até 8 threads.

- **Céu:** fica o do mapa, que o `r_sky3d` usa para tirar as cores das nuvens.
- **Jogo limpo**, como no ezQuake: os olhos do jogador invisível (`progs/eyes.mdl`) nunca trocam, e a mochila (`progs/backpack.mdl`) não aceita luma.
- **Jogador:** `progs/player.md3` vale se tiver os mesmos quadros do `.mdl` e a imagem `textures/models/player_0`. `player_0_shirt` e `player_0_pants` são cinzas e recebem as cores do time, no tom da linha da paleta (`Assets::bodySkin`, uma skin por par de cores). Com ele os `skins/*.pcx` não aparecem, porque dependem do desenho do modelo original; `r_newart_players 0` os traz de volta.
- **Partes que brilham:** `gl_lumatextures 0` tira os `_luma` das imagens e o brilho próprio dos modelos do Quake (cores 224 a 254), como no ezQuake: tudo fica com a luz do lugar. As cores que brilham nas paredes originais do mapa continuam. Vale na hora (o mapa é lido de novo) e fica em Mundo, "Glowing parts".
- **Luz nos modelos:** `gl_smoothmodels` diz como a luz cai em armas, itens e jogadores. 1 (padrão): vem de cima e de um lado, suave, da mesma direção que no ezQuake, 40% a mais ou a menos conforme a face (`DrawEntity::shaded`, `Renderer::setModelShade`). 0: a mesma, em facetas. 2 (só nosso): igual em todos os lados. Skins com brilho total, fogo e raio não mudam.
- **Detalhe das skins:** `gl_playermip` (0 a 8) corta a skin dos jogadores pela metade a cada número, contando do tamanho da original (296 pontos), com a média das cores (`shrink`). No ezQuake só vale para as skins `.pcx`; aqui vale também para as de 24 bits e o corpo refeito.
- **Skin de cada jogador:** `slotSkins_` guarda duas por jogador, uma para `player.mdl` (cadáver) e uma para `vwplayer.mdl` (quem segura a arma), porque os dois corpos aparecem no mesmo quadro. Com uma vaga só, as duas eram refeitas a cada quadro (68 fps em vez de 4000 com `r_newart_players 0`).
- **Armadura:** um modelo só; as três cores são `armor_0`, `armor_1` e `armor_2`.
- **Trocar no meio do jogo** recarrega o mapa atual com os outros arquivos.
- **Carregamento antecipado:** `loadMap` já sobe todos os modelos que o servidor anunciou. Antes cada um era lido na primeira vez que aparecia, no meio do jogo. Um que falta só é avisado se chegar a aparecer.
- **Sem parar a janela:** `beginMap` lê e descompacta os arquivos em outras threads e `step`, uma vez por quadro, entrega ao renderizador o que ficou pronto, até 3 ms por quadro; um modelo a caminho ainda não é desenhado. No `maphub_v2` com a arte nova, o pior quadro da entrada caiu de 1663 para 179 ms (o envio das texturas do mapa). Uma demo também não para a janela: o relógio dela fica parado, com "Loading the map..." na tela, até o mapa e os modelos chegarem (dm2 com a arte nova, primeiro quadro de 2121 para 536 ms, quase todo ele a criação da janela; abrir outra demo com o jogo aberto, 102 ms no pior quadro). Só o `--timedemo` espera a carga. `loadMap` faz tudo de uma vez.
- **Conexão:** `LiveSession::start(false)` resolve o nome e espera a resposta do servidor em outra thread, e `step` continua dali; um servidor mudo não congela mais a tela por 10 s.
- `ponytail:` imagens em PNG/JPG viram RGBA na placa: uma de 2048x2048 ocupa 22 MB com mipmaps. A arte em 4K vai precisar de texturas comprimidas (BC7).
- **`gl_max_size`** (como no ezQuake, 2048): imagem maior é reduzida à metade até caber, já na thread que a lê (`loadPicture`, `pictureLimit`). O dm3 com a arte nova gasta 2,5 GB de vídeo em 2048, 1,1 GB em 1024 e 0,7 GB em 512. `textureLimit` baixa o teto sozinho em placa pequena: 512 abaixo de 3 GB e 1024 abaixo de 5,5 GB; sem isso faltava memória e o cliente fechava com "image allocation failed". Trocar no meio do jogo recarrega o mapa.

Conferido no `qwnext-view --newart all|world,weapons,items,players` e ao vivo no dm3, com os pacotes QRP e `models.pk3` do ezQuake.

## Arsenal: skins de arma (`arsenal.{h,cpp}`)

Cada arma tem três fontes: a do Quake, a nossa e as skins. `weapon_skin ARMA ID` escolhe. Em Ajustes > Arsenal, a primeira linha troca o visual de todas (`r_newart_weapons`) e cada arma mostra as opções lado a lado; a trancada traz os frags feitos e os que faltam ("0/100"); `quake` é a original e `qwnext` a nossa. Com `r_newart_weapons 0` vale tudo do Quake.

Uma skin é uma pasta `arsenal/ARMA/ID` na pasta do jogo ou num `.pk3`, com ARMA `axe`, `sg`, `ssg`, `ng`, `sng`, `gl`, `rl` ou `lg`:

| Arquivo | Conteúdo |
|---|---|
| `skin.txt` | `name Nome na tela`, `author Quem fez`, `frags 100` (quantos frags com a arma a liberam; sem a linha, livre) |
| `v_rock2.md3` ou `.mdl` | modelo com o nome do original: na mão (`v_`), no chão (`g_`) e o projétil (`missile`, `grenade`, `spike`, `s_spike`) |
| `v_rock2_0.png`, `v_rock2_0_luma.png` | a pintura e o que brilha. Só a imagem, sem modelo: veste o nosso modelo |

O que faltar na pasta vem da nossa arte. `fitModel` encaixa o modelo: escala e centro do original, para nada tampar a tela nem deixar um projétil mais visível. O que já cabe na caixa do original fica como está: as armas do Quake continuam atrás do olho, e medir por elas esticava as skins. Um modelo de um quadro só anda com o recuo do original; com outro número de quadros é recusado, com aviso no terminal.

**Conquista:** `readObituary` lê a mensagem de morte (ver "Lista de frags") e `arsenal.txt`, ao lado do `qwnext.cfg` (em `qwnext/configs/`), guarda os frags por arma. A skin liberada no meio da partida só veste depois dela, porque a troca recarrega o mapa. `ponytail:` o arquivo é local e qualquer um edita; conquista de verdade precisa de um servidor que conte. Só o próprio jogador vê as skins que usa.

**Nível do jogador e corpos:** os frags de todas as armas somados dão o nível (`levelFrags`, `playerLevel`: 50 frags para o 2, 150 para o 3, 500 para o 5, 1400 para o 8). Um corpo de `progs/players` pode ter ao lado um `NOME.txt` no formato do `skin.txt`, com `level N`: até lá aparece com cadeado no menu e no museu, e o jogo usa o boneco comum. Sem o arquivo, o corpo é livre. O plano das conquistas está em `docs/estudos/conquistas.md`.

## O que aparece no mundo e na mira (variáveis do ezQuake)

São variáveis de script (`scriptDefaults`): valem no console, no `importcfg` e no arquivo, com os nomes do ezQuake. O padrão é o visual completo.

| Variável | Valores |
|---|---|
| `cl_deadbodyfilter` | 1 esconde corpos já parados (último quadro de cada morte), 2 e 3 todos |
| `cl_gibfilter`, `cl_backpackfilter` | 1 esconde pedaços de corpos, mochilas |
| `cl_hidenails`, `cl_hiderockets` | 1 esconde pregos, foguetes (o rastro e a luz ficam, como no ezQuake) |
| `gl_custom_rocket_color`, `_grenade_`, `_spike_`, `_lg_` | Cor lisa "R G B" do que voa; vazia, o padrão, é a do modelo. `_fullbright` 1 brilha sem depender da luz do mapa; com 0 vale a luz do lugar. ponytail: com 0 o ezQuake multiplica a pele pela cor, aqui a cor é lisa; `gl_custom_rlpack_color` e `_lgpack_color` (só em demo) não existem |
| `cl_muzzleflash`, `r_powerupglow` | 0 sem luz, 1 todos, 2 menos a do jogador da câmera |
| `r_rocketlight`, `r_explosionlight` | 0 a 1, tamanho da luz |
| `r_rockettrail`, `r_grenadetrail` | Os números do ezQuake (`trailOf`): 0 nenhum, 1 o próprio, 2 o do outro, 3 fino, 4 pouco sangue, 5 sangue, 6 e 7 traçante verde e laranja, 8 plasma azul, 9 lava, 10 radioativo verde, 11 espiral, 12 fumaça. 3 e 8 a 12 têm desenho próprio só nos efeitos do QWNext; nos quadradinhos do Quake saem como o do foguete. Com 8 e 10 no foguete, a luz dele também fica azul ou verde. O `qwnext-view` mostra cada um com `--trail N` e `--explosion N` |
| `gl_outline` | Contornos: 1 modelos, 2 arestas do mapa, 3 ambos. `gl_outline_scale_model` (0 a 1) e `gl_outline_scale_world` (0 a 3, só nosso) dão a largura; `gl_outline_color_model`, `_world`, `_team`, `_enemy` a cor em R G B. O ruleset qcon desliga em jogo. Com `gl_outline_use_player_color 1` cada jogador, e a arma na mão dele, ganha a linha na cor da própria camisa (a que está na tela, já com as cores forçadas) |
| `cl_onload` | O que aparece ao abrir sem servidor nem demo: `menu` (Home), `browser` (Servers), `demos` (só nosso) ou `console` |
| `r_explosiontype` | Tipo da explosão, com os números do ezQuake: 0 completa, 1 só a bola de fogo, 2 teleporte, 3 pequena, 4 sangue, 5 tiros, 6 bolha, 7 grande, 8 verde (com luz verde), 9 só as faíscas, 10 nada. Nos quadradinhos do Quake, 7 e 8 saem como 0 |
| `teamforceskins`, `enemyforceskins` | Uma skin por jogador: 1 pelo nome, 2 pelo userid, 3 `t1`, `t2`... ou `e1`, `e2`... `teamskin` e `enemyskin` passam por cima |
| `sys_disablewinkeys` | 1 (padrão): as teclas Windows não fazem nada enquanto o jogo segura o mouse; no menu, no console e sem foco funcionam. Um gancho em thread própria (`app/win_keys.cpp`) para não atrasar o teclado |
| `sys_highpriority` | Prioridade no Windows: 1 alta, 0 normal (padrão), -1 abaixo do normal |
| `cl_autoshownick` | 1 ou 2: com um aliado na mira (fora da partida, qualquer jogador), pede ao servidor o `shownick`, no máximo duas vezes por segundo; 0 (padrão) desliga. Só onde o servidor tem o comando |
| `sys_inactivesleep` | 1 (padrão): sem foco o jogo cai para até 50 quadros por segundo, minimizado para 20 |
| `s_ambientlevel` (0), `s_ambientfade` (100) | o vento e a água do lugar onde a câmera está, na altura que o mapa guarda para ele (`Collision::ambient`, `Mixer::setAmbient`); o segundo é a pressa da mudança. No ezQuake o padrão é 0,3; aqui vem desligado, como em quase todas as configs reais. Mapa compilado sem essa informação fica mudo |
| `r_telesplash`, `r_drawflame`, `cl_staticsounds` | 0 tira o efeito do teleporte, as chamas do mapa, os sons do ambiente |
| `r_viewmodelsize` | 0 a 1: a arma na mão vai de metade a todo o comprimento, só no eixo do cano |
| `r_viewmodeloffset` | `"direita baixo frente"`, em unidades |
| `crosshairimage` | figura de `crosshairs/`, no lugar da mira desenhada; `crosshairsize 1` mostra pixel por pixel |
| `crosshairvec` | 1: mira desenhada por números, como no unezQuake, nítida em qualquer tamanho; vale mais que `crosshair` e `crosshairimage`. `crosshairvec_up/_down/_left/_right`, `_gap`, `_thickness`, `_dot`, `_ring`, `_innerring` e `_outline` são frações de meia mira; `_rotate` e `_segmentrotate`, graus; `_segments` corta os anéis, com `_segmentgap` de vão; `_outline_color` é `R G B A`. O tamanho é 8 x 2^`crosshairscale` x `crosshairsize`, vezes largura/320 (sem isso com `crosshairscalemethod 1`). `src/client/crosshair.cpp` |
| `crosshairalpha`, `cl_crossx`, `cl_crossy` | transparência e deslocamento em pixels, só da figura |
| `crosshaircolor` | 0 a 5, ou `R G B` |

O `fpd` do servidor é respeitado em jogo, como no ezQuake: 256 proíbe forçar skins, 512 proíbe forçar cores. Demos e espectadores ficam livres (`allowedLooks`).

`filterScene` (`scene.cpp`) tira as entidades depois do módulo CSQC, então vale também para o que ele desenha. As luzes são decididas em `buildScene` e `Assets::lights`. No `importcfg`, `crosshairsize` é dobrado (a nossa escala anda em metades) e qualquer `crosshair` acima de 0 vira a cruz: os outros números são desenhos próprios do ezQuake. ponytail: `crosshairvec*` e `crosshairscale` ainda não existem.

**Troca de visual (`Assets::wear`):** o modelo antigo continua sendo desenhado até o novo ser lido; antes a mão ficava vazia por até 33 quadros.

## Itens simples (`gl_simpleitems`)

`gl_simpleitems 1` troca cada item por uma imagem virada para a câmera, como no ezQuake; `gl_simpleitems_size` (1 a 16) é metade do lado. `loadSimple` procura as nossas imagens em `textures/qwnext` (`sign_NOME_SKIN`, os símbolos, e `simple_NOME_SKIN`, as miniaturas) e as do jogador em `textures/models`, `textures/bmodels` ou `textures`; `r_newart_items` e `r_newart_weapons` dizem quais vêm primeiro. Item sem imagem continua modelo. Jogador e olhos do invisível nunca viram imagem, e a mochila segue o ruleset. `gl_simpleitems_ours` escolhe: 1 símbolos (padrão), 2 miniaturas, 0 as do jogador mesmo com a arte nova ligada.

`leaveOutAround` tira da cena o item em que a câmera está dentro (26 unidades), porque de dentro só se vê o avesso do modelo; vale também para os corpos com que o KTX marca os pontos de nascimento.

`Assets::simple` monta o quadrado como um sprite do Quake; nas caixas (`maps/b_*.bsp`) o centro vem do próprio BSP. `gl_simpleitems_orientation` tem as quatro posições do ezQuake (2 é a padrão). A figura fica apoiada na origem do item e, com `cl_model_bobbing`, sobe e desce também nas caixas, como no ezQuake. `gl_simpleitems_ours 3` (padrão) usa as figuras do nQuake, as mesmas do ezQuake; sem elas, as das pastas do jogador e por último os nossos símbolos. No menu é uma linha só: "Items on the map".

## Rulesets

`ruleset NOME`, só fora de um servidor, com os nomes e as restrições do ezQuake (`src/rulesets.c`) que existem aqui. Valem enquanto se joga; espectador e demo ficam livres.

| Ruleset | O que muda aqui |
|---|---|
| `smackdown`, `smackdrive` | partículas do Quake no lugar dos nossos efeitos (nem desligadas), mochila original |
| `qcon` | o mesmo, e o modelo original do jogador |
| `thunderdome` | nada visual: no ezQuake limita scripts e gatilhos, que não temos |
| `mtfl` | sem `r_drawflat` |

- Nenhum ruleset proíbe modelos de arma. O `f_modified` do ezQuake confere `g_*`, `missile`, `grenade` e os pregos, e quem os troca aparece com a marca `m`; os `v_*`, na mão, nem são conferidos.
- `r_fullbright` só funciona em demo, como espectador ou com `*cheats` no serverinfo, em qualquer ruleset.
- As respostas `f_*` (`fchecks.{h,cpp}`) saem coloridas e sempre dizem a versão, "QWNext 0.1.3 Experimental": `f_version` (data da compilação e sistema), `f_system` (processador, memória e placa; `allow_f_system 0` desliga), `f_modified` (o que não está no visual do Quake, pelos ajustes; os arquivos não são conferidos, e a resposta diz isso), `f_ruleset` ("not certified") e `f_server`. Só em jogo, no chat aberto, uma vez a cada 20 s por pergunta. O cliente não anuncia `*rsn`: um ruleset certificado depende de combinar antes com as ligas (D2).

## Lightstyles animados

- O `SvcParser` guarda os padrões de `svc_lightstyle` em `lightstyles[64]`. Índices acima de 63 são lidos e descartados.
- `Assets::animateLights(padrões, t)` calcula a escala de cada estilo com `lightstyleScale`, a 10 passos por segundo como no Quake.
- O lightmap só é recomposto e reenviado (`updateLightmap`) quando alguma escala muda. Para isso, `Assets` guarda o `BspWorld` e o atlas do mapa carregado.
- O cliente chama `animateLights` a cada quadro, com o tempo da demo ou o relógio de parede no modo ao vivo. O `qwnext-view` aplica os padrões do instante pedido.
- Teste: `testLightstyle` (parse). A composição já era coberta por `testBspWorld`.
- Pendente: confirmar visualmente com uma captura de uma face com luz piscando.

## `settings.{h,cpp}`: ajustes do cliente (aba Ajustes)
- **Arquivo:** `<basedir>/qwnext/configs/qwnext.cfg`, linhas `chave valor`. Na primeira vez, o `qwnext.cfg` e o `arsenal.txt` antigos, soltos na pasta do Quake, são copiados para lá; os antigos ficam como estavam.
- **Setores:** o arquivo sai dividido em partes com título (`// ======== Video ========`): jogador, predição, time, mouse, vídeo, mapa e modelos, cores, efeitos, HUD, mira, som, interface, conversa, partidas, servidores favoritos, variáveis próprias, aliases e teclas. `Settings::cfgParts` dá a ordem e `cfgPart` diz a parte de cada linha pelo nome. A leitura ignora os títulos, então um arquivo sem setores também serve.
- **Formato:** É o nosso formato; a importação de cfg do ezQuake fica para o fim (`docs/decisoes-pendentes.md`).
- **Chaves:** `name` (nome do jogador enviado ao servidor; só ASCII imprimível, sem `"`, `\`, `$`, `;` e `#`, que o MVDSV descarta, até 15 caracteres; vazio ou só espaços envia `qwnext` (`sendName`)), `fullscreen` (0/1), `hud` (0/1), `vsync` (0/1), `fov` (60 a 140, inteiro; fora disso ou malformado é ignorado e fica 90), `renderscale` (25 a 200, porcentagem da janela em que a cena 3D é desenhada), `noskins` (0/1), `teamskin` e `enemyskin` (nome seguro ou vazio), `teamcolor` e `enemycolor` (`off`, `N` para as duas ou `TOPO BAIXO`, cada um 0 a 13). Chave desconhecida ou valor inválido é ignorado.
- **Gravação:** a cada mudança, num arquivo temporário irmão com sufixo aleatório (dois clientes na mesma pasta não dividem o temporário), com escrita e fechamento conferidos, seguido de rename; o temporário é apagado se algo falhar, e a falha do rename continua sendo falha. ponytail: o temporário tem sufixo aleatório de 64 bits mas não é criado em modo exclusivo; colisão exigiria o mesmo sufixo no mesmo instante. Falha ao salvar aparece na linha de status. `--config FILE` troca o arquivo.
- **Teste:** `testSettings` (limpeza do nome, `\r\n`, valores inválidos, ida e volta).

## `console.{h,cpp}`: console do cliente
- **Abrir:** a tecla à esquerda do 1 (scancode `SDL_SCANCODE_GRAVE`, qualquer layout). O caractere que ela imprime é descartado; em layouts com tecla morta o descarte acaba na próxima tecla. Esc também fecha.
- **Estado:** até 200 linhas (`kMaxLines`), linha de entrada, histórico de 64 comandos (setas para cima e para baixo). Tab completa a primeira palavra (`complete`): estende até o maior prefixo comum entre os comandos que casam, põe espaço depois de um único resultado e, sem nada a estender, lista os candidatos. A lista de nomes fica junto da tabela de comandos em `client.cpp`. `submit()` ecoa `] linha` e devolve as palavras; `split` respeita aspas.
- **Comandos** (tabela fixa em `client.cpp`, `runCommand`): `help`, `connect HOST:PORTA`, `playdemo ARQUIVO.qwd`, `disconnect`, `name NOME` (salva em `qwnext.cfg`, vale na próxima conexão), `fullscreen`, `hud` e `vsync` (sem argumento alternam, `0`/`1` definem), apelidos do ezQuake `vid_vsync`, `vid_fullscreen` e `vid_framebuffer_scale` (fator, vira porcentagem; tabela em `docs/estudos/nomes-comandos.md`), `fov [60-140]`, `renderscale [25-100]`, `teamcolor`/`enemycolor [off|T B]`, `teamskin`/`enemyskin [off|NOME]`, `noskins [0|1]`, `servers` (abre a aba), `clear`, `quit`. Comando desconhecido avisa. ponytail: tabela fixa; vira registro de comandos e cvars quando o estudo de nomes de comandos for feito (`docs/decisoes-pendentes.md`).
- **Mensagens:** toda mudança da linha de status do menu também cai no console.
- **Tela:** `ui/rml/console.rml`, data model `console` (`lines` com as últimas 40, `input`), sempre por cima do menu (`PullToFront`).
- **Cores do mapa:** `r_watercolor`, `r_underwatercolor`, `r_slimecolor`, `r_lavacolor`, `r_telecolor` e `r_skycolor` recebem `R G B` (0 a 255) ou `off`; `v_contentblend 0-1` é a força do tom dentro dos líquidos (padrão 0,5). Ficam em Ajustes, "Cores do mapa". O `importcfg` ignora essas variáveis de propósito: todo cfg do ezQuake as traz.
- **Importar cfg do ezQuake:** `importcfg ARQUIVO` lê até 4 MiB e mostra o relatório: o que viraria comando do QWNext, os valores convertidos, quantos `bind` chamam comandos que só o servidor pode conhecer, quantos `exec` não foram lidos, quantos aliases entram e as variáveis ignoradas (as 12 primeiras pelo nome). Nada muda sem `importcfg ARQUIVO apply`, que roda as linhas traduzidas pelo próprio console (e por isso salva em `qwnext.cfg`). A tradução fica em `client/cfgimport.{h,cpp}` (`importEzCfg`, sem SDL): `name`, `fov` (limitado a 60..140), `vid_vsync`, `vid_fullscreen`, `vid_framebuffer_scale`, `noskins` (o 2 vira 0), `gl_turbalpha` (vira `r_wateralpha`, entre 0,1 e 1), `teamskin`/`enemyskin` (nome inválido vira `off`) e as quatro cvars `team/enemy top/bottomcolor`, juntadas em `teamcolor`/`enemycolor` (metade -1 copia a outra, as duas -1 viram `off`). `;` e `//` fora de aspas separam comandos e começam comentário; o nome da variável não diferencia maiúsculas. Também entram todos os `bind`, `alias`, `set` e `setinfo`, `w_switch`/`b_switch` e as cvars dos scripts (`cl_weapon*`, `tp_name_*`, `tp_need_*`, `loc_name_*`, `cl_fakename`) e as variáveis de HUD que o QWNext tem (`hud_*`, `vid_conscale`; ficam de fora elementos como `hud_netgraph`, `hud_teamstackbar` e `hud_teamholdbar`; `scr_newhud 1` vira `hud_style ezquake`). A lista de companheiros sai do conjunto: com `scr_newhud` e `hud_teaminfo_show` ligados, vale o elemento (`hud_team 3`), mesmo com `scr_teaminfo 0`; só com `scr_teaminfo 1`, o elemento entra no lugar da lista clássica, com as opções dela, ou a nossa lista (`hud_team` 1 ou 2) se o HUD de elementos estiver desligado. `gl_textureless 1` vira `r_drawflat 1` sem cores próprias. As cores `r_watercolor`, `r_slimecolor`, `r_lavacolor` e `r_telecolor` só entram se o arquivo tiver `r_fastturb 1`, e `r_skycolor`, se tiver `r_fastsky 1`: sem isso o ezQuake não as usa. `con_notifylines` vira `_con_notifylines`, e `cl_chasecam`, `cl_nopred_weapon` e as `cl_predict_*` de arma entram com o mesmo valor. Desde 26/12/2026 também `topcolor`/`bottomcolor` (viram `color`), `default_fov` (só se o arquivo não tiver `fov`), `show_fps`, `show_speed`, `cl_fakeshaft` (2 vira 1), `cl_r2g`, `cl_safeswitch`, `gl_contrast` (vira `v_contrast`), `gl_colorlights`, `ruleset`, `viewsize`, `mtu` e `gender`: estavam entre as mais alteradas em 64 configs reais. Testado com um `config.cfg` real do ezQuake: 576 aliases e 58 binds, usados ao vivo no KTX.
- **Links `qw://` (`linkCommand`):** `qwurl qw://HOST:PORTA[/join, /observe ou /qtv]`, ou o link como argumento do programa. Como quem escreveu a página escolhe o texto, só passa um endereço de letras, números e `.:-_@`; qualquer outra coisa é recusada. `register_qwurl_protocol` (também em Ajustes, Interface) faz os links do navegador abrirem o QWNext, em `HKCU\Software\Classes\qw`; só quando o jogador pede, pois troca o programa que os abria.
- **Vídeo e servidores:** `vid_gfxinfo` (placa, imagem, monitor), `vid_modelist`, `vid_displaylist`, `sb_refresh`, `addserver HOST` (vai para os favoritos).
- **Argumentos dos comandos do servidor:** o KTX só escreve `cmd 317 %0` para o ezQuake; para os outros clientes o alias vem como `cmd 317`. O que se digita depois do nome segue junto assim mesmo (`botcmd disable`, `timelimit 10`). Nos aliases `%0` e `%*` são todos os argumentos, como no ezQuake.
- **Speed jump (`src/client/race.h`):** `speedjump MAPA [NÚMERO]` abre o mapa neste computador, liga o modo corrida do KTX, escolhe o percurso e entra na fila; sem número certo, lista os percursos de `server/qwnext-ktx/race/routes/MAPA.route`. Quem cronometra é o servidor (`//ktx race start` e `end`), então vale também num servidor de corrida pela internet. O cliente guarda, a cada 8 ms e a cada tecla, a posição prevista, a velocidade, a mira e as teclas, e grava em `qwnext/races/MAPA/DATA.run` (texto); `race_save 0` desliga. Quem cai, desiste ou sai também fica guardado, com tempo 0 ("not finished"), sem valer como recorde: o KTX não avisa quando uma corrida falha, então ela acaba quando o jogador volta à largada, quando a seguinte começa ou quando ele sai do jogo. Ficam as cinco últimas dessas por percurso. Ao acabar, um aviso diz o tempo, e Esc, nos 30 s seguintes, abre a página Speed Jump naquele percurso, com "Watch the last run".

**A linha verde (`race_guide 1`, Settings, Interface).** Durante a corrida e na largada, o chão mostra o caminho da melhor corrida terminada daquele percurso: os próximos 2,2 s ou 600 unidades, o que for mais, uma seta em cada pulo, a velocidade que ela tinha ali e a tecla com que virou logo depois (A ou D). `RaceGuide` (`race.cpp`) guarda os pontos, já postos no chão, e acha onde o jogador está; onde não há chão por perto a linha para, e é o vão a pular. `drawRaceGuide` (`race_view.cpp`) projeta tudo no overlay; o que está atrás de parede não aparece, e isso é visto 60 vezes por segundo, não a cada quadro. A corrida é lida fora do quadro. Para seguir outra pessoa, basta o arquivo `.run` dela em `qwnext/races/MAPA`: vale o melhor tempo, de quem for. O percurso é o que começa e termina mais perto. No fim o console mostra o tempo, a diferença para o recorde e a velocidade em cada pulo. `races [MAPA]` lista os tempos. Um pulo é um salto de mais de 150 na velocidade vertical com a tecla apertada: com ela segurada, "no chão" nunca aparece entre dois quadros.
- **Ver uma corrida de novo (`src/ui/race_view.h`):** `race_watch MAPA [LUGAR OU DATA]`, ou um clique num tempo da página Speed Jump. A tela se divide em quatro: a vista de quem correu com a velocidade em cada pulo; a vista de cima, com o chão perto do caminho, laranja com A e azul com D, anel em cada pulo, seta do movimento e do empurrão das teclas; as teclas com a linha do tempo; e o rastro do mouse numa grade de 15 graus. O recorde do mesmo percurso (ou o segundo tempo, se a corrida é o recorde) aparece em verde, com um ponto onde estava no mesmo instante. Espaço pausa, setas andam 0,25 s ou de pulo em pulo, 1/2/3 são 1x, 0,5x e 0,25x, R recomeça, Esc sai e volta para a fila. As outras três partes do renderer olham para o vazio: o overlay as cobre.
- **Percurso montado na hora (`ownRoute`):** quem marca largada e chegada próprias tem um recorde por percurso: "dm3", "dm3 (2)"... São o mesmo quando largada e chegada ficam a menos de 160 unidades das de uma corrida guardada; durante a corrida só a largada é conhecida.
- **Janela pequena (até 1400dp de largura):** Servidores e Transmissão estreitam as colunas e o painel lateral para o nome do servidor caber (`ui/rcss/servers.rcss`, no fim).
- **Motivo da queda no idioma do menu:** `translatedParts` traduz cada parte da mensagem (`connection closed`, `server requires a password`) e deixa como está o que não conhece. Endereços e números ficam.
- **Servidor mudo (`scr_netwarning`, padrão 1):** depois de 1,5 s sem nenhum pacote, um aviso em cima da tela, em qualquer estilo de HUD, diz há quanto tempo e em quantos segundos o jogo desiste (`cl_timeout`). No ezQuake é só o ícone de rede.
- **Velocidades ao vivo (`race_speeds`, padrão 1):** durante a corrida, a mesma lista à direita da tela, contra o recorde do percurso; fica mais 6 s depois do fim.
- **Página Speed Jump (`ui/rml/jump.rml`, `menu_jump`):** primeiro os percursos com tempo, depois os mapas feitos para isso, os de partida e os que faltam neste computador. Percursos de mesmo nome num mapa (os nove de `e1m2`) levam a descrição junto, para os tempos não se misturarem.
- **Edição da linha:** setas para os lados, Home, End, Delete, Ctrl+V (ou Shift+Insert) cola, Ctrl+C copia a linha, Ctrl+U a limpa. PageUp e PageDown rolam o texto. O que se cola é uma linha só: o que vem depois de uma quebra de linha fica de fora, para um texto colado nunca executar comandos sozinho. Limite de 1024 bytes; de uma linha longa aparece o fim, até o cursor.
- **Tab** completa a primeira palavra com comandos, variáveis e aliases; depois de `map`, mapas; de `cfg_load`, configs; de `set`, `toggle` e `describe`, variáveis; de `unalias`, aliases.
- **Histórico entre partidas (`cl_savehistory 1`):** os últimos 64 comandos ficam em `console_history.txt`, ao lado da cfg. Linhas que contêm `pass` ou `auth` não são gravadas. Com 0 o arquivo é apagado ao sair. **Alt+Enter** alterna tela cheia; `sys_disable_alt_enter 1` desliga. Os dois estão no menu Interface.
- **Testes:** `testConsole` (split, limite de linhas, histórico, Tab), `testCfgImport` e `--selftest-page console FILE.ppm`, que roda `name console test`, `help` e `bogus` num diretório de config próprio e exige o nome salvo e as duas respostas.


## Cores dos jogadores

**Tabela (`colors.h`):** 0 a 13 são as linhas da paleta do Quake, 14 a 16 as do ezQuake (laranja, vermelho vivo, preto) e **17 a 34 as que o autor criou no unezQuake**, com os mesmos números e valores RGB: Lime, Neon Green, Spring Green, Cyan, Sky Blue, Azure, Violet, Magenta, Hot Pink, Coral, Crimson, Gold, Teal, Mint, Light Violet, Navy, Pure White e Silver. Valem em `color`, `teamcolor`, `enemycolor`, no placar, no HUD, no radar e na importação da cfg; `r_teamskincolor` e `r_enemyskincolor` mostram as novas no menu. Um valor acima de 34 vira 13.

- **Duas cores num `int`:** `colorPair(topo, baixo)`, `topOf`, `bottomOf`.
- **Na skin de 8 bits:** `playerPalette` troca as linhas 1 e 6 da paleta com que a skin é enviada, em vez de trocar os índices; assim cabe qualquer RGB. `colorShade` dá os 16 tons de uma cor. O corpo remodelado usa os mesmos tons nas camadas `_shirt` e `_pants`.
- **Os outros:** as cores vão no userinfo. No unezQuake com essas cores aparecem iguais; os demais clientes limitam ao que conhecem.
- **Conferir:** `qwnext-view --color N --model progs/player.mdl X Y Z YAW FRAME`.
Só corpos de `progs/player.mdl` são coloridos (um modelo trocado por `PF_MODEL` mantém a própria skin, como no GLQW). Jogadores do `playerinfo` usam o próprio slot; um corpo deixado como entidade de pacote aponta o jogador pelo `colormap` 1..32. `playerColors(userinfo)` dá `topcolor << 4 | bottomcolor`, cada um saturado em 0..13 (prefixo decimal como `atoi`, sem estouro); a chave só casa em posição de chave (número par de barras antes). `translateSkin` move as linhas de camisa (16..31) e calça (96..111) da paleta; linhas a partir da 8 correm ao contrário. `svc_setinfo` atualiza o userinfo do slot por `setInfoKey` (valor vazio remove a chave; chave ou valor com barra ou aspas, ou acima de 63 bytes, e resultado acima de 196 bytes são recusados como no `Info_SetValueForKey`), então trocas de cor chegam na hora. Os dois caminhos de entidade de pacote (QW e FTE replacement deltas) aplicam o mesmo `bodyColors`.

Raios (shaft, QW `CL_ParseBeam`/`CL_UpdateBeams`): o parser guarda `TE_LIGHTNING1/2/3` em `SvcParser::beams` (32, como `MAX_BEAMS`), um por entidade, valendo até `now + 0.2`. `SvcParser::now` é o relógio de quem chama: o tempo do próprio registro na demo (um `advance` longo entrega vários registros de uma vez) ou os segundos da sessão ao vivo. `buildScene` transforma cada raio ativo em segmentos de 30 unidades de `progs/bolt.mdl`, `bolt2.mdl` ou `bolt3.mdl`, com pitch e yaw da direção. O raio do jogador seguido sai da posição dele. A rolagem de cada segmento é fixa (o QW sorteia a cada quadro) para as capturas serem reproduzíveis. Conferido no `pub1b` (dm3, 260 s). `qwnext-view --pos` com `--demo` agora vale mais que o jogador seguido.

Partículas (`client/particles.{h,cpp}`, Quake `r_part.c`): o parser guarda os temp entities de partícula (`TE_SPIKE`, `SUPERSPIKE`, `GUNSHOT`, `EXPLOSION`, `TAREXPLOSION`, `WIZSPIKE`, `KNIGHTSPIKE`, `LAVASPLASH`, `TELEPORT`, `BLOOD`, `LIGHTNINGBLOOD`) numa fila dos 256 mais novos, numerada por `tempEventCount`. `Particles::feed` cria os que ainda não viu e roda tudo até `SvcParser::now`, com a mesma física e as mesmas rampas de cor do Quake (até 4096 partículas, sorteio próprio para ser reproduzível). Um relógio que volta (outra demo ou sessão) limpa tudo; o cliente também zera ao abrir uma origem. O `qwnext-view` avança a demo em passos de 0,02 s para as partículas andarem junto. Conferido no `pub1b` (explosão em 3,61 s). Explosões (QW `CL_AllocExplosion`/`CL_UpdateExplosions`): além das partículas, `TE_EXPLOSION` ocupa um dos 16 lugares de `SvcParser::explosions` (o mais antigo sai), e `buildScene` emite `progs/s_explod.spr` com quadro `10 × idade`; o `Assets` carrega o sprite (um modelo por quadro) e pula quadros além do último. Sprites como entidades (`.spr` no modelo) passam pelo mesmo caminho.

Efeitos próprios (`client/effects.{h,cpp}`, `r_particles 2`): `Effects` tem a mesma entrada de `Particles` (`feed`, `trail`, `reset`), mas só emite `FxParticle` (`render/fx.h`); o cliente entrega o resultado de `take` a `Renderer::addFx` a cada quadro, e a GPU move tudo. Explosão, tiro, prego, sangue, teleporte, lava, rastros e o ponto de impacto do raio têm receitas próprias em `effect`, `trail` e `feed`. Nos impactos, `surfaceNormal` consulta o conteúdo do mapa em 14 pontos em volta para achar o lado de fora da parede e jogar as faíscas para lá. O sprite `s_explod.spr` não é desenhado neste modo. O relógio (`clock`) conta desde o primeiro evento, para caber em `float`; o cliente o avança a cada quadro mesmo entre pacotes. ponytail: em sessões de muitas horas a precisão cai para milissegundos. Eventos com mais de 2 s (pulo na demo) são ignorados. Um `qwnext.cfg` anterior ao `r_bloom` com a predefinição `qwnext` passa sozinho para os efeitos novos; as outras predefinições ficam como estavam.

Luzes (`Scene::lights`, `Assets::lights`): `buildScene` acende `EF_BRIGHTLIGHT` (400), `EF_DIMLIGHT`, `EF_BLUE` e `EF_RED` (200) em entidades e jogadores, o clarão de `svc_muzzleflash` (200, 0,1 s, 18 unidades à frente e 16 acima do jogador) e a explosão (raio 350 caindo 300 por segundo até 0,5 s). O `Assets::lights` soma 200 em cada modelo com `EF_ROCKET`. Sem o `rand() & 31` do QW, para as capturas serem reproduzíveis.

Entidades estáticas: `buildScene` acrescenta `SvcParser::statics` com `number = kRdMaxEdicts + n`, sem passar pelo `Motion`, porque não se movem. `flameKind` diz se uma delas é um fogo do mapa: tocha de parede (`progs/flame.mdl`), chama (`progs/flame2.mdl`) ou chama grande (quadro 1 do mesmo modelo). Cada estática com quadros em grupo anima com uma fase própria, para as tochas não baterem juntas (o `syncbase` do Quake).

Número da skin (`SceneEntity::skinnum`): vale para entidades de pacote, RD, estáticas e jogadores. `Assets` guarda as skins 1 em diante de cada modelo (`moreSkins_`, com `Renderer::createSkin`); um número além da última usa a primeira, como no Quake. Sem isso, a armadura amarela e a vermelha (`progs/armor.mdl`, skins 1 e 2) apareciam verdes.

Fogo dos mapas (`Effects::flames`, só com `r_particles 2`): cada tocha ou chama a até 1600 unidades do olho emite uma `Flame` a cada 1/8 s, que dura exatamente 1/8 s; o desenho depende só do relógio, então as emendas não aparecem. Junto saem um halo fraco, brasas e um pouco de fumaça. Uma tocha que entra no alcance já aparece acesa, com 1 s de passado. Com `Assets::ownFire`, o fogo do modelo não é desenhado: `flame2.mdl` some inteiro e do `flame.mdl` fica só o cabo (`dropFullbright`). Não há luz dinâmica nova, porque os mapas já têm a luz da tocha, com o tremor, no lightmap.

Rastros (`Particles::trail`, `R_RocketTrail`): o cliente passa cada entidade de pacote (`SceneEntity::number`) cujo modelo tem flag de rastro (`MdlModel::flags`, lidos do cabeçalho MDL; `Assets::modelFlags`) e o rastro vai da última posição até a atual, uma partícula a cada 3 unidades (foguete, fumaça de granada, sangue de gib e de zumbi, traçadores e voor). Um salto de 200 unidades ou mais começa um rastro novo. O `qwnext-view` não desenha rastros (avança a demo sem carregar modelos). Itens com `EF_ROTATE` giram 100 graus por segundo em `Assets::resolve`. Cores dos jogadores conferidas na tela numa captura do `pub1b` em 5,4 s.

Aparência forçada (como `teamcolor`/`enemycolor`, `teamskin`/`enemyskin` e `noskins` do ezQuake): `forceLooks` roda depois de `buildScene`. `noskins 1` tira a skin por nome de todos; `teamskin`/`enemyskin` (nomes seguros, `off` desliga) entram por cima. A referência é o jogador seguido; sem ninguém seguido, o próprio `playernum` quando não é espectador. Corpo do mesmo time (chave `team` igual e não vazia, ou o próprio slot de referência) recebe `teamcolor`, os outros `enemycolor`; `off` mantém as cores do jogador. ponytail: não olha `teamplay` do servidor; em FFA sem `team` todos viram inimigos, que é o uso normal. Botões em Ajustes ficam para a tela de opções completa.

`r_teamskincolor` e `r_enemyskincolor` (`"R G B"`, vazio desliga) pintam o corpo inteiro de uma cor; `r_skincolormode` diz como: 0 só a cor, 5 sobre a skin, 4 somada, 2 invertida, 1 e 3 deixam a skin. `r_skincolormodedead` vale para os mortos (-1, o mesmo modo). O servidor que proíbe skins ou cores (`fpd` 256 ou 512) e o Team Fortress desligam. `Assets::tintedSkin`; no modo 0 a skin é um pixel, e por isso serve a qualquer corpo.

Com quad ou pentagrama, `teamquadskin`, `teampentskin` e `teambothskin` (e os `enemy...`) trocam a skin; vazios, vale a de sempre.

Skins de 24 bits: `skins/NOME.tga`, `.png` ou `.jpg` têm preferência sobre o `.pcx` e são vestidas como estão, sem as cores do jogador, como no ezQuake (`Assets::pictureSkin`). Elas são desenhadas para o corpo do Quake. No corpo novo, uma skin de uma cor só (lisa ou sombreada, como `2_blue`) pinta o corpo inteiro; uma com rosto e roupa não encaixa e ficam as cores do jogador. Em Settings > Team and enemy as skins aparecem em figuras.

`r_fullbrightskins` (0 a 1, padrão 1, nome do ezQuake `r_fullbrightSkins`): quanto os jogadores brilham no escuro. Jogando, o servidor limita (`fbskins` no serverinfo; 0 no Team Fortress) e a mudança é avisada no chat, como no ezQuake. Só vale para o corpo: os olhos de quem está invisível seguem a luz do lugar.

Skin por nome: a chave `skin` do userinfo (`playerSkinName`: só letras, dígitos, `-`, `_` e `.`, sem `..`, até 32 bytes; `base` e nomes inválidos ficam com a skin do modelo) carrega `skins/NOME.pcx` pelo VFS. `loadPcxSkin` decodifica PCX de 8 bits com RLE, recorta ou completa com 0 no tamanho da skin do modelo e recusa 320x200 ou maior, como o `Skin_Cache` do QW. Arquivo ausente ou inválido usa a skin do modelo; o resultado fica em cache por mapa. As cores são aplicadas por cima. ponytail: só skins locais; baixar skins do servidor fica para depois.

`Assets` guarda uma skin traduzida por slot de jogador (estilo GLQW): `Renderer::createSkin` na primeira vez, `updateSkin` reescreve a mesma imagem quando as cores mudam. No máximo 32 skins extras por mapa; o renderer as libera com o mundo. Uma falha fica marcada para aquelas cores e o corpo usa a skin própria do modelo, sem nova tentativa a cada quadro.

## Skins de quem entra depois

Com a sessão ativa, a cada pacote o `Session::lateSkins` olha as skins dos jogadores que ainda não foram tentadas neste mapa (`skinsTried_`, zerada no estágio "skins" do signon) e pede as que faltam, uma por vez, sem mandar outro `begin`. Cada skin baixada entra em `LiveSession::takeArrivedSkins`; o cliente passa o nome a `Assets::skinArrived`, que esquece o "não existe" do cache e refaz os slots que usam essa skin. Teste: `tests/live/skindl.sh` (LATE SKIN). O servidor (ezquakesv) só enxerga arquivos soltos que já existiam quando subiu.

## Binds

`bind TECLA [COMANDO]` e `unbind TECLA` no console. A tecla usa os nomes do Quake (`Settings::keyName`: um caractere, ou `tab`, `enter`, `f1`..`f12`, `kp_enter` e outros); o comando pode juntar vários com `;` (`Console::statements`). Os binds ficam no arquivo de configurações (`bind TECLA COMANDO` por linha). Com console e menu fechados, uma tecla com bind roda o comando e deixa de fazer o que fazia (Espaço pausa e Tab mostra o placar só quando não têm bind); repetição de tecla não repete o comando. Também valem `mouse1`..`mouse5`, `mwheelup` e `mwheeldown`. Um comando `+` (como `+forward`) age enquanto a tecla está apertada: soltar roda o `-` correspondente, mesmo com o console ou o menu abertos, para nenhum botão ficar preso. O `importcfg` traz os binds do ezQuake em que todo comando é um comando do QWNext (incluindo `+attack`, `+jump`, `+forward`... e `impulse`); os demais entram na contagem de não importados.

## Pacote do piloto

`tools/package-win.sh` (no MSYS2, depois de compilar `build/win`) gera `dist/qwnext-win64.zip` com `qwnext.exe` sem símbolos, `ui/` e `LEIAME.txt` (`docs/LEIAME-piloto.txt`). Sem `--basedir`, o cliente procura `id1/pak0.pak` na pasta atual e depois na pasta do executável; dá para rodar com dois cliques de dentro da pasta do Quake. Fora dos selftests, um erro fatal também abre uma caixa de mensagem (o terminal pode nem existir). Mensagens do servidor (chat, frags) passam por `qwReadable` e vão para o console (`LiveSession::takePrints`).

**Pacote completo:** `tools/package-win.sh PASTA_DA_ARTE` gera `dist/qwnext-full.zip`, com as nossas texturas, modelos, HUD e armas, mais a `tools/clean.cfg`: cfg limpa, tudo novo e no máximo, tela cheia, sem v-sync, sem limite de fps e sem skin ou cor forçada. Não leva `id1` nem nada do ezQuake. O corpo do Ranger HD e o machado dele (`progs/players`, `new/`, `w_axe.md3`), feitos sobre o modelo do Chereptor (ModDB), só entram com `tools/package-win.sh PASTA_DA_ARTE ranger`, com o crédito no repositório, em `docs/CREDITS-ranger.txt`; sem isso aparece o corpo do próprio Quake. Os textos são `docs/LEIAME-piloto.txt` e `docs/README-pilot.txt`.

**Revisão dos ajustes (25/12/2026):** cada opção de 184 linhas do menu foi aplicada e salva, em 4 rodadas, e a cfg gravada tinha o valor pedido em todas. Corrigido: `gl_powerupshells` sobrava ao trocar de `gfx_preset`; o v-sync nascia ligado (agora desligado: vem primeiro a resposta do mouse); Lightning gun e "Quake's own" têm um nome só; 49 linhas ganharam explicação.

## Som

`client/sound.{h,cpp}` não depende do SDL. `loadWav` lê WAV PCM de 8 ou 16 bits (estéreo vira mono) e o ponto de loop do chunk `cue`. O `Mixer` mantém até 64 vozes: um som novo na mesma entidade e canal (canal ≠ 0) corta o anterior, como o `S_StartSound`. Os sons fixos do mapa (`svc_spawnstaticsound`) tocam em loop. Cada voz passa pelo `SND_Spatialize`: distância × atenuação / 1000 reduz o volume e o produto com o vetor direito do ouvinte reparte entre esquerda e direita. Os sons do jogador seguido saem cheios nos dois lados. O parser guarda `svc_sound`/`svc_stopsound` em `SvcParser::soundEvents` (os 256 mais novos, com contador) e os sons fixos em `staticSounds`.

Alguns sons o servidor **não manda**: no QuakeWorld é o cliente que toca o impacto quando chega a entidade temporária. `tempEventSound(tipo, dado)` dá o arquivo, com as regras do `CL_ParseTEnt`: explosão `weapons/r_exp3.wav`; prego na parede `weapons/tink1.wav` em 4 de cada 5, e no resto um dos três ricochetes; espetos de monstro `wizard/hit.wav` e `hknight/hit.wav`. Sangue e chumbo são mudos. O cliente lê `SvcParser::tempEvents` com um contador próprio (`tempSeen`), toca na posição do evento com volume e atenuação 1, e um pulo de demo não toca os que ficaram para trás. Até 24/12/2026 esses sons faltavam: foguete e prego batiam em silêncio.

No cliente, o dispositivo é um `SDL_AudioStream` de 44,1 kHz em float estéreo, e o callback chama `Mixer::mix` na thread de áudio (o mixer tem um mutex). A cada quadro o cliente passa os eventos novos e põe o ouvinte na câmera. Os WAV ficam em cache por mapa: a fonte fechada ou a troca de gamedir limpam o mixer antes do cache. Sem dispositivo de áudio o cliente segue mudo e avisa no log. `volume [0-1]` (ou `s_volume`) no console fica salvo nas configurações, e o `importcfg` traz o `volume` do ezQuake. Ao sair, o log diz quantos sons tocaram, quantos deles eram de impacto e quantos faltaram. ponytail: reamostragem sem interpolação, sem som de ambiente das folhas BSP (vento, água), sem música de CD e sem som posicional seguindo entidades que se movem.

**Corrida** (`ktxmode` `race`): com `s_silent_racing 1` só se ouve quem se joga ou acompanha; em voo livre, nenhum corredor (`otherRacer`). Os sons do mapa continuam. Padrão 0, como no ezQuake; fica no menu Som.

**Mensagens** tocam um som, como no ezQuake (`CL_ParsePrint`). `s_chat_custom`: 0 nunca, 1 sempre (padrão), 2 só as do time. O arquivo e o volume vêm de `s_mm1_*` (para todos), `s_mm2_*` (time), `s_spec_*` (espectador) e `s_otherchat_*` (o resto), cada um com `_file` e `_volume`; `chatSound` escolhe qual. Quem está jogando ouve sempre o `misc/talk.wav` do Quake, só o volume muda; assistindo ou numa demo vale o arquivo escolhido. Mensagem escondida pelos filtros não toca. `con_timestamps` põe a hora antes da mensagem: 1 `12:30`, 2 também os segundos, menos durante a partida de quem joga. Os dois estão no menu: "Sound of messages" (Sound) e "Time beside messages" (Interface).

## Jogar

O userinfo da conexão leva também `pmodel` e `emodel`, o CRC de `progs/player.mdl` e `progs/eyes.mdl` que o cliente desenha (o `player.mdl` de um pacote só com `r_newart_players 1`). Sem eles o MVDSV avisa a todos que faltam os checksums.

`spectator 0` no console (salvo nas configurações) faz a próxima conexão entrar como jogador (`LiveOptions::spectator`, userinfo `spectator 0`); `spectator 1` volta a assistir. Se o servidor mesmo assim nos põe como espectador (cheio), a sessão segue assistindo. Servidor cheio que responde `connecting as spectator` segue com a conexão; antes o cliente lia isso como recusa e desistia.

**Câmera livre**, como no ezQuake: quem entra assistindo começa solto no mapa e voa com as teclas de andar, atravessando paredes (`spectatorMove`, o `PM_SpectatorMove`; `+jump`/`+moveup` sobe, `+movedown` desce, `cl_forwardspeed` e os outros valem, com o teto do servidor). `+attack` prende a câmera em um jogador e solta de novo; preso, `+jump` passa para o próximo e `+movedown` para o anterior. `track NOME`, `track NÚMERO` e `track off` fazem o mesmo pelo console. Vale também em demos, que começam seguindo um jogador; nelas o Espaço continua pausando. Ao vivo a posição vai ao servidor em `clc_tmove`, porque é dela que ele decide o que mandar. No `--selftest` o espectador começa seguindo, para os testes antigos valerem.

**Assistindo ao vivo**, como o `Cam_Lock` do ezQuake: o cliente diz ao servidor quem segue (`ptrack N`) e acompanha a posição dele com `clc_tmove`. Disso dependem as armas, a vida, a munição, os sons e o que está à vista; sem isso o servidor não manda nada. O servidor recusa quem ainda está carregando o mapa ("Invalid client to track") e depois não manda nada dele: enquanto vida e itens estiverem zerados, o pedido é repetido a cada segundo. Sem isso, depois de uma troca de mapa a câmera e o HUD ficavam parados.

`viewer_follow` (padrão 1, nosso): quem entra para assistir já segue um jogador; sem ninguém, a câmera fica livre até o primeiro entrar. Com 0 começa livre, como no ezQuake. Na câmera livre não há vida nem armas a mostrar, e o HUD diz "Free camera". `track off` ou o ataque soltam a câmera.

O padrão é entrar como jogador. O papel também muda no meio do mapa: o KTX (`join`, `observe`) avisa só pelo nosso próprio userinfo, sem outro `svc_serverdata`, e `SvcParser::ownRole` segue o `*spectator` dele, como o `CL_ProcessUserInfo` do ezQuake. Antes disso o cliente continuava como espectador: sem andar, sem arma e sem HUD.

- **Download do mapa:** pede 30 blocos por pacote (o `cl_chunksperframe` do ezQuake). O `maphub_v2.bsp`, de 29 MB, desceu do Qlash em 13 s; com 5 blocos não terminava em 45 s. Enquanto a sessão não está ativa, `LiveSession::progress` põe no centro da tela o que está acontecendo (conectando, baixando com a porcentagem, entrando).

- **Comando de movimento:** `LiveSession::setCmd` guarda o `Usercmd` (ângulos, forward/side/up, botões, impulse) que vai em cada `clc_move`. Cada pacote leva os três últimos comandos, cada um em delta sobre o anterior (`writeDeltaUsercmd`, como `MSG_WriteDeltaUsercmd`); o impulse sai uma vez só. Antes do `begin` vão comandos nulos. Um botão apertado e solto entre dois envios ainda sai uma vez; um que só estava seguro e foi solto não sai de novo, como no ezQuake (`in_jump.state & 3`). Antes saía, e soltar o pulo por menos de uns 26 ms entre dois pulos podia não chegar ao servidor.
- **Entrada:** enquanto jogamos, com menu e console fechados, o mouse fica preso (modo relativo do SDL) e gira a visão (`sensitivity`, padrão 3, graus = pixels × sensitivity × 0,022; pitch entre -70 e 80). Teclas sem bind do usuário usam o padrão: W/S/A/D andam, Espaço pula, `mouse1` atira, 1..8 trocam a arma (`impulse`), roda do mouse `impulse 10`/`12`. `+left`, `+right`, `+lookup` e `+lookdown` giram a visão pelo teclado (140 e 150 graus por segundo, como no Quake). Velocidades fixas em 400 (correr sempre). `svc_setangle` (nascer, teleporte) coloca a visão no ângulo do servidor.
- **Visão:** a câmera segue nosso próprio slot (`playernum`) com ângulos locais e a posição prevista (abaixo). Morto (vida 0), usa a posição do servidor.
- **Arma na mão:** o modelo de `STAT_WEAPON` no olho, quadro `weaponframe` do nosso playerinfo, some com vida 0. Modelos alias passaram a descartar as faces de trás (`vkCmdSetCullMode`), senão o interior da arma cortada pelo plano próximo aparece; mundo e sprites seguem sem culling. A arma leva `SceneEntity::inHand`, e o renderer a desenha na faixa de profundidade 0 a 0,3, como o `R_DrawViewModel` do GLQuake: encostado numa parede, ela aparece inteira em vez de entrar na parede.
- **Teste:** `qwnext-spectate HOST --play` entra como jogador, anda mudando de direção e pulando, confere que a própria origem se moveu e compara a predição com o servidor; `tests/live/join.sh` faz isso num servidor KTX local com 40 ms de atraso em cada sentido no loopback (`tc netem`), para haver comandos pendentes.

ponytail: sem balanço da arma, sem cl_forwardspeed configurável.

## Predição

`src/world/pmove.{h,cpp}` porta o `pmove.c`, o `pmovetst.c` e o traçado de hulls do MVDSV (código da id com as mudanças do ZQuake). A regra é uma só: o nosso cálculo tem de terminar onde o servidor termina. A primeira versão seguia o código de 1999 e errava sempre.

- **`Collision::load`:** lê do BSP29, do BSP2 e do 2PSB os planos, os nós e folhas (hull 0, montado como no `Mod_MakeHull0`, só para saber se um ponto está na água) e os clipnodes com o `headnode[1]` de cada modelo (hull 1, a caixa do jogador -16..16 × -24..32). Todo índice é conferido na carga, e um mapa com nós em ciclo ou fundos demais é recusado (o mapa pode vir de qualquer servidor). Modelos longe do trajeto são pulados pela caixa deles.
- **`trace`:** `RecursiveHullTrace` no hull 1 de cada physent, a parada mais próxima vence (`PM_PlayerTrace`). Physents: o mundo e as entidades com modelo `*N` (portas, elevadores) na posição do último quadro, como `CL_SetSolidEntities`, e os outros jogadores, como caixas (`Collision::kPlayerBox`, `CL_SetSolidPlayers`). `traceLine` faz o mesmo com um ponto (hull 0): visão do `scr_autoid` e raio.
- **`playerMove`:** o `PM_PlayerMove` inteiro: nudge, categorize (chão, nível de água), pulo, saída da água, atrito (dobrado na beirada), aceleração no chão e no ar (limite 30), nado, voo, deslize em até 5 planos e degraus de 18. Comandos acima de 50 ms são divididos em dois.
- **Pulo:** segurar o botão antes de tocar o chão faz pular ao tocar (bunny hop); segurar depois do pulo, não. Pular ainda caindo dá o pulo inteiro (`pm_ktjump`, padrão 1).
- **Regras do servidor (`movevars`):** os valores do `svc_serverdata` e as chaves do serverinfo `pm_ktjump`, `pm_bunnyspeedcap`, `pm_slidefix`, `pm_airstep`, `pm_pground` e `pm_rampjump`. As normais próprias de rampa do `pm_rampjump` (um arquivo ao lado do mapa) não são lidas (ponytail).
- **`pmoveState`:** de onde um movimento parte: posição, velocidade, morto, voando ou parado pelo servidor, no chão, e se o pulo já foi gasto. Os três últimos vêm dos bits `PF_*`, que só valem com as extensões combinadas (`SvcParser::zext()`, da chave `*z_ext` do serverinfo).
- **`predictOwn` (live.cpp):** parte do nosso playerinfo mais novo (origem e velocidade) e reaplica os comandos que o servidor ainda não respondeu (`LiveSession::pending`). O tempo que resta de um pulo para fora da água o servidor não diz; fica guardado por comando (`WaterJumps`). `svc_maxspeed` e `svc_entgravity` mudam os movevars. O que fica entre dois comandos está em "Movimento".
- **Resultado medido (`tests/live/predict.sh`):** 80 ms de ida e volta, andando, girando, de lado e pulando, cerca de 1040 respostas por partida em dm2, dm3, dm4 e dm6: erro médio entre 0,02 e 0,05 unidade, máximo de 0,4. O servidor arredonda as posições para 1/8 de unidade, então isso é o limite do que dá para acertar. Antes do porte: média de 0,36 a 0,54, máximo de 22, nas mesmas partidas.
- **O que não se prevê:** teleporte (o servidor é quem decide) e plataforma em movimento (ela anda enquanto o comando viaja: 12 unidades com 80 ms, até 30 ao pousar nela). O ezQuake tem os mesmos limites. A visão não salta: ver `OwnView`.

## Movimento

`src/client/motion.{h,cpp}`. O servidor fala umas 77 vezes por segundo; a tela muda centenas ou milhares de vezes. Este módulo dá a cada coisa uma posição em todo quadro.

- **`OwnView` (nós):** parte de `predictOwn` e simula ainda o comando que está sendo digitado, pelo tempo passado desde o último envio. A diferença trazida por uma resposta do servidor some em cerca de 40 ms em vez de saltar; acima de 64 unidades (teleporte) vai direto. O elevador leva a visão junto. Nos degraus o olho sobe atrás dos pés, mais rápido quanto mais longe. Fica parado na pausa do servidor (`svc_setpause`).
- **`Motion` jogando:** os adversários aparecem onde a compensação de lag do MVDSV supõe que nós os vemos (`SV_ExecuteClientMessage`: 1/77 s depois do último pacote, 20 ms com ping a partir de 20). O caminho até lá é calculado com `playerMove`, então eles não atravessam parede nem chão. Projéteis ficam no tempo do último pacote mais o tempo passado; portas e elevadores, um pacote atrás.
- **`Motion` assistindo (demo, espectador):** tudo um pacote atrás, entre duas posições conhecidas; nada é adivinhado.
- **Relógio:** a chegada dos pacotes é alisada, para o tremor da rede não virar tremor na tela. As entidades usam a hora da física do servidor (`FTE_PEXT_ACCURATETIMINGS`, stat 17).
- **`cl_nolerp 1`:** jogadores e entidades só mudam quando chega pacote.
- **Raio (`cl_fakeshaft`, padrão 1):** o servidor só diz onde o raio está 10 vezes por segundo. Com 1, o raio de cada jogador segue a mira dele em todo quadro e para no mapa; com 0, vai aonde o servidor disse. A chave `fakeshaft` do serverinfo limita o valor.
- **Impacto do raio:** só quando ele termina numa parede (`surfaceNormal` diz se há uma). Clarão, faíscas e um ponto quente de 0,7 s nascem 3 unidades para fora dela; no ar não há impacto.
- **Balanço da vista (`cl_bob`):** fora do chão (pulo, nado) fica no último valor, como no `V_CalcBob` do ezQuake. Os `gfx_preset` não mexem nele.
- **Itens que sobem e descem (`cl_model_bobbing`, 1):** o que gira também oscila 10 unidades, como no ezQuake; com 0 fica parado, `cl_model_height` (0 a 10) mais alto. Vale para as figuras de `gl_simpleitems`; caixas não giram nem oscilam.
- **Tons na tela:** `gl_polyblend 0` tira os de dano, bônus, poderes e líquidos; `gl_cshiftpercent` (100) diminui todos.
- **`r_viewpreselgun 1`:** com `cl_weaponpreselect`, a mão mostra a arma que o próximo tiro vai usar, exceto durante a animação de tiro.
- **`cl_timeout` (60):** segundos sem pacotes até desistir do servidor. **`gl_gamma`** é o mesmo que `gamma`, e o `importcfg` o traz.
- **Entrada:** o comando leva as teclas e a mira do próprio quadro. Um toque mais curto que 13 ms (roda do mouse) não se perde.
- **Fim de partida:** `svc_intermission` fixa a câmera e mostra o placar.
- **Demos:** num `.qwd` de jogador a mira vem dos registros `dem_cmd`; as nossas gravações agora os preenchem.
- **Testes:** `testMotion`, `testOwnView`, `testBoxCollision` e `testRecordedAngles` simulam 1000 quadros por segundo com atraso e tremor de rede. Ao vivo, o `--selftest` mede cada passo na tela (`src/app/smooth.h`): no dm3, a 2560 quadros por segundo e com três adversários andando, a nossa visão ficou parada em 0,02% dos quadros, os adversários em 0,40% e os projéteis em 0%. Com `cl_nolerp 1` (posições cruas, como era antes) os projéteis ficam parados em 97,6%. Falta comparar lado a lado com o ezQuake.

## Visual: filtro, mipmaps, interpolação e gama

- **Texturas:** filtro linear com mipmaps trilineares (`upload` gera a cadeia por `vkCmdBlitImage`) no mundo e nas skins; antes era nearest sem mip, o visual de 1996. Lightmap e paleta seguem com um nível só.
- **Interpolação de quadros:** o Quake anima a 10 Hz. `Assets::resolve` guarda por entidade (número, slot do jogador ou, para a arma na mão, o nome do modelo) a última troca de pose; `DrawEntity::pose2/lerp` mistura a pose anterior com a atual em 0,1 s. O pipeline do mundo tem um segundo binding de vértices (a pose anterior) e `world.vert` faz `mix`.
- **Gama:** `gamma` (0,3 claro .. 1 original, padrão 0,7), salvo nas configurações, aplicado como potência na saída da cena 3D (`Lights.count.y`). A interface não muda.

## Chat e comandos para o servidor (Cmd_ForwardToServer)

Com uma sessão ao vivo ativa, todo comando que o cliente não conhece vai para o servidor como `clc_stringcmd`, por `LiveSession::forward`, ou seja, pelo canal confiável e só depois do signon. Isso cobre `say`, `say_team` e os comandos do KTX (`ready`, `break`, `join`, `observe`...). `say` e `say_team` vão com o texto entre aspas, como o ezQuake manda. Sem sessão ativa continua aparecendo "comando desconhecido".

- **T** (`messagemode`) abre o console com `say ` já digitado.
- **Y** (`messagemode2`) abre com `say_team `.
- O caractere da própria tecla é descartado (`swallowText`).
- As respostas e o chat dos outros já chegavam ao console por `takePrints`.

Testado contra o servidor KTX local no WSL: o log do servidor mostrou `qwnext: qwnext chat test`.

### Mensagens na tela (con_notifytime)

As impressões do servidor (chat e frags) também vão para `HudState::notify`. Ficam as últimas 4, cada uma por 4 segundos, no canto superior esquerdo do HUD (`#notify` em `hud.rml`), e somem com o menu aberto.

### Centerprint (scr_centertime)

`svc_centerprint` agora é guardado em `SvcParser::centerprint`, com `centerprintCount` subindo a cada mensagem para que a mesma frase repetida também apareça. O cliente mostra o texto por 2 segundos no centro do HUD (`#center`), uma linha por quebra; o `qwReadable` é aplicado linha a linha porque descarta as quebras. Vale para ao vivo e para demos. O parse tem teste de unidade. Ainda não vi um centerprint real na tela: no servidor local com um só jogador o KTX não começa a contagem.

### alias e cmd

- **`alias NOME COMANDOS`** define um alias; `alias` sozinho lista. Digitar o nome roda os comandos, separados por `;`, no lugar dele na fila (ver "Scripts"). `%1` a `%9`, `%0` e `%*` são os argumentos. Os aliases do jogador ficam em `qwnext.cfg` e ganham dos aliases do servidor com o mesmo nome; `unalias` apaga e `viewalias` mostra.
- **Aliases do servidor:** o stufftext `alias ...` do servidor também vira alias. O KTX manda `ready` = `cmd 012`, `notready` = `break` e outros.
- **`cmd ARGS`** manda os argumentos direto ao servidor.

Testado no KTX local: o alias `ready` chegou (`cmd 012`) e o servidor registrou "qwnext is ready".

### Scripts (`script.{h,cpp}`)

Os cfgs do ezQuake funcionam como lá. `client.cpp` tem uma fila de comandos (o Cbuf do Quake): uma tecla ou o console põe no fim, um alias, um `if` ou um `exec` põe no começo, e **`wait`** deixa o resto para o próximo quadro. Um alias que chama a si mesmo sem `wait` para em 50 mil comandos.

- **`$NOME`** fora de aspas vira o valor na hora de rodar: macros (`Teamplay::macro`, `$weaponnum`, `$mapname`, `$serverip`, `$ping`), variáveis do jogador, as padrão (`scriptDefaults`) e os ajustes pelo nome. Vale o maior começo que existe, e nome desconhecido fica como está.
- **`if A OPERADOR B then COMANDO else COMANDO`**, com `= == != <> > < >= <= isin !isin =~ !~`, encadeável; também `if ('$mapname' =~ 'a|b' and A = B) then ...`. `if_exists alias|cvar NOME COMANDO`. O padrão de `=~` roda no modo polinomial da libstdc++ (sem `\1`): `(a+)+$` dobrava de tempo a cada letra e travava o cliente. Um alias expandido tem no máximo 8192 bytes (`aliasArguments`). Nome de arquivo que não é UTF-8, comum em cfg antiga, é lido como Latin-1 (`utf8Path`).
- **Nick com códigos de cor** (`&cRGB`, `&r`): `infoStr(userinfo, "name")` já devolve sem eles (`plainName`, `proto/qwchar.h`), e também o que não vem do userinfo: `//tinfo`, `//qul`, lista de servidores, QWLeague. O servidor continua recebendo o nome como foi digitado. Nas linhas do console e do chat o código vira cor ou some (`scr_coloredtext`).
- **Travamento** (`app/freeze.h`): uma thread vê se o laço principal anda; parado 3 s, escreve em `configs/freeze.txt` a hora e a etapa (`gDoing`), e quando voltou. Não liga nos autotestes. Arrastar a janela no Windows também para o laço: aparece como "keys, mouse and window".
- **`set`, `unset`, `inc`, `toggle`, `set_calc NOME A + B`** (`+ - * / div % and or`). O nome de um ajuste passa pelo comando dele, que confere o valor. As variáveis ficam em `qwnext.cfg`, gravadas ao sair.
- **`echo`, `setinfo`, `w_switch`, `b_switch`, `reconnect`, `serverinfo`, `users`, `toggleconsole`, `togglemenu`.** `name`, `team`, `skin` e `color` agora valem na hora, por `setinfo`.

- **`set_calc n strlen TEXTO`** conta bytes. **`int -2.9`** dá −2. **`substr mapname 1 2`** lê dois bytes a partir da posição 1 da variável (a primeira posição é 0). Sem comprimento, lê um byte. Também aceita texto literal.
- **`toggle_re PADRÃO`** alterna entre 0 e 1 as variáveis de script cujo nome corresponde à expressão regular. A busca inclui os padrões do cliente. Use uma expressão específica. O limite é de 128 bytes para a expressão, sem grupos, chaves ou referências a grupos e com no máximo um quantificador.
- **`cvar_in A B [OPÇÕES]`, `cvar_out`, `alias_in ALIAS B`, `alias_out`** põem o valor de `B` no começo de `A` ou tiram a primeira cópia dele. Opções somadas: 1 = no fim (em `_out`, só confere), 2 = só se ainda não estiver, 4 = avisa, 8 = cria `A`.
- **`cvar_reset NOME`** volta uma variável de script ao padrão. **`unaliasall`** apaga todos os aliases. **`aliaslist`, `bindlist`, `cmdlist`** listam. **`calc_fov ANTIGO`** faz a conta do ezQuake para converter um fov antigo.
- **`rotate GRAUS`** gira a vista, menos quando `allow_scripts` é menor que 2 ou o servidor proíbe (`fpd` 32768). Nos mesmos casos, girar por tecla fica em até 900 graus por segundo; olhar para cima e para baixo, em até 700 com `allow_scripts 0` ou `fpd` 16384.
- **`play SOM...`** e **`playvol SOM VOLUME...`** tocam arquivos de `sound/`. **`stopsound`** corta o que está tocando e **`mutesound`** liga e desliga tudo. **`set_ex`** e **`set_ex2`** são `set` com os `%h` e `%l` das mensagens já resolvidos.
- **`trackkiller`** segue quem matou o jogador da tela por último; **`trackteam [TIME]`** segue o próximo do mesmo time, ou do time dado. Com `cl_track_killer 1` (menu Player, "When the player you watch dies") a câmera vai sozinha para quem matou, um segundo depois da morte.
- **`user NÚMERO|NOME`** mostra o userinfo de um jogador. **`cvarlist [TEXTO]`** lista as variáveis de script. **`centerview`** nivela a mira. **`menu_main`, `menu_slist`, `menu_demos`, `menu_options`, `menu_quit`** abrem as páginas do menu. `vid_restart` e `s_restart` só avisam que não são necessários.
- **`demo_jump_status CONDIÇÃO...`** avança a demo até o jogador assistido ficar daquele jeito: `rl`, `ya`, `quad` (tem), `+rl` (na mão), `h<1`, `a>100`, `r=0` (vida, armadura, munição `s n r c`), `!` na frente nega e `A or B` aceita qualquer um. Exemplo: `demo_jump_status h<1 +rl or +lg` acha a próxima morte com RL ou LG na mão. Diferente do ezQuake, se não achar até o fim a demo volta para onde estava.
- **`set` no arquivo:** o cliente grava as variáveis como `set NOME "valor"`, para guardar também as criadas pelo jogador. Uma variável conhecida escrita à mão sem `set` também é aceita.
- **Modelo de jogador próprio (`r_playermodel NOME`):** usa `progs/players/NOME.mdl` para todos os corpos, ou `NOME.md3` com `NOME_0.png` e as camadas cinza `NOME_0_shirt.png` e `NOME_0_pants.png`, que recebem as cores do time (os Rangers novos são assim), na partida e na Início. O arquivo é do jogador e não vem no pacote. Precisa dos 143 quadros do `player.mdl`; sem eles, vale o corpo de sempre. Ele carrega a própria arma (sem vwep), aceita as cores do time e não usa as skins, que têm outro recorte. A regra do servidor que obriga o corpo original vence. Menu: Map and models, "Player model of my own".
- **Sem terminal atrás do jogo (Windows):** o `qwnext.exe` é ligado como programa de janela (`WIN32_EXECUTABLE`). O que ele escreve só aparece se a saída for mandada para um arquivo ou pipe (`qwnext.exe ... > log.txt 2>&1`), como fazem os testes.
- **A cfg só muda quando o jogador manda** (`cfg_autosave 0`, padrão; Interface, "Save my settings"). O que se troca no menu ou no console vale na hora, e uma barra em Ajustes oferece **Save** (`cfg_save` sem nome) ou **Undo them** (`cfg_discard`, que relê a cfg). Ao sair com mudanças por salvar, elas ficam em `unsaved.cfg`, ao lado da cfg: `cfg_load unsaved` traz de volta. `cfg_autosave 1` grava a cada mudança, como antes. A posição da janela não conta como mudança. Sem cfg ainda (primeira vez), ela é criada.
- **`cfg_save NOME`** guarda todos os ajustes em `qwnext/configs/NOME.cfg`; **`cfg_save NOME PARTE`** guarda só um setor (`hud`, `video`, `keys`...), e carregá-lo muda só aquele setor; **`cfg_load NOME`** troca para eles e **`cfg_reset undo`** traz os anteriores de volta. Sem nome, listam o que há.
- **No menu:** Settings abre em **My configs**, e a Início tem um atalho (**Config ... Switch**). No topo, a config em uso e, se algo mudou, "changed, not saved" com **Save**. **Save as new** abre um campo para digitar o nome ali mesmo (Enter grava, Esc cancela). Embaixo, uma linha por arquivo de `qwnext/configs`: **Use**, **Rename**, **Delete** (pede um segundo clique) e a data em que foi gravada. Depois: importar do ezQuake (`cfg_import`), desfazer a última troca e voltar ao padrão.
- **A config em uso tem nome** (`cfg_current`, guardado no `qwnext.cfg`): **Save** grava no `qwnext.cfg` e no arquivo com esse nome, e é nela que o jogo abre na próxima vez. Ao trocar, o que não estava salvo vai para `unsaved.cfg`; se a config de antes ainda não tinha nome, ela é guardada como `mine`. Carregar uma parte (`cfg_save NOME hud`) ou a `unsaved` continua na config em uso.
- **Comandos dos botões:** `cfg_new NOME` (recusa um nome que já existe; `cfg_save NOME` grava por cima), `cfg_rename NOME NOVO`, `cfg_delete NOME` (o arquivo só muda para `NOME.cfg.deleted`), `cfg_next` (a próxima da lista, para uma tecla: `bind F8 cfg_next`) e `cfg_menu` (abre a página).
- **Trocar de config vale na hora, sem reiniciar nada:** a abertura do jogo e a troca passam pela mesma função (`drawAsSet`), para nenhum ajuste de vídeo da config anterior ficar. Antes, a resolução 3D (`renderscale`) ficava. Conferência: o mesmo quadro de uma demo parada, com o jogo aberto direto na config e depois de nove trocas no meio da partida, tem o mundo 3D igual pixel a pixel.
- **`find TEXTO`** procura um jogador em todos os servidores; **`find_and_follow TEXTO`** entra onde ele está e passa a segui-lo. **`dns HOST`** mostra o endereço.
- **`cam_pos [X Y Z]`** e **`cam_angles [PITCH YAW ROLL]`** mostram ou mudam a câmera livre. **`sizeup`** e **`sizedown`** mudam o `scr_viewsize`. **`clipboard TEXTO`** copia para a área de transferência.
- **`eval CONTA`** mostra o resultado e **`set_eval VAR CONTA`** guarda: `+ - * / %`, comparações, `and`, `or`, parênteses e nomes de variáveis (`qw::evaluate`).
- **`cmdlist_re`, `cvarlist_re`, `unalias_re`, `unset_re`, `cvar_reset_re`** fazem o mesmo que as versões sem `_re` para todos os nomes que casam com a expressão regular.
- **`describe NOME`** mostra valor, padrão e a explicação do menu. **`aliasedit`, `bindedit`, `cvaredit`** abrem o console com a linha pronta para mudar. **`set_alias_str VAR ALIAS`** e **`set_bind_str VAR TECLA`** copiam o texto para uma variável.
- **`togglehud ELEMENTO`** mostra ou esconde um elemento do HUD (ou alterna qualquer variável); **`move ELEMENTO [X Y]`** muda a posição; **`hud_fps_min_reset`** recomeça o FPS mínimo. **`ignore_id`, `unignore_id`, `unignoreall`, `unignoreall_team`** e **`serverexec`** são apelidos do que já existia.
- **`togglespec`** troca entre jogar e assistir no mesmo servidor. **`demo_jump_end`** vai para 2 s antes do fim da demo.
- **`demo_next`** e **`demo_prev`** abrem a demo seguinte ou anterior da mesma pasta, por nome, sem montar lista (`demo_playlist_next/prev` são apelidos). **`demo_autoplay`** (menu Interface, "When a demo ends") faz isso sozinho 5 s depois do placar final: 1 = próxima da pasta, 2 = a mesma de novo, 0 = desligado (padrão). Com o menu ou o console aberto, não troca.
- **`allskins NOME`** põe uma skin em todos (equivale a `teamskin` e `enemyskin`; `off` desfaz). **`showskins`** lista a skin que cada jogador pediu.
- **`demo_jump_mark`** pula para o próximo momento marcado na gravação (o `demomark` do KTX); **`demo_jump_mark back`**, que o ezQuake não tem, volta ao anterior.
- **`demo_jump_moment`** vai para 3 s antes do próximo quad, pentagrama, anel, sequência de frags ou marca, e segue quem fez; `back` volta ao anterior e um número escolhe da lista da página Demos.
- **`macrolist [TEXTO]`** lista os `$nomes` que as mensagens de time entendem, cada um com o valor de agora.
- **`(chat)` e `(afk)` no placar** (`scr_scoreboard_afk`): o jogador está com console, menu ou mensagem aberta, ou em outra janela. É o `chat` do userinfo (1 e 2, somados). **`cl_chatstatus`** (ligado) envia o nosso, uma vez a cada mudança.
- **`cl_floodprot 1`** (menu Interface, "Hold back too many messages") segura a mensagem que faria o servidor silenciar o jogador: no máximo `cl_fp_messages` em `cl_fp_persecond` segundos (4 em 4). O console diz quantos segundos faltam. Desligado por padrão, como no ezQuake.
- **`cl_sayfilter_sendboth 1`** manda o `say_team` com cores duas vezes: com cores e `#c`, sem cores e `#u`. Quem usa ezQuake recebe só a do filtro dele; conta em dobro no limite de mensagens.
- **`con_funchars_mode`**: no console, Ctrl + `g r y b w` (luzes), `0-9` (números amarelos), colchetes, barras e setas escreve o código `$` do símbolo (`funKey`). Com 1, Ctrl+Y liga e as teclas valem sem Ctrl.
- **`cl_sayfilter_coloredtext 1`** tira os códigos de cor (`&cf00`, `&r`, `{ }`) das mensagens enviadas. **`cl_window_caption`** (ligado) põe mapa e jogadores no nome da janela, atualizado uma vez por segundo. **`cfg_backup`** (ligado) copia o `qwnext.cfg` para `qwnext.cfg.bak` ao abrir, no máximo uma vez por dia, para um ajuste ruim não substituir a cópia boa. Os três estão no menu Interface.
- **`tempalias NOME COMANDOS`** vale até sair. Se já houver um alias salvo com esse nome, `unalias NOME` volta a expô-lo.
- **`rate`** aceita de 500 a 300000 bytes por segundo (padrão 25000). A mudança segue para o servidor e vale nas próximas conexões. **`userinfo`** mostra os dados locais sem a senha.
- **`easyrecord`** chama `record` com data, hora, mapa e nomes dos jogadores. A gravação começa na hora. **`demo_setspeed 150`** equivale a `cl_demospeed 1.5` (de 10% a 1600%).
- **`place fps screen`** posiciona o contador em relação à tela. Use `place fps @clock` para posicioná-lo em relação à borda externa do relógio.

### Armas: `weapon`, `impulse` e `+fire`

- **`weapon 7 6 5 3 2 4 1`** guarda a ordem e escolhe a primeira que o jogador tem com munição (`bestWeapon`); 10 é a próxima e 12 a anterior. **`impulse 7 6 2`** escolhe na hora. **`+fire 7 6`** escolhe e atira (`+fire_ar` faz o mesmo).
- **`cl_safeswitch 1`** mantém a arma atual quando nenhuma arma da lista está disponível com munição. O padrão é 0.
- **`cl_weaponpreselect`**: 1 só troca no `+attack`; 2 troca na hora se o `+attack` está preso; 3 e 4 são 1 e 2 só em deathmatch 1.
- **`cl_weaponhide`** (2 = só em deathmatch 1): ao soltar o tiro, volta à espingarda, ou ao machado com `cl_weaponhide_axe`. **`cl_weaponforgetorder`** esquece a lista depois de escolher.
- Um clique mais curto que um pacote atira com a arma certa e só depois a guarda: `LiveSession` segura até dois impulses.
- **`cl_socd`** (ou `cl_idrive`, o nome antigo; menu Controls, "Left and right held together"): com as duas teclas de lado apertadas, `0` (padrão) para, `1` vale a última, `2` a esquerda, `3` a direita. Como no ezQuake, mudar isso durante a partida é recusado, e fora dela o chat avisa os outros.
- **`+speed` e `+strafe`:** segurar `+speed` troca o passo (anda, com `cl_run 1`; corre, com `cl_run 0`); com `+strafe`, `+left`, `+right` e o mouse andam de lado em vez de virar (`m_side`).
- **`cl_safestrafe N`** (menu Controls, "Pause between strafes"; 0 desliga): ao trocar de lado, N comandos saem sem movimento lateral. O servidor pode exigir com `sv_safestrafe` (no serverinfo; no KTX, comando `safestrafe`) e então vale o maior dos dois. O MVDSV corta esses comandos de qualquer modo: `SafeStrafe` (`client/mouse.h`) corta os mesmos antes de enviar, e a predição segue igual à dele. O teste compara as duas contagens em sequências aleatórias. Num MVDSV com `sv_safestrafe 40` e 80 ms de atraso, 88% das respostas batiam com a predição antes, 100% depois.
- **O que o servidor manda no serverinfo:** `minpitch` e `maxpitch` dizem até onde se olha para cima e para baixo (70 e 80 graus sem eles), `truelightning` é o nome antigo de `fakeshaft`, e com `ktxmode` `race` os outros corredores ficam transparentes perto da câmera e somem a menos de 24 unidades, com as distâncias do ezQuake.
- **`cl_smartjump`** (ligado): o pulo sobe quando o jogador nada.

### Mensagens de time (`teamplay.{h,cpp}`)

`Teamplay::frame` roda a cada pacote e guarda o que o jogador pegou (pelo som e pelo item mais perto antes de sumir), onde morreu, e o que está à vista. Dali saem as macros `$location $took $tookloc $point $pointloc $need $droploc $ledpoint $ledstatus $lastpowerup $weapons $bestweapon $colored_armor $tp_powerups`... e as letras do chat (`%l %h %a %b %w %u %x %y %d`, `%[h]`). `$point` só vê o que não está atrás de parede.

- **Lugares:** `qw/locs/MAPA.loc` (também dentro de `.pk3`), carregado com o mapa, ou `loadloc MAPA`. Com **`tp_loc_color 1`** (padrão; menu: Team and enemy, "Places in color") o lugar sai colorido nas mensagens do time: cada item na cor do seu próprio `tp_name_*` (ou na nossa, se ele não tiver cor), água, lava e teleporte na cor deles, e um lugar sem item em amarelo claro. No painel `hud_team` a linha do lugar usa a cor do primeiro item. As cores vão em `&cRGB`, que os outros clientes também mostram; `0` manda texto puro.
- **Listas de itens:** `tp_took` (o que avisa, com o alias `f_took`), `tp_pickup` (o que só fica guardado em `$took`) e `tp_point` (o que conta em `$point`) recebem nomes: `quad pent ring suit ra ya ga mh health lg rl gl sng ng ssg pack cells rockets nails shells flag teammate enemy eyes quaded pented`, ou os grupos `powerups weapons armor ammo players default all none`. Começando com `+` ou `-` mudam a lista atual; sem nada, mostram. Ficam salvas e vêm no `importcfg`. Com `tp_tookpriorities 1` um item pior não apaga o melhor pego há pouco (`tp_tooktimeout`); com `tp_pointpriorities 1` vale a ordem da lista e, no empate, o mais perto da mira. Diferença do ezQuake: lá, com prioridades, jogador sempre ganha de item; aqui segue a lista. Com `tp_tooksilent 1` ou `tp_pointsilent 1` a mensagem de time que usa `$took` ou `$point` não sai quando não há nada a dizer, e não conta como mensagem no limite do `cl_floodprot`. Runas, sentry e dispenser não existem. Em deathmatch 4 armas e munição não contam, como lá.
- **Mensagens prontas:** `tp_msgreport coming lost took point need safe help killme utake getquad getpent enemypwr quaddead yesok nocancel itemsoon waiting slipped replace trick`, com os mesmos textos do ezQuake.
- **Aliases de evento:** `f_spawn`, `f_respawn`, `f_death`, `f_took`, `f_weaponchange`, `f_trackspectate` e `f_freeflyspectate` (ao vivo, ao seguir alguém e ao soltar a câmera).
- **Chamados pelo servidor:** `on_enter`, `on_spec_enter`, `on_observe`, `on_matchstart`, `on_matchend` e as variantes `_ffa` e `_ctf` (`serverEvent`, a lista do `cl_remote_capabilities`). Só rodam se o jogador tiver um alias com esse nome; é o jeito do ezQuake de trocar de cfg ou HUD ao observar.
- No chat que chega, o apelido no lugar do nome (retorno de carro) funciona, os códigos de cor `&cRGB` e as chaves somem e a tabela `#inlay#` do ezQuake não aparece.
- ponytail: `%e %o %E %O %s` (contagem de jogadores) saem vazios, porque quase todo servidor proíbe; cor no texto do chat fica para depois.

Testes: `testScript`, `testTeamplay`.

### Dano, itens e powerups na tela (`screenTint`)

`svc_damage` avermelha a visão (mais claro quando a armadura segurou), e quad, traje, anel e pentagrama a tingem enquanto duram, com as cores e o tempo do ezQuake. A força vem de `v_damagecshift` (0,2), `v_quadcshift`, `v_suitcshift`, `v_ringcshift` e `v_pentcshift` (0,5); `cl_bonusflash 1` liga o clarão dourado ao pegar um item. Fica por baixo do HUD. ponytail: sem o tranco da câmera (`v_kicktime`, `v_gunkick`), que o ezQuake traz desligado.

### Lista de frags (`r_tracker`, `obituary.{h,cpp}`)

`readObituary` lê as mensagens de morte do servidor (as do `fragfile.dat` do ezQuake para DM e TDM: jogo original, KTPro e KTX) e diz quem matou, quem morreu e com que arma. O nome precisa ser o de um jogador presente, então o chat não engana. Vale ao vivo e em demos, e é também o que conta os frags do arsenal.

- **Na tela:** quem matou, o ícone da arma (com a skin em uso) e quem morreu. Verde: frag nosso ou do time; vermelho: morte nossa ou do time; amarelo: fogo amigo.
- **Ajustes:** `r_tracker` (1), `r_tracker_frags` (2 todos, 1 só os nossos), `r_tracker_messages` (20), `r_tracker_time` (4 s), `r_tracker_align_right` (1).
- **Aparência:** `r_tracker_scale` (0,5 a 3), `r_tracker_reverse 1` (o mais novo em cima), `r_tracker_name_width` (corta os nomes; 0 não corta, e o ezQuake também usa isso para alinhar, aqui não) e `r_tracker_string_teammate`. As cores vêm de `r_tracker_color_good`, `_bad`, `_tkgood`, `_tkbad`, `_myfrag`, `_fragonme` e `_suicide`, como "090" (cada dígito de 0 a 9) ou "R G B"; vazias, o padrão, valem as nossas. `trackerColor` escolhe qual. Diferente do ezQuake, a cor pinta os dois nomes, porque a arma é uma figura. `r_tracker_color_quadfrag` pinta o nome de quem mata com quad (`_colorfix 1`, os dois nomes): vem das estatísticas na demo MVD e no próprio jogador, e do brilho azul dos outros, então quem está fora da vista não conta. `r_tracker_weapon_first 1` põe a arma antes dos nomes. `r_tracker_string_suicides` e `_died` escrevem o que houve depois do nome ("" por padrão: a figura ou a palavra basta), e `r_tracker_own_frag_prefix` abre o `hud_ownfrags`. O menu (HUD) tem o tamanho, a ordem, o lugar da arma e as cores que mais importam.
- **Placar:** `scr_scoreboard_forcecolors` (1) usa nele as cores de `teamcolor` e `enemycolor`, se o servidor deixa (`fpd`); `scr_scoreboard_afk_style` 1 escreve "afk" no lugar dos minutos, 2 ao lado do nome. `scr_scoreboard_showtracking 1` põe ao lado de cada espectador, entre parênteses, quem ele assiste: o KTX avisa por `//spi`; em demo não vem. Quem entrou com conta no servidor (`*auth` no userinfo) aparece com o nome da conta (`scr_scoreboard_login_names`), na cor de `scr_scoreboard_login_color` e com a marca `scr_scoreboard_login_indicator` na frente; as bandeiras de país do ezQuake não são desenhadas.
- **Sequências (`r_tracker_streaks`, 0 como no ezQuake; no menu, HUD):** frags seguidos sem morrer, com os nomes do ezQuake, avisados aos 5, 10, 15, 20, 50 e 100 e quando acabam (com quem acabou). Vale o que foi visto desde que se entrou. Os sons do ezQuake para isso não existem aqui.
- **Bandeiras (`r_tracker_flags`, 0 como no ezQuake; no menu, HUD):** no CTF, avisa quando nós, ou quem assistimos, pega, perde ou captura a bandeira, com a contagem. `readFlag` lê as frases do KTX e as mais comuns do `fragfile.dat`. Só testado com frases, sem uma partida de CTF.
- **Itens pegos na lista de frags** — `r_tracker_pickups 1` (padrão 0; Ajustes > HUD) acrescenta "jogador took item" em demos do KTX: armaduras, mega, Quad, Pent, Ring, RL e LG do mapa e as mochilas com arma. O nome fica verde se é do jogador acompanhado ou do time dele. O que a demo pulou não entra.
- **Números de dano (`scr_damage_floating`, 0 como no ezQuake; no menu, HUD):** o dano que causamos salta de quem foi atingido: verde direto, amarelo por explosão, vermelho em aliado. `scr_damage_scale` é o tamanho; `scr_damage_offset_ingame`/`_spectator`, a altura. `scr_damage_hitbeep` toca `dmg-notification.wav`, ou `misc/menu2.wav` se o arquivo não existir. A fonte é o servidor: em demos MVD, as mensagens escondidas (`SvcParser::readHidden`), para o jogador assistido; jogando, o `//ktx di` do KTX, que ele só manda fora da partida e a quem tem `setinfo di 1` (o cliente põe sozinho ao ligar a opção). O ezQuake some com o número na metade do 1,5 s; aqui ele se apaga aos poucos na outra metade.
- **Velocidade em demos MVD:** `show_speed`, o balanço da visão e a inclinação usam a velocidade calculada pelas posições (`walking`), pois a demo não traz velocidade; antes ficavam em zero.
- **Mais do ezQuake:** `r_tracker_row_spacing` (espaço a mais entre as linhas), `r_tracker_images_scale` (tamanho das armas), `r_tracker_inconsole` (1 escreve no console em vez da lista, 2 nos dois, 3 nos dois sem aparecer nos avisos do alto) com `r_tracker_string_inconsole_prefix`, `r_tracker_positive_enemy_suicide` (1 aqui: suicídio de inimigo é boa notícia; 0 inverte, como o padrão do ezQuake) e `r_tracker_positive_enemy_vs_enemy` ("" aqui, sem cor; 1 a cor boa, 0 a ruim).
- **`scr_coloredfrags`** (menu Interface): os nomes nas mensagens de morte. 1 = na cor da camisa de cada um, clareada quando é escura demais para ler; 2 = verde para o nosso lado, vermelho para o outro. `scr_coloredfrags_team` e `scr_coloredfrags_enemy` trocam essas cores ("RGB", cada dígito de 0 a 9). **`ignore_no_weapon`** e **`ignore_not_enough_ammo`** escondem esses avisos do servidor.
- **`con_fragmessages`:** 1 mostra a frase do servidor no console e na tela, 2 só no console, 0 em lugar nenhum.
- ponytail: a tabela está no código e o `fragfile.dat` não é lido, então mods com outras armas (TF) ficam só com a frase; sem `r_tracker_pickups` (os itens pegos, em demos MVD), `_frame_color` e `_x`/`_y` (o elemento `tracker` da HUD tem posição).

### Velocidades, foto, senha e rcon

- `cl_forwardspeed`, `cl_backspeed`, `cl_sidespeed`, `cl_upspeed` (400), `cl_yawspeed` (140) e `cl_pitchspeed` (150). Sem "sempre correr", a metade.
- **`screenshot [NOME]`** grava `qwnext/screenshots/NOME.png` em outra thread.
- **`password SENHA`** vale até fechar o jogo e nunca é gravada. Quando o servidor recusa por falta de senha, o console abre com `password ` já escrito, e o Enter conecta de novo no mesmo papel. Quem assiste manda a senha no campo `spectator`, como o MVDSV espera. **`rcon COMANDO`** usa `rcon_password`; a resposta sai no console. A senha não viaja: vai um SHA-1 dela com a hora e o comando, como o MVDSV exige por padrão (`sv_crypt_rcon`). `cl_crypt_rcon 0` manda em texto puro, para servidores antigos. A `rcon_password` fica em `qwnext.cfg`.

### exec e autoexec.cfg

`exec ARQUIVO` roda um `.cfg` na sintaxe do QWNext, linha por linha, com `;` separando comandos. O arquivo é procurado como foi dado, depois em `qw/`, `id1/` e na pasta base, com até 1 MiB e entra na fila de comandos como um alias. Na inicialização, antes do laço principal, o `autoexec.cfg` de `qw/` ou da pasta base roda sozinho. Configs do ezQuake continuam entrando pelo `importcfg`, que traduz os nomes.

### Gravar demo (record / stop)

`record NOME` grava `NOME.qwd` em `demo_dir` (padrão `qwnext/demos`) a partir daquele momento, também no meio do mapa; o nome vai sem pasta e sem extensão. `stop` fecha o arquivo.

- **Como começa no meio do mapa:** uma demo precisa começar no `svc_serverdata`, e um cliente já em jogo não consegue pedir o signon de novo. Por isso a sessão guarda os pacotes do signon do mapa atual (`signon_`). Ao gravar, ela escreve esses pacotes, depois mensagens feitas do estado do parser (serverinfo, jogadores, frags, stats, estilos de luz, pausa) e segue com os pacotes ao vivo (`Session::catchUp`).
- **Quando começa de fato:** ao gravar, o cliente para de pedir deltas; a demo começa no primeiro quadro que não depende de outro, cerca de um ping depois.
- **Limite:** entidades do CSQC que já existiam não são reenviadas; aparecem a partir da próxima atualização delas.
- **Teste:** `qwnext-spectate HOST --record ARQ --record-late [--play]` começa a gravar na metade da duração. As demos assim gravadas tocam até o fim no QWNext e no ezQuake.

### Partidas gravadas sozinhas (match tools)

`src/client/match.*` dá o tipo da partida e o nome dos arquivos; o quadro da partida (`matchFrame`) fica em `client.cpp`. O começo é a saída de `Standby`/`Countdown` no `status` do KTX, e o fim é o placar final (mais 4 s), a volta para `Standby`, a troca de mapa ou a desconexão.

- **`match_auto_record`:** 0 desligado, 1 grava e espera `match_save`, 2 guarda sempre. Uma partida interrompida só é guardada se passou de `match_auto_minlength` segundos.
- **`match_auto_sshot`** fotografa o placar final em `sshot_dir`; **`match_auto_logconsole`** salva o console da partida em `log_dir`; **`match_auto_spectating`** faz tudo isso também como espectador. `match_forcestart` começa na hora.
- **Nomes:** `match_format_duel`, `_2on2`, `_4on4` e os outros, com as mesmas letras do ezQuake (`%n %p %e %t %b %M %D %y %m %d`...), e `match_name_and/versus/on/nick/spec`. O nome pode ter pastas, mas nunca sai da pasta escolhida (`safeRelative`).
- **Diferenças:** não há Team Fortress nem corrida (`race`), e a demo é sempre `.qwd` (`demo_format` não é usado).

### Controle de demo: velocidade e pulos

- **`cl_demospeed N`** (0.1 a 16) multiplica o relógio da demo e volta a 1 a cada demo aberta.
- **`demo_jump +S`, `-S` ou `S`:** pula relativo ou para um tempo absoluto.
  - Para frente, roda o parser até o alvo em passos de 1 s.
  - Para trás, reabre o arquivo e corre até o alvo.
  - Depois do pulo, as partículas são zeradas e os sons pulados não tocam de uma vez (`soundSeen`).
- **Teclas durante a demo, se não tiverem bind:** setas direita e esquerda pulam 10 s; setas cima e baixo dobram ou dividem a velocidade; espaço continua pausando.

Testado em pub1b.qwd: +20 s levou de 0,4 a 20,4 s, e -15 s voltou para 6,1 s.

### Câmera de espectador (`cl_chasecam`)

Desligada por padrão. Na aba Jogador aparece como "Câmera de espectador". O valor é o contrário do ezQuake, onde 1 é a primeira pessoa e 0 a câmera atrás do jogador: o `importcfg` inverte.

- **Posição:** ao seguir alguém sem estar jogando, a câmera fica 100 unidades atrás do olhar e 16 acima.
- **Paredes:** um trace do hull 1 puxa a câmera para dentro quando ela bateria numa parede.
- **O que muda na cena:** o `buildScene(..., trackedBody)` passa a incluir o corpo de quem é seguido, e a arma na mão some.

Testado em pub1b.qwd: aparece o jogador "blaps" de costas, com a cor de camisa e calça dele.

### +zoom e ações novas nos Controles

- **`+zoom`:** enquanto a tecla está apertada, o fov vai para 50, e os nomes sobre os jogadores usam o mesmo fov.
- **Ações novas que dá para trocar de tecla em Controles:** zoom, placar, chat (T), chat do time (Y), nadar para cima e nadar para baixo.
- **Lista de ações:** jogo, console, captura, KTX (`ready`, `break`) e mensagens de time (`tp_msg*`). Clicar espera a tecla; Esc cancela e Backspace tira a tecla da ação (um bind vazio, que também cala a tecla padrão).
- **Qualquer comando:** o que se digita na busca dos Ajustes ganha a linha "Bind a key to this command", que o liga à próxima tecla.
- **Tab:** agora é um bind padrão (`+showscores`), então aparece na lista e pode ser trocado.

## Armas nas mãos dos outros (vwep)

Como no ezQuake, o servidor manda `//vwep vwplayer w_axe w_shot ...` e o impulso do usercmd em `svc_playerinfo` é o índice da arma; numa demo MVD vale o modelo do STAT_WEAPON. `buildScene` troca o corpo por `progs/vwplayer.mdl` e acrescenta a arma como outra entidade, com `holder` igual ao slot de quem a leva e o mesmo quadro. Sem o `vwplayer.mdl` nos arquivos, fica o corpo normal. `cl_novweps 1` ou `r_drawvweps 0` desligam. `testVwep` cobre a leitura e a cena.

## Chat: ignorar e gatilhos (`chatfilter.h`, `chatfilter.cpp`)

- **`ignore_qtv 1`** esconde o que diz quem assiste pela QTV; **`messagemodeqtvtogame`** abre o chat com `say_game`; **`cl_warnexec 0`** cala o aviso de `exec` sem arquivo. Um nome com prefixo de ajuste do ezQuake (`graphicsName`: `gl_`, `cl_`, `sb_`, `qtv_`...) que não existe aqui nunca é mandado ao servidor.
- **Ignorar:** `ignore NOME|USERID`, `unignore NOME|all`, `ignore_team TIME`, `unignore_team` e `ignorelist`; valem até fechar o jogo. `ignore_opponents 1` cala os adversários, `ignore_spec 1|2` os espectadores e `ignore_flood 1|2` a mesma linha repetida em `ignore_flood_duration` segundos (2 inclui o time). O time continua sendo ouvido, a não ser com `ignore_mode 1`.
- **Gatilhos:** `msg_trigger ALIAS "TEXTO" [-l NÍVEL]` roda o alias quando uma linha do servidor contém o texto. Níveis: 0 itens, 1 mortes, 2 avisos (padrão), 3 chat. Ficam salvos e vêm no `importcfg`. `tp_msgtriggers 0` desliga; os rulesets smackdown, smackdrive, qcon e thunderdome também, para quem joga. Só rodam aliases do jogador, nunca os do servidor, e um chat com um pedido `f_*` não dispara nada.

`testChatFilter` cobre os dois.

## Mouse (`mouse.h`, `mouse.cpp`)

`Mouse::step` junta o movimento do quadro e aplica `sensitivity`, `m_filter` e a aceleração do ezQuake (`m_accel`, `m_accel_type` 1 a 7, `m_accel_senscap` e os demais `m_accel_*`). A velocidade é medida pelo tempo desde o último relatório do mouse, até 10 ms, e não pelo quadro: assim a aceleração não muda com o fps. `testMouse` cobre os tipos.

### Taxa do mouse (`MouseRate`, `mouse_test`, `m_hz`)

Diz quantas leituras por segundo chegam de verdade. No Windows, o SDL lê o mouse numa thread própria de prioridade máxima, e cada leitura traz a hora em que chegou; isso não depende dos fps. Só vale com o mouse preso: com o menu aberto o Windows junta os movimentos, por isso o `mouse_test` o prende por 5 s.

- `add` conta em janelas de 100 ms; uma pausa acima de 12 ms começa outra. Só contam as janelas de movimento rápido (média de 2 pontos ou mais por leitura): devagar, o mouse não tem o que dizer em toda vez, e pareceria falha.
- `result` dá a taxa mais próxima da melhor janela (125 a 8000 Hz), quanto do tempo chegou a pelo menos 90% dela e a maior falha.
- `m_hz` é a taxa que o jogador configurou no mouse. **Não muda o mouse:** só o programa ou o firmware dele faz isso. Serve para o teste avisar quando chega menos.
- Falta conferir com um mouse de verdade de 4000 ou 8000 Hz; o teste unitário usa horários simulados.

## Museu (`gallery.h`, `gallery.cpp`)

O **Museum** (primeiro cartão da Home, `map museum`, ou Settings > Map and models) é onde se escolhe o visual do jogo andando. É uma nave reta com quatro salas de cada lado e três painéis em cada sala: machado e shotguns, nailguns e granadas, foguetes e raio, projéteis à esquerda de quem entra; armaduras e poderes, vida, munição, jogadores e chaves à direita. Atrás da entrada fica o terraço com os alvos.

**As colunas vêm sempre na mesma ordem**: Classic, Remaster, nQuake, camQuake e QWNext (`kColumns`, `linesOf`). Visual que nenhuma peça do painel tem não ocupa coluna, e as outras ficam juntas no meio; se só uma fileira não o tem, o lugar dela fica vazio. As skins do arsenal (até `kGallerySkins` por arma) têm uma linha própria, nas últimas colunas; no painel do jogador ficam o Clássico e os nossos corpos: o homem das outras coleções é o mesmo do Quake. Peça que a coleção não tem repetiria outra (`Gallery::same`) e não é pendurada. As caixas de vida e munição de nQuake, camQuake e Remaster são só texturas: no museu cada caixa entra no mundo uma vez por coleção (`maps/b_bh25.bsp|4`, `|5`, `|6`, `WorldTexture::look`). Sem `maps/museum.bsp` (o pacote sem arte), o menu não o oferece.

**Os nomes são placas na parede** (`gallerySigns`, `GalleryPlate`, `SceneEntity::plate`, `Assets::plate`, `platePicture` em `ui/font`): a da sala em cima da porta, a do painel acima da moldura, as das colunas na moldura e a de cada skin ao lado dela. São feitas pelo cliente, no idioma do menu e com o que está instalado. Na tela só há uma linha, embaixo, com o nome da peça na mira. O lado da placa da porta vem do sinal de y: a nave corre ao longo de x.

- **Escolher é atirar**: o tiro sai de verdade e a peça que ele encontra passa a ser usada, de qualquer distância, desde que não haja parede no caminho (`galleryAim` e `Collision::traceLine`). Não há painel na tela nem tecla própria. A peça na mira cresce um pouco e ganha contorno branco; a que está em uso tem contorno laranja. As caixas fazem parte do mundo, que não tem contorno: `Assets::crate` lê o tamanho de cada uma e desenha só o contorno de uma caixa igual (`DrawEntity::hull`). **Atirar na arma do chão ou na da mão troca a arma inteira** (`g_`, `v_` e `w_`); pelo console, `model_art` ainda muda uma só. Segurar o ataque escolhe só uma.
- O comando de cada peça vem de `galleryCommand`: **`model_art MODELO quake|faithful|nquake|camquake|remastered|off`** (por exemplo `model_art s_spike remastered`), acima de `r_newart_*`; `weapon_skin ARMA SKIN` para as skins; `r_shaftlook` para o relâmpago; `r_playermodel` para os corpos de `progs/players`. A arma na mão leva junto a que os outros seguram (`w_`). `model_art off` esquece todas. Nada é gravado na cfg até o jogador salvar, e o jogo lembra disso na primeira troca. As regras do servidor continuam valendo para o corpo do jogador e a mochila.
- Uma skin com `frags` no `skin.txt` que ainda não foi liberada aparece com quantos faltam. As nossas vêm todas liberadas. A Modern Gold saiu: `findSkins` a ignora nos pacotes que ainda a trazem e uma cfg que a usava passa para a Modern.
- **Trocar só modelos não recarrega o mapa** (`Assets::wear`), no museu e em qualquer outro: os modelos que mudaram são esquecidos e voltam no quadro seguinte. Caixas de vida e munição fazem parte do mundo; fora do museu, mudar uma delas ainda recarrega. `Assets::lookOf` diz qual visual um modelo tem agora.
- O mapa diz onde ficam os painéis: `info_null` com `rack` (o nome em `racks()`, a origem no pé do painel, `angle` para onde ele olha) ou `area` (a entrada da sala). `galleryPlaces` lê isso do BSP. As fileiras ficam a 40, 104 e 168 unidades do chão, com um sexto da largura do painel por peça: Quake, remodelado e novo numa, as skins do arsenal na de baixo. Um painel de uma ou duas fileiras deixa a de baixo vazia. À frente do painel é preciso haver 416 x 110 x 216 livres. `check()` do gerador também confere que se sai do terraço dos alvos.
- `SceneEntity::hang` pendura: com o meio do modelo no lugar e do tamanho que cabe, igual nos três lados (`DrawEntity::size`; até 01/01/2027 usava `length`, que só estica o comprimento, e os anéis saíam achatados). No museu tudo menos o jogador gira junto, uma volta em 8 s (`turns`, `turned`), a 60 unidades da parede; as armas partem de lado (`sideways`). Nas armas de mão do Quake, `dropFlash` tira o clarão do tiro, que fica escondido atrás da arma.
- `SceneEntity::art` diz qual versão desenhar, sem depender dos ajustes: `kArtQuake`, `kArtRemaster`, `kArtNew` e `kArtSkin + n`; `kArtDefault` segue os ajustes. Em `Assets` cada versão tem a própria chave (`modelo|versão`) e é lida pelas mesmas threads do mapa.
- O jogador do museu mostra cada uma das oito armas nas mãos por 3 s, fica parado 6 s e depois passa por todos os 143 quadros.
- O mapa é nosso, gerado por `python tools/museum_map.py PASTA`, e vai no pacote completo (é grande demais para o repositório) em `qwnext/maps`, com as texturas em `qwnext/textures/museum` e o céu em `qwnext/env`. O servidor local usa o mesmo arquivo; ele não conhece os modelos, que o cliente acrescenta à cena. As chaves com que o KTX marca os pontos de nascimento não são desenhadas ali.
- A chave `wide` de cada painel no mapa diz a largura das quatro colunas (480; sem ela, 400, como no mapa antigo). `museum_map.py` recusa o mapa se algo entra no espaço das peças.
- **Só entra no quadro a peça que se pode ver da sala** (`Gallery::sight`, a lista de visibilidade do próprio mapa, `qw::Sight` em `world/bsp`; só BSP2, e sem a lista tudo aparece). As peças e as placas são montadas uma vez por mapa, não a cada quadro. Em 01/01/2027, 1920x1080, RX 6800 XT: de cerca de 620 para 1130 a 1210 fps, com a mesma imagem em três vistas. Em qualquer mapa, `renderer.cpp` (`outside`) não desenha o modelo cuja caixa está toda fora da tela; na demo do benchmark isso não mudou o fps.
- No museu `gl_modulate` e o contorno do mundo (`gl_outline 2`) não valem: a luz do mapa é feita para mostrar as peças. O resto da imagem segue a cfg.
- Para incluir um item novo, basta uma linha em `racks()` e o painel no mapa. `testGallery` cobre a leitura do mapa, os lugares, a mira e os comandos.

## Quem aparece na tela dividida (`pickViews` em `director.cpp`)

Recebe quem é seguido e quantas vistas há ao lado. Quem já tem vista fica com ela; seguir alguém que já aparece troca os dois de lugar; uma vista livre vai para o time menos mostrado e, nele, para quem tem mais frags. Coberto por `testPickViews`.

## Câmera automática (`director.h`, `director.cpp`)

`autotrack [0|1]` deixa o cliente escolher quem seguir, em demos e ao vivo. `Director::pick` dá uma nota a cada jogador quatro vezes por segundo: vida mais armadura, RL ou LG, Quad e Pentagrama, dano sofrido nos últimos 2 s e frags nos últimos 5 s. Um corte dura pelo menos 4 s e precisa de vantagem clara; quando o seguido morre, a troca espera 1,5 s para mostrar a morte. Escolher alguém (`track`, clique na página) desliga o automático. Ao vivo os dados vêm do `//tinfo` do KTX; sem ele, só os frags contam. `testDirector` confere as regras.

Sangue (`r_blood`, 0 a 3, padrão 1): quantas gotas e quanta névoa saem de cada acerto em alguém, com `r_particles 2`. A quantidade segue o dano que o servidor manda no `TE_BLOOD`.

Movimento da tela (`viewkick.h`, nomes e contas do ezQuake): `cl_rollangle`, `cl_rollspeed` e `cl_rollalpha` inclinam a vista ao andar de lado; `v_kicktime`, `v_kickroll` e `v_kickpitch` dão o tranco ao levar dano, para o lado de onde ele veio; `v_gunkick 1` dá o coice do tiro; `v_viewheight` (-7 a 4) troca o balanço por uma altura fixa. Tudo desligado por padrão, como no ezQuake. Só muda o que se vê: o ângulo enviado ao servidor continua o mesmo. Num ruleset diferente de `default`, a inclinação para em 5 graus. ponytail: numa demo MVD o dano e os tiros não mexem a vista.

### Raio e arma como no ezQuake

- **`r_shaftalpha`** (0,25 a 1): opacidade do raio da LG. O raio nunca some: menos que 0,25 vira 0,25, e 0 é raio sólido, como no ezQuake (`boltAlpha`). Antes, uma cfg do unezQuake com `r_shaftalpha "0"` deixava o raio invisível aqui. Abaixo de 1 o renderer desenha o modelo depois de tudo que é sólido, misturado e sem escrever profundidade (`DrawEntity::alpha`).
- **`r_shaftglow`** (0 a 1; 0.3): brilho do raio com bloom. Diminui a luz extra do modelo (`DrawEntity::glow`), a luz que ele joga na parede e o clarão do impacto. Com 1 o raio perto da mira vira uma faixa branca. No menu: Effects, "Glow of the lightning gun".
- **`r_viewmodellastfired 1`**: nas demos mostra a última arma que o jogador atirou, e não a que está na mão.

## Aliases gráficos do ezQuake

Aliases como `eyecandy` e `originalquake` usam nomes do ezQuake. Os que têm um igual aqui são traduzidos (`kSameHere`): `gl_externaltextures_world` (`r_newart_world`), `gl_loadlitfiles` (`r_colorlights`), `gl_anisotropy`, `gl_part_explosions|trails|gunshots|blood|telesplash` e `gl_lightning` (`fx_*`). Ligar algo que já está ligado não troca o visual escolhido.

Os demais nomes `gl_`, `vid_`, `r_`, `scr_`, `hud_`, `con_`, `sys_` e `cl_` que não existem aqui (`graphicsName`) são ignorados em silêncio. Antes iam para o servidor como comando, e um alias mandava uns vinte de uma vez, o que conta como flood.

## Hardware e fps enviados com permissão (`src/client/share.{h,cpp}`)

`Sharing` guarda a resposta do jogador e faz os envios; `SpeedMeter` conta os quadros do jogo em 2000 faixas de 0,05 ms, sem pedir memória. Nada sai antes de um "Enviar" na Home. O trecho é enviado depois de pelo menos 1 minuto jogado, quando o menu abre ou o mapa muda, por outra linha. Vão: versão, sistema, processador, placa, memória, resolução, escala, gráficos, mapa, limite de fps, vsync, segundos, fps e 1% low.

A resposta e o identificador sorteado ficam em `share.txt`, na pasta da sessão da QWLeague, e não na cfg: uma cfg é passada a outros, e a permissão não. Ajustes > Interface: "Ajudar com meu hardware e fps" e "Apagar o que já enviei". Comandos: `share [0|1]`, `share_forget`. Se não der para apagar na hora, o identificador fica guardado para tentar de novo.

Sem endereço em `QWNEXT_CLOUD` nada disso aparece. O serviço está em `cloud/`. Testes: `testShare` e `cloud/test.mjs`.
