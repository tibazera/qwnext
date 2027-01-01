# Arte nova (`tools/art`)

Como as texturas do QWNext são feitas. O carregador que as mostra no jogo está em `client.md`, "Arte nova".

## Regra

A arte é nossa. O gerador de imagens nunca recebe uma textura da id Software: recebe uma descrição em palavras e, quando a posição de rebites e chapas importa, uma guia plana desenhada por nós a partir das medidas. Do original só se aproveitam o nome, o tamanho, essas medidas e a cor média.

## Passos

1. **Inventário:** `python tools/art/inventory.py ID1 SAIDA dm3 [mapas]` lista as texturas por área visível (`inventory.csv`) e monta folhas para olhar. No dm3 são 57; em dm2, dm3, dm4 e dm6 juntos, 104.
2. **Geração:** Codex, modelo `gpt-6.3-astra` com esforço `low` (decisão do usuário), uma imagem por textura, de 1254x1254.
3. **Acabamento:** `python tools/art/finish.py ID1 BRUTO PRONTO dm3` faz as bordas opostas se encontrarem, puxa a cor média 80% na direção da original, para o mapa manter o clima, e grava `textures/NOME.jpg` com o lado maior em 1024. Os frisos (`tech04_*`) são tiras cortadas de outra textura nossa, listadas em `BRUTO/trims.txt`. Lâmpadas ficam em `BRUTO/glow.txt` e saem em `NOME_luma.jpg`, para brilharem sozinhas.
4. **Conferência:** cada ponto de nascimento do mapa, arte do Quake contra a nossa, no `qwnext-view --newart all`.

## Texturas compostas por programa

`python tools/art/compose.py PRONTAS SAIDA [NOME...]` monta texturas inteiras sem gerador de imagens: pedra, tijolo, chapa, madeira, frisos e rebites são contas (altura, luz e cor), e o grão vem de texturas nossas já prontas em `PRONTAS`. Da textura do jogo entram só nome, tamanho e a disposição medida. A saída passa pelo `finish.py` como qualquer outra. Os caixotes levam a letra N, nossa.

- **steam, thor, sabbath, qube, cpm3a, cpm3qw, efdm8, fmc, spitfire e dmm4_1** (69 texturas em `compose.py`, a maioria concreto e pedra em várias cores): cobertura 95,2, 90,3, 94,8, 88,8, 59,2, 89,0, 83,5, 47,5, 51,3 e 97,7%. Os seis primeiros, menos cpm3qw, e o efdm8 foram vistos com `qwnext-view --newart world`. Dos 130 mapas do ezQuake do autor, uns 25 ainda estão abaixo de 60%, quase todos pouco jogados: slide*, ztrain, anwalk2, schduel, four e outros.
- **hoppa2, shine, spitfire, tridm3, qtdm3, leaks, fmc e boom** (47 texturas em `compose.py`): cobertura 94,3, 98,4, 76,7, 83,0, 47,6, 85,6, 80,2 e 73,0%; um ponto de cada um foi visto com `qwnext-view --newart world`. O que falta no qtdm3 (`black`) e no catalyst (45,5%: `solid_gray_m`, `solid_gray_dd`) é quase todo cor chapada de 16x16, que fica como está.
- **cpm3a e boom** (mais 23 texturas em `compose.py`): 94,9 e 95,3%. Os emblemas são nossos; as lâmpadas de `tech_wall_22` e `e8trimlight2_bl` têm brilho próprio (`glow.txt`, limite 50).
- **Mapas pouco jogados** (mais 42 texturas em `compose.py`): ll_flat, speed e oldcrat 100%, slide1 96,7, slide7 94,5, slide3 e ztricks 92,9, maphub_v1 84,6, end2 64,5, mvdsv-kg 60,8, del1 59,1, ukpak2 56,4, chute 55,1, way2ez 50,6%.
- **Mapas pouco jogados, mais 57** (hippos, pkeg, zed2, schduel, anwalk2, hohoho2, mvdsv-kg, sacredb1, doomed, way2ez2 e outros) — `stone_blck2_t7`, `so_dirt4`, `meee`, `stone_blck_7`, `stone_blck_t7`, `rocks21_1`, `stn_c05_snow3b`, `j_metpan04`, `cliff_27_sand2`, `florr2_5`, `rtnick2c`, `klabt0`, `101`, `so_s4b`, `stn_c08_blk1`, `red20`, `mt_sr_mp1a`, `br05d`, `bs08r2_`, `e1u1wgrate1_4`, `grn_flr_flr`, `072`, `fgsfloofgsflo_2`, `stone_blck2_c3`, `br05b`, `floor1`, `so_v12_o`, `z2_lamp`, `ceiling2`, `fgsfloor`, `woodc1_fdark03`, `stn_w07_snow4b`, `wall01`, `so_chess`, `palmet3_1`, `wall02`, `aardfflrbr256_2`, `woodf`, `073`, `148`, `br07`, `163`, `so_s8b`, `stone_blck2_14`, `wall06`, `stn_f10_gry2b`, `j_brickw01p`, `red01`, `so_s7d`, `so_s3b`, `q1metal7_98a`, `red18`, `flr04c`, `pl-rng_l1_88`, `c1`, `c2`, `c4`. Cores lisas (`c-black`, `c-red`, `c-blue`, `ceil1_28`, `killblock`) ficam como estão.
- **Mais 45** (q3dm6ish, lady, four, vaporize_beta103, doomed, sacredb1, nacmidair, toxicity_test2, chute e outros) — `j0`, `j_brick01`, `so_v12_q`, `jr32`, `158`, `aardfflrwv32_1`, `aardograss_1`, `114`, `techflat1_blk1`, `tunl3_4`, `a_1`, `fgswallpanel_6`, `stn_f01c_blk1`, `stone_blck_c2`, `fgsmetal2`, `tunl2_1`, `fgsfloortrimtop`, `stone_blck_5`, `stn_f07_blk2`, `z05`, `wall60wal`, `red15`, `wall08`, `techflr1_brwn1`, `floor03`, `mt_pv_m16bb`, `techtrim2_grey1`, `j_plaster01`, `newstuc9`, `goopq1metal798d`, `flr04b`, `j_brick01p`, `grip1`, `mtl_rst5`, `kmalmet12`, `groundsm_blck01`, `e1u2pillar1_2`, `wl12st1`, `brck1`, `flr2_l1_1`, `metalbridge06c`, `exmetalrib01_s`, `mplate_blt1`, `aardmtile64_1r`, `aardmmet32_1`. Cobertura agora: ukpak2 96,5, mvdsv-kg 94,4, axe 93, del1 91, vaporize_beta103 90,4, q3dm6ish 87,6, hippos 85,2, pkeg 82,9, end2 82,4, anwalk2 80,1, nacmidair 78,7, chute 75,7, hohoho2 75,5, schlossdmm4 74, zed2 70,8, doomed 68,4, schduel 67,2, toxicity_test2 63,7, lady 56, four 54,3, ht_almostlost 52,3%. Abaixo de metade: way2ez2 (cores lisas) e sacredb1 (41,4%).
- **Mais 49** — `sacredb1` (32, na pasta `textures/sacredb1/`, porque nomes como `wall03` e `wood01` podem ser outra figura em outro mapa; 41% para 97%) e `anwalk`/`anwalk2` (17; 80% para 94%): vitrais, arcos, pisos em leque, cascas de árvore. As cinco com `{` são só o material: os furos vêm da figura do próprio mapa, e o `finish.py` não conta o rosa deles na cor média. As cruzes, o leão e as figuras dos nichos viraram desenhos nossos (losango, roda com argola). Folhas que o mapa corta em pedaços (`stone_blck2_t11`, `win_rnbw1_01`, `woodc3_pred01`) continuam as originais.
`python tools/art/coverage.py BASEDIR [MAPA...]` diz quanto da área visível de cada mapa tem textura nossa e o que mais falta. As 74 primeiras compostas levaram o e1m2 de 0,4% para 97,6%, dm5 de 12% para 99%, dm1 de 50% para 97%, aerowalk de 57% para 91%, e2m2, e3m7, end e start para mais de 95%. As 69 de monsoon, subterfuge e cmt3 levaram os três de 0%, 1,8% e 20,8% para 98,5%, 98,8% e 99,2%; os emblemas que esses mapas têm na parede viram o nosso, e os pentagramas e a caveira do cmt3 ainda são os originais. Mais 67 levaram kjdm7 de 12% para 99,5%, katt de 3% para 99%, skull de 0,2% para 95% e shifter de 22% para 87%. Outras 45 levaram shifter a 98,7% e obsidian de 17% para 84,7%; a `*lavahell` do obsidian é uma cópia da nossa `#lava1`. Mais 51, cada uma na pasta do próprio mapa porque os nomes são genéricos (`brick1`, `trm`): rwild 98,9%, travelert6 98,2%, toxicity 84,4%, cpm1qw 83,4% e catalyst 45,5% (o resto do catalyst são cores lisas, que ficam como estão). Por fim, 36 para qobblestone (de 7% para 89,4%) e cmt1b (de 0 para 88,6%). Ficam no original os vitrais, a porta, a árvore e as plantas do qobblestone e peças pequenas dos dois. Mais 56 levaram os mapas de duelo nova (de 23% para 98,1%), metron (de 3% para 98,2%), ultrav (de 1% para 98,6%) e pkeg1 (de 70% para 98,5%), e de carona outpost a 90%; os hieróglifos viram sinais nossos, sem significado, e a caveira do pkeg1 vira um sol. Outras 58 levaram q3dm6qw a 95,9%, a2 a 98%, debello a 95,2%, pocket a 89,2% (a árvore continua a original) e começaram hate, genocide e dad2; as caveiras do friso do genocide viram válvulas de cobre. Mais 62 levaram anwalk de 1% para 75,7% (quase todo o resto é uma face que o próprio arquivo do mapa deixa sem imagem), vdm3v3 de 67% para 97,9%, ztndm1 a 100% e hate, genocide e dad2 a 92,4%, 97,1% e 93,3%. Textura sem nome no BSP (kjdm7, aerowalk) atende por `textures/MAPA/unnamed_N`, N = lugar dela no arquivo, no jogo e nas ferramentas; com isso o aerowalk foi de 91% para 99%. Os nomes que são só números (skull) ficam na pasta do mapa, porque outros mapas usam os mesmos.

**`tools/art/seams.py BASE SAIDA MAPA...`** mostra onde as texturas nossas não encaixam como as do Quake: compara, nos dois conjuntos, as duas bordas de cada par de faces vizinhas do mesmo plano e a emenda da textura com ela mesma. `lines` alto é desenho que não continua (o que mais aparece); `tone` é salto de cor e dá alarme falso quando a emenda cai num rejunte. Cada linha traz o lugar e o ângulo para olhar com `qwnext-view`.

**`tools/art/skin_guide.py` e `tools/art/skin_fit.py`** fazem a coleção Remaster: peles novas para os modelos do jogo, no mesmo recorte. O primeiro desenha a guia de cada pele (áreas de cor sem detalhe, peças soltas no preto); a pintura é feita sobre ela; o segundo alinha a pintura com a guia, leva as bordas para fora do recorte (sem risco preto na emenda), iguala o brilho ao da original e separa o que brilha (`_luma`) e as cores do time (`_shirt`, `_pants`). `armor:1@armor:0` tinge a pintura de uma com as cores da outra: armaduras, chaves de prata e quadros animados. Abaixo de 97% em `layout`, a pintura mexeu em alguma peça e deve ser refeita. Precisam de `opencv-python-headless`. A guia é material de trabalho e não vai nos pacotes.

**`tools/art/family.py BASE PECAS SAIDA`** monta as texturas que andam juntas a partir de uma parede só. As peças são paredes inteiras (que ele faz repetir sem emenda) e ornamentos soltos sobre magenta; janela, rosácea, cornija e pedras de canto são compostas sobre a parede onde ficam, na mesma posição e cor. Serve quando o mapa alinha as vizinhas, o que se confere com `seams.py`. Hoje cobre a pedra do schloss e do skull, os painéis `techwall2`, `techflr2` e `techtrim3`, os consoles `tech05_2` a `tech12_1`, duas paredes de cmt1b e phantombase e a base do metron e do tron (`BASE`: concretos `conc_c01_`, `conc_w07_` e `conc_f02_`, painéis `twall3sm_`, `techpnl_` e `techwall1_`, piso `techflr5_`, reboco `stone_pink_c2`), em que uma peça em cinza serve todas as cores da textura, em qualquer mapa: a cor vem da média da original; um nome de família no fim refaz só ela.

## Estilo

Metal, pedra e cabos com aparência real, envelhecidos e foscos; vista plana e de frente, luz só de cima e suave, sem sombra projetada; mesma disposição de chapas e rebites do original, para paredes vizinhas casarem.

## Limites atuais

- As imagens vêm com 1254 pixels; 4K de verdade depende de gerar por partes ou de detalhe procedural.
- Só cor: relevo e brilho ainda não existem no renderizador.

## Armas

Piloto: lança-foguetes (`v_rock2`), feito pelo Codex com um script do Blender 5.2, sem interface.

- **Medidas:** do modelo original só saem o tamanho de cada peça e o movimento dela em cada quadro (uma rotação e uma translação). A malha original não é entregue ao Codex. Assim a arma nova fica no mesmo lugar e recua igual.
- **Pintura:** duas fotos de metal geradas por imagem, projetadas no modelo, mais desgaste e sujeira por fórmula. A luz é gravada na pintura, porque o renderizador ilumina o modelo por igual. Skin de 4096x4096; peças que brilham vão em `_luma`.
- **Tom:** no jogo a pintura aparece bem mais clara que na prévia. A média final ficou em 24 de 255.
- **Arquivos do jogo:** `progs/v_rock2.md3`, `textures/models/v_rock2_0.png` e `textures/models/v_rock2_0_luma.png`.

Estado em 24/12/2026: as texturas do dm3 completas (só o céu é o original), a maior parte das de dm2, dm4, dm6, ztndm3, phantombase e schloss, e as oito armas (`v_axe`, `v_shot`, `v_shot2`, `v_nail`, `v_nail2`, `v_rock`, `v_rock2`, `v_light`). Imagens brutas, scripts do Blender e arquivos prontos ficam em uma pasta `qwnext-arte`, ao lado do repositório, fora do repositório. O estilo fiel foi aprovado; a arte não é coberta pela licença do código.

**Jogador (Ranger), 26/12/2026:** corpo novo, esculpido por código como campo de distância (`modelos/ranger3.py`) e fiel à pele original: capacete em caixa com respiros e fendas vermelhas, rosto à mostra, fechos no peito, protetores ranhurados nas coxas. `modelos/ranger3.sh 2048` refaz tudo: malha fina, malha de jogo (15.934 triângulos com lança-foguetes e machado), pele de 2048 pintada direto da escultura, camadas `_shirt` e `_pants` e os 143 quadros. O corpo é simétrico: só metade é modelada. Esqueleto e animação são os do modelo de Chereptor (`docs/CREDITS-ranger.txt`), o usuário confirmou que pode ser redistribuído com crédito ao autor. Custo medido numa demo 4on4 em 1920x1080: 3037 fps, contra 3096 do corpo anterior.

## Resolução

- **Tamanho:** o gerador entrega 1254x1254. O `finish.py` grava em 2048 (lado maior), devolve a nitidez que a ampliação tira e soma um grão fino que se repete junto com a textura. O detalhe extra de perto é esse grão, não desenho novo.
- **Custo:** cerca de 120 MB em disco para o dm3. No timedemo a 1920x1080, com a arte nova: 1780 e 1879 fps sem MSAA, 1335 e 1371 com MSAA 8x. Com a arte do Quake, sem MSAA: 1984 e 1893.
- **Conferir sempre com `renderscale 100`:** as capturas de 24/12/2026 anteriores a esta seção foram feitas a 60% e parecem mais borradas que o jogo.

## Logo

O Q é o nosso Quad (anel azul com quatro luzes e um cristal na perna) e a palavra é NEXT, na fonte dos títulos do menu. Ideia do usuário, 26/12/2026; substitui o "Rocket jump" de 24/12.

- **No menu o Q é o modelo de verdade, girando** (`Figure` com `model = "quaddama"`): passa rápido pelo perfil, onde vira um risco, e devagar de frente (`logoTurn`). `menu_logo` 1 gira (padrão), 2 parado, 0 desenho plano. Sem `progs/quaddama.md3` e `textures/models/quaddama_0`, que ficam fora do repositório, aparece o plano.
- `python tools/art/logo.py` refaz `ui/logo.svg` (o Q) e `src/app/qwnext.ico` (programa, janela e atalho; até 32 px sem detalhes).
- `ui/logo.png` (1010x205) é o nome completo, usado em todos os temas e no README. `ui/logo-next.png` é o mesmo sem o Q: o nosso Quad gira no lugar dele (`menu_logo`). Quem trocar um refaz o outro; a proporção está em `Screens::logoBox`.
- **Ícones do menu:** a folha com 16 está em `qwnext-arte/logo/icones_ui.png`; ainda não entrou no cliente.

## Mapas da comunidade

Texturas dos mapas da id e do ztndm3 ficam em `textures/`. Os mapas que usam nomes próprios ou repetidos ficam em `textures/MAPA/` (`textures/schloss/110.jpg`, `textures/phantombase/110.jpg`), que o jogo procura primeiro. O `finish.py` aceita qualquer pasta com `*.pak` e `maps/*.bsp` como raiz. As regras são as mesmas: o gerador recebe só palavras e texturas nossas, nunca as do mapa; logotipos e símbolos do original viram desenhos neutros nossos.

Só ponha em `glow.txt` o que brilha no escuro no original. As cruzes do dm4 (`light3_7`) e a janela do ztndm3 (`window1_3`) parecem lâmpadas, mas só refletem a luz do mapa.

## Arte do HUD de placas (25/12/2026)

- **Ícones:** renderizados dos nossos modelos atuais (armaduras, quad, pentagrama e machado novos) por `modelos/icones_hud.py`. As armas vêm dos modelos fiéis (`modelos/saida_fiel`): lança-foguetes, lança-granadas, super nailgun e raio já existiam; escopeta, super escopeta e nailgun foram feitas agora (`fiel_sg.py`, `fiel_g_shot.py`, `fiel_g_nail.py`), com o mesmo ferro, bronze e madeira. `icones_fim.py` recorta e instala em `textures/hud`.
- **Placas:** `modelos/painel_hud_quake.py`, ferro escuro com moldura de bronze gasto, no lugar do aço liso. A versão anterior está em `arquivo/hud_antes`.

## Várias texturas para o mesmo mapa (`texturepack`)

O jogador guarda quantos conjuntos quiser, lado a lado, sem um passar por cima do outro:

```
qwnext/textures/packs/dm3/neon/        só no dm3
qwnext/textures/packs/dm3/classica hd/
qwnext/textures/packs/all/limpa/       em qualquer mapa
```

Dentro da pasta, cada imagem (`.png`, `.tga` ou `.jpg`) tem o nome da textura no mapa; `*lava1` vira `#lava1`, e `NOME_luma` é o brilho. O menu mostra só o nome. No Linux, use nomes em minúsculas. Também vale dentro de `.pak` e `.pk3`.

**Menu:** Mapa e modelos, "Extra textures, on every map" e, com um mapa carregado, "Extra textures: dm3". A escolha geral usa a pasta de mesmo nome de cada mapa ou a de `packs/all`; "Look again" acha pastas novas sem reiniciar. **Console:** `texturepack NOME|off|default [MAPA|all]`, `texturepack` lista. Fica salvo em `r_texturepack_MAPA` e `r_texturepack_all`; o do mapa vence.

O que o conjunto não tem vem da escolha normal (`r_newart_world`), inclusive a original do Quake. Trocar carrega o mapa de novo, sem sair do servidor.

## Catálogo: o que temos e o que falta

`python tools/art/catalog.py PASTA_DO_JOGO SAIDA` refaz, em 20 segundos, folhas lado a lado com Classic, Remaster, nQuake, camQuake e QWNext: `weapons.jpg` (armas, projéteis, itens e caixas), `others.jpg` (monstros, pedaços, tochas), `hud.jpg` (as figuras da barra), `rest.jpg` (Rangers, céus, charsets, HUDs da comunidade) e `maps.jpg` (quanto de cada mapa do Quake tem arte nova). O que falta aparece em vermelho e em `missing.txt`. As folhas mostram a arte original da id: ficam em `qwnext-arte/catalogo`, nunca no repositório nem nos pacotes. Com um terceiro argumento (`docs/inventario.md`) grava também a lista em palavras, que fica no repositório. `mdl_view.py` desenha `.mdl` e `.md3` sem abrir o jogo.

## Céu, charset e barra remaster

- `sky_from.py PANORAMA NOME SAIDA`: um panorama pintado vira as seis imagens do `r_skyname`.
- `charset_hd.py ENTRADA SAIDA`: redesenha um charset com o dobro do tamanho, contorno por igual e luz suave. `ui/charsets/21_remaster.png` saiu daqui.
- **HUD Remaster:** figuras em `textures/hud_remaster`, montadas por `qwnext-arte/hud_fiel/monta.py`. Rostos, números, itens e barras foram repintados pelo Codex; as armas são os modelos da Remaster vistos de lado.
