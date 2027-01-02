# Módulo `ui`: fonte, HUD e menu (M2 A5)

O código fica em `src/ui/`. Entra na biblioteca `qwrender` e não depende de SDL. Por decisão do D13, a interface é moderna e não reaproveita o menu clássico do Quake.

## Por que ainda não é RmlUi

O M2-D3 escolheu o RmlUi. Quando fui fazer o download da biblioteca (FetchContent), a ação foi bloqueada nesta sessão. Para o piloto, a interface foi feita direto sobre o overlay 2D do renderizador (veja `render.md`). Esse overlay segue o modelo de dados do `RenderInterface` do RmlUi 6.x: triângulos com posição, cor RGBA8 pré-multiplicada e UV, uma textura por draw, translação e scissor. Por isso, quando o RmlUi entrar, o backend Vulkan dele vai só traduzir chamadas para `Overlay`. As telas abaixo podem ser reescritas em RML/RCSS sem mexer no renderizador.

## `font.{h,cpp}`: `Font`

- O FreeType rasteriza os glifos Latin-1 (32–126 e 160–255) de um TTF, em um tamanho só, num atlas de 512 px de largura. O empacotamento é em prateleiras, com 1 px de folga entre glifos.
- O atlas é branco pré-multiplicado pela cobertura do glifo. Ele vira uma textura de overlay (`createOverlayTexture`).
- `draw()` gera um quad por glifo e junta draws seguidos que usam a mesma textura.
- `latin1()` converte UTF-8 para Latin-1. Tudo acima de U+00FF, e qualquer sequência malformada, vira `?`. Os acentos do português funcionam.
- `defaultFontPath()` procura DejaVu Sans no Linux e Segoe UI ou Arial no Windows. O cliente aceita `--font` para escolher outra.
- No MinGW, o FreeType é ligado estaticamente via pkg-config, junto com os codecs que ele puxa. O `.exe` depende só de DLLs do sistema e de `vulkan-1.dll`.

## `hud.{h,cpp}`: barra inferior

`buildHud(overlay, font, HudState, w, h)` desenha uma faixa escura no rodapé, com uma linha de destaque azul. Da esquerda para a direita:
- selo de estado (`rodando`, `pausado`, `fim`, `conectando`, `ao vivo`);
- origem (`demo arquivo.qwd` ou `live host:porta`);
- `seguindo <nome>`, centralizado;
- mapa e relógio da demo, à direita.

`overlayRect()` é a primitiva de retângulo e usa a textura 0, que é branca.

## `menu.{h,cpp}`: `Menu`

O menu é um painel central com:
- um campo de texto, onde se digita `host:porta` ou o caminho de uma `.qwd`;
- uma linha de aviso, que mostra o último erro;
- os botões "Abrir / conectar", "Voltar" (só quando há uma origem aberta) e "Sair".

O cliente repassa ao menu o texto digitado, o Backspace, o Enter, o movimento do mouse (hover) e os cliques. Em troca, o menu devolve uma `Action`. As coordenadas são em pixels: o cliente converte pontos da janela para pixels por causa de HiDPI.

## Teste

- `qwnext-view --hud` e `--menu` desenham a interface na captura offscreen, com validação limpa.
- O `--selftest` do `qwnext` abre e fecha o menu com uma origem rodando.
- Ainda não há verificação por região dos pixels da interface. Ela entra junto com o A6.

## RmlUi 6.3 (D3, aprovado em 2026-12-18)

O menu, a lista de servidores, as configurações, o placar e o HUD passam a ser documentos RML/RCSS do RmlUi 6.3. A referência de arquitetura é a prova de conceito vkQuake-RmlUi. Usamos as ideias dela (documentos persistentes, data model sincronizado uma vez por quadro, pilha de menus, HUD dividido em vários documentos), sem copiar código.

- **Dependência:**
  - FetchContent fixado por versão e SHA-256 do arquivo da release (`CMakeLists.txt`);
  - compilado estático, com o motor de fontes FreeType;
  - sem Lua e sem os samples.
- **Backend** (`src/ui/rml.{h,cpp}`, `qw::RmlUi`):
  - `CompileGeometry` guarda vértices e índices e `RenderGeometry` os copia para o `qw::Overlay` do quadro, com translate e scissor. O renderizador não muda.
  - As cores chegam pré-multiplicadas, como o pipeline do overlay espera.
  - `GenerateTexture` usa `createOverlayTexture`. O handle 0 do RmlUi significa "sem textura", então guardamos handle+1.
  - `LoadTexture` decodifica PNG, JPG, TGA e BMP com o stb_image (domínio público, só cabeçalho, fixado por commit no `CMakeLists.txt`; compilado em `src/ui/stb_image.cpp`) e pré-multiplica antes de enviar.
  - `SetTransform` (rotate, scale, perspectiva) é aplicado na CPU: os vértices são projetados ao entrar no overlay, e o pipeline continua 2D. Gradientes sob transformação ainda usam as coordenadas sem transformar.
  - `CompileShader`/`RenderShader` fazem `linear-gradient`, `radial-gradient` e `conic-gradient`, inclusive as formas `repeating-`. As paradas de cor viram uma rampa de 256×1 texels, e `ui.frag` calcula a posição na rampa por pixel (modo e geometria vão em `OverlayDraw::mode`/`geo` pelos push constants). As formas chegam em coordenadas locais da geometria, por isso `ui.vert` passa `pos` sem a translação.
  - Ainda não há máscaras, camadas nem filtros (box-shadow, blur, glow). O RmlUi segue funcionando sem eles.
- **Fonte:** `ui/fonts/DejaVuSans.ttf` vai junto com o projeto (licença em `ui/fonts/DejaVu-LICENSE.txt`). `uiFontPath()` prefere essa fonte e cai para a do sistema. A Segoe UI do Windows não desenhou texto no RmlUi.
- **Verificação:** `qwnext-view --rml ui/test.rml` desenha o documento sobre o quadro. O resultado foi idêntico no Linux (lavapipe) e no Windows (RX 6800 XT): cartão com borda arredondada e texto colorido, com zero mensagens de validação.

Próximos passos: migrar o menu e o HUD do cliente para documentos RML com data model, e manter `menu.cpp`/`hud.cpp` só como reserva até a troca.

### Telas do cliente em RmlUi (`src/ui/screens.{h,cpp}`, `ui/rml`, `ui/rcss`)

- **Documentos:**
  - `ui/rml/menu.rml`: painel central com o campo de origem, a linha de status e os botões `#open`, `#resume` (só aparece quando há origem, `data-if="can_resume"`) e `#quit`.
  - `ui/rml/hud.rml`: barra inferior em flexbox com estado, origem, jogador, relógio e mapa.
  - Tema em `ui/rcss/base.rcss`.
- **Data models:** `menu` (`input`, `status`, `can_resume` e o evento `action('open'|'resume'|'quit')`) e `hud` (`state`, `source`, `map`, `clock`, `player`). O `Screens::frame` copia uma vez por quadro o estado de `qw::Menu` e `qw::HudState`, e marca como sujo só o que mudou. Os documentos ficam carregados e são só mostrados ou escondidos.
- **Entrada:**
  - O cliente repassa a posição e o clique do mouse em pixels (`hover`, `click`). O hit test é do RmlUi, e o botão clicado devolve a `Menu::Action`.
  - A digitação continua em `qw::Menu` (`typed`, `backspace`) e aparece no campo pelo binding.
  - O `--selftest-ui` clica no centro do elemento (`buttonCentre`, que lê a caixa do elemento no documento).
- **Página Servidores (`ui/rml/servers.rml` e `ui/rcss/servers.rcss`, uma só para todos os temas):**
  - É um `<template>` do RmlUi que cada tema inclui com `<template src="servers"/>`; o tema só define as cores (bloco `#svpage` do seu `menu.rml`).
  - **Cards e List:** os dois botões à direita dos filtros trocam a vista; a escolha fica em `menu_serverview` (`cards`, o padrão, ou `list`). O filtro e a coluna da ordem também ficam guardados, em `menu_serverfilter` e `menu_serversort` (coluna e `+` ou `-`), e a lista abre como foi deixada.
  - **Cards:** no estilo do menu do unezQuake. Uma foto do mapa por servidor com o modo, `LIVE` durante a partida, ping colorido (até 40 ms verde, até 80 amarelo, até 140 laranja, daí em diante vermelho), quem joga com as cores de camisa e calça (uma coluna por time quando há exatamente dois), nome, vagas e barra de ocupação. Mostra só onde há gente e os favoritos, do menor ping para o maior, até 48; a busca e os outros filtros alcançam todos. Dois cliques entram.
  - **Play now:** o servidor mais próximo com gente e vaga.
  - **Fotos dos mapas:** `textures/levelshots/MAPA.jpg` (ou `.png`, `.tga`) da pasta do jogo; sem foto, um fundo tingido pelo nome do mapa. `python tools/levelshots.py QWNEXT-VIEW BASEDIR PASTA` tira as fotos com o nosso renderer, da câmera de intermissão de cada mapa. Elas mostram arte dos mapas: ficam no computador do jogador, nunca no repositório. O nome do mapa vem do servidor, por isso só letras, dígitos, `_` e `-` viram caminho.
  - **Tabela (List):** servidor, mapa, modo, partida, jogadores, assistindo e ping. Clicar no título de uma coluna ordena por ela, e clicar de novo inverte. Favoritos ficam no topo. A tabela desenha até 150 linhas; a busca alcança as demais. QTV e proxies (sem `map`) ficam de fora.
  - **Busca:** digitar já busca, sem clicar em campo nenhum (`Screens::search`). Cada palavra precisa aparecer no nome, mapa, modo, endereço (também o `hostport`), jogador ou time (`serverMatches`, com teste). As linhas que a busca esconde ficam na página, vazias e invisíveis: destruir os elementos parava o jogo por mais de 100 ms e enchia o log de avisos do RmlUi.
  - **Filtros:** Todos, Com jogadores, Favoritos, 1on1, 2on2, 4on4 e FFA.
  - **Detalhes:** à direita, o servidor escolhido: endereço, mapa, estado, jogadores com time, frags e ping, espectadores e regras. A seleção segue a primeira linha até o usuário escolher uma.
  - **Entrar:** Jogar e Assistir rodam `join ENDEREÇO` e `observe ENDEREÇO`, que valem só para aquela conexão e não mudam o ajuste `spectator`. Favoritar roda `fav_server ENDEREÇO` (liga e desliga, salvo no `qwnext.cfg`).
  - **Teclado:** setas e Page Up/Down escolhem, Enter joga, Shift+Enter assiste, F5 atualiza, Esc limpa a busca (vazia, fecha o menu).
  - A lista é consultada ao abrir a aba. **Enquanto o mouse está sobre um card, o painel ou Play now, as linhas não mudam de lugar** (nem nos 3 s seguintes): os pings chegavam e o clique caía em outro servidor.
  - **Watch** some quando o servidor não tem vaga de espectador (`maxspectators` do serverinfo), com o motivo no painel. Uma recusa do servidor aparece numa faixa vermelha no topo da página.
  - `--selftest-page servers[:BUSCA] FILE.ppm` digita a busca, espera a lista, grava a captura, clica na primeira linha e em Assistir, e exige que a conexão comece.
- **Página Início:** `ui/rml/home.rml` e `ui/rcss/home.rcss`, uma só para os quatro temas. Mostra os **mapas** deste computador (`maps/*.bsp`, também de dentro dos `.pak`) em cards com a foto; um clique roda `map NOME`, que abre o mapa num servidor local. Digitar busca por nome ou título; um endereço ou uma demo no mesmo campo abre com Enter. Chips: mais jogados, os do Quake e todos (48 por vez). À direita: Voltar ao jogo, as demos mais novas e o jogador. Os servidores ficam só na página Servers. `--selftest-page home FILE.ppm` grava a captura e confere que o clique num mapa dá `map NOME`.
- **Ícones:** `ui/icons.png`, 16 desenhos brancos em células de 48 px, com nomes no `@spritesheet` de `home.rcss`; a cor vem de `image-color`. Uso: `<icon class="i-gear"></icon>`.
- **Testes e foco:** com `--selftest`, `--selftest-page` ou `--timedemo` a janela abre sem tomar o teclado de quem usa o PC.
- **Página Demos:** `ui/rml/demos.rml`, uma só para os quatro temas, com a tabela de `servers.rcss`: nome, pasta, data e tamanho dos `.qwd` e `.mvd` de `basedir/*/` e `basedir/*/demos/`, mais novos primeiro (até 300). Digitar busca no nome, na pasta e na data; setas escolhem, Enter ou um clique abre, F5 relê as pastas (também relidas cada vez que a página abre). A varredura usa `increment(ec)`, para um erro de leitura não derrubar o laço. `--selftest-page demos[:BUSCA] FILE.ppm` grava a captura, clica na primeira linha e exige que a demo abra. ponytail: mapa e jogadores não aparecem, porque exigem ler o começo de cada arquivo; entram com um cache.
- **Página Ajustes:** ver "Página Ajustes" abaixo. Histórico: Tela cheia, HUD, V-sync e campo de visão (botões `#fullscreen`, `#hud`, `#vsync` e `#fov-down`/`#fov-up` de 5 em 5 graus, Resolução 3D `#scale-down`/`#scale-up` de 5 em 5 por cento (25 a 100), e Cor do time/Cor do inimigo `#teamcolor`/`#enemycolor`, que giram entre Própria (off) e 0 0, 1 1 até 13 13, mesma cor em cima e embaixo; combinações diferentes pelo console, `Menu::Action::ToggleFullscreen`/`ToggleHud`). O HUD oculto esconde só o documento `hud.rml`; a linha de sessão da barra superior continua. Tudo é salvo em `qwnext.cfg` (ver `client.md`). Tela cheia só é salva se o SDL aceitar a troca. Tela cheia: o botão pede o contrário do estado atual da janela (flags do SDL), e o ajuste só muda e é salvo nos eventos `SDL_EVENT_WINDOW_ENTER/LEAVE_FULLSCREEN`, ou seja, quando a janela confirmou. `--selftest-page settings FILE.ppm` cria atomicamente um diretório novo `FILE.ppm.selftest-<ns>` (falha se já existir) e usa `qwnext.cfg` dentro dele; nunca toca outro arquivo, e só depois da validação remove esse diretório, falhando se não conseguir, clica no `#hud` e exige que o valor mude, que a gravação não tenha dado erro e que o arquivo seja exatamente o serializado: passou no Windows duas vezes seguidas (0 e depois 1).
- **Fontes (`ui/fonts`):** DejaVu Sans é a fonte do corpo. Ao lado dela, `RmlUi::create` carrega Oxanium (OFL, `Oxanium-OFL.txt`; logo, abas, títulos e mapa dos cards, `font-family: Oxanium`) e Droid Sans Fallback (Apache 2.0, `DroidSansFallback-NOTICE.txt`) como face de reserva: um glifo que a família pedida não tem, como CJK, sai dela. O nome de demo com 日 agora aparece certo. Todas saem da pasta da UI escolhida (`<ui>/fonts`), não do diretório atual (fonte principal, registrada sempre como `DejaVu Sans`, a família que o `base.rcss` pede: `--font` se dado, senão a DejaVu da pasta da UI, senão a do sistema; o `qwnext-view --rml` usa a pasta da fonte resolvida), então o cliente aberto de outra pasta desenha igual. Sem o arquivo da Oxanium, a fonte principal é registrada com o nome `Oxanium` e os títulos nunca ficam em branco; sem a de reserva, o RmlUi só avisa no log.
- **Pasta da UI:** `--ui DIR`; senão `ui/` no diretório atual, `../ui`, ou ao lado do executável. O build copia `ui/` para junto do binário.
- **Verificação:** o `--selftest-ui` passou com os cliques passando pelo RmlUi, em demo e ao vivo, no Linux e no Windows (com uma demo de nome UTF-8 e o servidor público do hub). O `a1_window.sh` passou, com a linha de destaque do HUD em RmlUi encontrada.
- **Reserva:** `menu.cpp` e `hud.cpp` (o overlay desenhado à mão) continuam só para o `qwnext-view --hud/--menu`, até as capturas usarem o RmlUi.


### Temas do menu (`ui/themes/NOME/menu.rml`)

O menu tem temas trocáveis. Cada tema é um `menu.rml` completo, com o mesmo data model `menu` e os mesmos ids do menu clássico (`ui/rml/menu.rml`), então o cliente e os selftests funcionam igual em qualquer tema.

- `Screens::setTheme(nome)` carrega o documento do tema, fecha o anterior e mantém a visibilidade. `classico` aponta para `ui/rml/menu.rml`. Tema inexistente mantém o atual e retorna false.
- Configuração `menu_theme` em `qwnext.cfg` (padrão `cinematica`), aplicada ao abrir o cliente, e comando de console `menu_theme NOME`. O nome aceita só letras minúsculas (vira nome de pasta).
- **Uma base só:** o tema League (`ui/themes/qwleague/{menu,home}.rml`) é a fonte. `python tools/menu_themes.py` escreve os outros quatro a partir dele, com as letras e o lugar das coisas de cada um; a cor é a mesma em todos, o azul do logo ou a que o jogador escolher (tabela `THEMES`). Mudança de página se faz uma vez, na fonte; os arquivos escritos não se editam. Todos têm PLAY grande e aceso, botões principais iguais a ele, o jogador com o nosso Q atrás (`ui/emblem.png`, o mesmo do logo, sempre azul), faíscas, a página que aparece em 0,14 s e os sons do menu.
- **Clássico e Industrial têm forma própria** (pedido de 01/01/2027: pareciam a League com outra cor). `tools/menu_themes.py` monta a Home deles com as mesmas peças da League (`pieces()`), então uma mudança numa peça chega a todos. As placas vêm de `tools/theme_plates.py`; imagem que termina em `-tile.png` se repete (`image(... repeat)`).
- **Clássico** (`ui/rml`): o menu do QuakeWorld melhorado. `nav.main` são as palavras (setas e Enter: `moveWord`, `pressWord`); `local` abre os mapas; Esc volta às palavras (`mainMenu`). A família de letra `Quake` é sempre a charset 21 remaster (`setMenuCharset`), seja qual for a do jogo; charset não tem acento.
- **Industrial**: trilho de teclas à esquerda, chapas de aço com parafusos, letra Saira Stencil One (OFL).
- **Cinematic (`cinematica`):** sobre o nosso corredor desfocado (`bg.jpg`), navegação grande na lateral com o PLAY em cima, letras Oxanium.
- **Esports (`esports`):** abas e PLAY inclinados (`skewX`, sem degradê, que não inclina junto com a placa), cartão do jogador à esquerda e mapas à direita.
- **Industrial (`industrial`):** barra pesada de placas embaixo, com o PLAY subindo dela, logotipo no meio em cima, cantos retos.
- **Classic (`classico`, `ui/rml/menu.rml`):** sem imagem de fundo: o jogo aparece atrás.
- **League (`qwleague`):** visual de site de liga. Fundo quase preto de triângulos grandes (`ground.png`, duas metades que entram dos lados), nosso Q atrás do jogador na Home (`ui/emblem.png`; as duas imagens saem de `tools/theme_art.py`), barra no topo com o PLAY grande e aceso no centro (Home, Demos e Speed Jump à esquerda; Broadcast, QWLeague, Settings e Quit à direita), cartões retos de borda fina, azul só para o escolhido e o que se aperta. A página trocada aparece em 0,14 s e o conteúdo sobe em 0,24 s (classe `in` de cada página); cartões e PLAY crescem de 2% a 4% sob o ponteiro. A composição vem do estudo do cliente da QWLeague; nenhuma imagem deles é usada. títulos em Saira Condensed maiúscula, números em JetBrains Mono e texto em IBM Plex Sans (`ui_font IBMPlexSans`; as duas fontes ficam em `ui/fonts/text`, OFL). Paleta no comentário do topo de `ui/themes/qwleague/menu.rml`. Tem `home.rml` próprio (mapas em lista à esquerda, jogador no meio, cartão do jogador à direita); as outras páginas são as de todos os temas, recoloridas por regras `#page ...` no `menu.rml` do tema. Capturas conferidas em 1280x720, 1920x1080 e 2560x1440 com `--selftest-page`. Com este tema escolhido, `Screens` põe a classe `league` nos documentos do HUD, do console e do painel de quem assiste (`applyFont`), e `ui/themes/qwleague/hud.rcss` (ligado em `hud.rml`, `console.rml` e `viewer.rml`) dá a eles as mesmas cores e letras: placar, faixa da partida, companheiros, mortes, fps, console e botões. O HUD de transmissão (`broadcast.rml`) e o HUD por elementos não mudam. Conferido em partida local com bots do KTX (`cmd botcmd addbot`), FFA e 2on2; a lista de companheiros e o painel de quem assiste não foram vistos em captura. O `text-transform: uppercase` do RmlUi só conhecia a-z ("PORTUGUêS"); o `CMakeLists.txt` acrescenta as letras acentuadas do Latin-1 ao `ElementText.cpp` do RmlUi logo depois de baixá-lo.

### Página Ajustes

Uma página só para os quatro temas: `ui/rml/settings.rml` (template `settings`) e `ui/rcss/settings.rcss`; cada tema define só as cores. As linhas são montadas em `Screens::frame` (struct `Opt`).

- **Seções**, à esquerda, em grupos: Minhas configs; Você (Jogador, Controles, Mira, Modelos dos jogadores); Imagem (Vídeo, Mapa e modelos, Armas, Efeitos); Tela (HUD, Frags e placar, Mensagens, Assistir e demos); Sistema (Som, Conexão, Interface). A escolhida fica em `stab`; ids `tab-NOME`. Cada uma abre com uma frase que diz o que há nela.
- **Blocos:** dentro da seção, as linhas ficam em blocos com título, o mais usado primeiro. A tabela `kBlocks` (`screens.cpp`) diz seção, título e comandos de cada bloco, na ordem; é ela que decide onde a linha aparece, não a seção escrita na linha. `"*"` recebe o que não foi citado, então uma opção nova nunca some: cai nesse bloco até ganhar lugar.
- **Qualidade:** os oito `gfx_preset` são uma linha só, do mais leve ao mais bonito. `Fast` e `Faithful` mantêm a arte original do Quake. `Competitive remastered` usa `r_newart 1` (texturas remasterizadas) com iluminação clássica, sem bloom, luzes coloridas, céu móvel ou efeitos que cobrem os adversários. `r_newart 2` continua disponível separado para a arte nova, mais moderna.
- **Cores dos modelos:** em Ajustes → Modelos dos jogadores → Cores dos modelos, `teamcolor` e `enemycolor` pintam camisa e calça; `r_teamskincolor` e `r_enemyskincolor` aplicam uma cor no corpo inteiro. `r_skincolormode` escolhe como misturar a pintura com a skin. Servidores podem proibir cores pelo `fpd`.
- **Comando do console:** aparece só na linha sob o mouse ou escolhida pelas setas.
- **Linha:** nome, explicação curta quando o nome não basta (`optionHint`), comando do console e controle: liga/desliga, − valor +, amostras de cor, × para desfazer um bind ou campo que abre o console para escrever (`edit`).
- **Busca:** digitar em qualquer ponto da página procura em todas as seções, no nome, na explicação, no comando e no título da seção. Maiúsculas e acentos não contam (`wordsMatch` em `net/browser`, a mesma da lista de servidores).
- **Teclado:** setas para cima e para baixo escolhem a linha, esquerda e direita mudam o valor, Enter muda, Ctrl+Backspace ou Esc limpa a busca.
- Cada controle chama `action('cmd', linha)`; o cliente pega a linha com `Screens::takeCommand()` e a executa como um bind (`runBind`). Opção nova é uma linha na tabela e, se precisar, uma em `optionHint` e no `ui/lang/en.txt`. A chave de tradução não pode conter " = ".
- O que falta em relação a ezQuake, unezQuake e FTE está em `docs/estudos/menu-opcoes.md`.
- **Testes:** `--selftest-page settings FILE.ppm` clica em `#tab-hud` e no toggle `#hud`. `settings:tab-NOME` ou `settings:BUSCA` só captura, mas exige que cada linha mostre o próprio valor e que a seta escolha uma linha. Com `--config`, usa uma cópia do arquivo.
- **HUD até 250 vezes por segundo:** preencher os documentos e percorrê-los custa 80 µs, a parte mais cara de um quadro a 2500 fps. Sem menu nem console aberto, `RmlUi::again` repete o último desenho enquanto ele tiver menos de 4 ms. `Screens::due` decide isso uma vez, no começo do quadro, e o cliente deixa de montar o que só os documentos mostram (time e placar da partida). Uma textura solta, a janela com outro tamanho, um vídeo sendo gravado (`everyFrame`), o menu ou o console obrigam um desenho novo. Mira, nomes e o HUD do ezQuake são desenhados por fora e continuam em todo quadro. No 4on4 do dm3, com `gfx_preset competitivo`: 2612 → 3081 fps a 1920x1080 e 2783 → 3700 a 1280x720.
- **Troca de documento:** o RmlUi 6.3 ainda roda uma vez as data views de um documento fechado se uma variável mudar antes do próximo `Update()`; os aliases que sobram fazem linhas novas mostrarem o valor de outras. Por isso `setTheme` e `setLanguage` chamam `settle()` antes e depois de fechar.

### Idioma (EN / PT-BR)

O texto é escrito em inglês nos documentos e no código, e inglês é o padrão. `ui/lang/pt-BR.txt` mapeia cada texto (`English = Português`, um por linha) para `language pt-BR`; texto sem linha ali aparece em inglês. A troca recarrega os documentos na hora.

- Como o RmlUi aplica a tabela: `SystemInterface::TranslateString` (em `rml.cpp`) troca um nó de texto inteiro quando ele bate com uma chave. Por isso, texto traduzível fica num nó próprio (`<span>`), sem espaços ou outros textos grudados.
- Como `screens.cpp` aplica a tabela: os rótulos que ele monta passam por `Impl::t()`, que usa a mesma tabela.
- **Nome escolhido por alguém** (config, jogador) não pode ser traduzido: no `.rml`, um U+2060 (invisível) logo antes do `{{ valor }}` diz isso, e `TranslateString` o retira. Sem ele, uma config chamada `saved` aparecia como "salva".
- `Screens::setLanguage(en|pt-BR)` carrega a tabela e recarrega os três documentos, porque o texto é traduzido quando o documento carrega. Configuração `language` (padrão `en`), comando de console `language` e linha "Language" na aba Interface.

### Trocar tecla pelo menu (aba Controles)

A aba Controles tem uma linha por ação: atacar, pular, movimento, as 8 armas, próxima arma e arma anterior. Cada linha mostra as teclas que rodam aquele comando: os binds do usuário ou, se não houver nenhum, os padrões de `Settings::defaultBinds()`.

- **Fluxo da troca:**
  - O clique na linha roda `capture COMANDO`. O cliente guarda `captureCmd` e a linha passa a mostrar "Pressione uma tecla".
  - A próxima tecla, botão do mouse ou roda é ligada ao comando, e os outros binds do mesmo comando são removidos (uma tecla por ação, como no menu do ezQuake). Esc cancela.
- **Padrões:** um padrão deixa de valer quando o comando dele já está ligado a outra tecla. Essa regra é a mesma no `bindFor` do cliente e na lista do menu.
- **Selftest de Ajustes:** depois do toggle do HUD, roda `capture +jump`, injeta a tecla J e confere que `j -> +jump` foi salvo.

### Tamanho na tela
`RmlUi::resize` ajusta quanto vale um `dp`: 1 pixel em 1920x1080, 2 em 4K. Em telas altas e estreitas conta a largura, e o mínimo é 0,75, para o texto continuar legível. Assim HUD, menu, placar e console ocupam a mesma parte da tela em qualquer resolução. Meça sempre em `dp`, nunca em `px`.

### HUD do jogo e placar (`ui/rml/hud.rml`)

- **Barra de status:** aparece quando há um jogador (o próprio, ou o acompanhado como espectador) e o HUD está ligado. Mostra:
  - vida, com cor de alerta abaixo de 26 e uma barra;
  - armadura, com a cor do tipo (verde, amarela ou vermelha, pelos bits IT_ARMOR);
  - powerups (QUAD, PENT, RING, SUIT);
  - a faixa das 8 armas, com as que o jogador tem acesas, a atual em destaque e a munição de cada uma;
  - a munição da arma atual.
- **Origem dos números:** os stats QW (`stats[0,3,4,6..10,15]`). A faixa de armas é montada em `Screens::frame` (struct `Weapon`).
- **Placar:** aparece com Tab segurado (`+showscores`/`-showscores` também existem como comandos). No topo, o nome do servidor e o mapa, modo e estado da partida (`mode` e `status` do serverinfo). Cada jogador tem frags sobre as cores de camisa e calça, nome, time, minutos no servidor (`svc_updateentertime`), ping e perda de pacotes; ping de 100 ou mais e qualquer perda ficam em vermelho e negrito. Com `teamplay` ligado e dois times, os jogadores ficam sob o time, com frags somados e médias de ping e perda. Embaixo, os espectadores pelo nome. Com mais de 18 linhas elas encolhem. O próprio jogador, ou o acompanhado, fica destacado. `--selftest-scores` abre o placar desde o início, para captura.
- Com isso, Tab deixou de trocar o jogador acompanhado. Agora isso é feito com o clique esquerdo, como no espectador do ezQuake.

#### Estilo do HUD (`hud_style`)

`arena` (padrão), `edge` e `core` não têm figura de arma nenhuma: números grandes em Saira Condensed, uma barra embaixo de cada um, sinais lisos (`ui/icons/hud`, feitos por `tools/hud_icons.py`) e as armas pelo nome; a escolhida fica na cor do menu (`menu_color`). `arena` são três placas inclinadas no centro, `edge` deixa só os números nos dois cantos e as armas na lateral, `core` fica pequeno embaixo da mira. `cl_hudswap` troca os lados. Tudo está em `#neo` do `hud.rml`. `placas` usa placas de aço com ícones dos nossos modelos: vida e armadura à esquerda, as oito armas no centro, munição à direita e os poderes acima da vida. `simples` é a barra do Quake remodelada: tudo no lugar de sempre, com a nossa arte. `remaster` é a mesma barra com as figuras originais repintadas em alta resolução (`textures/hud_remaster`; o que faltar ali vem do `gfx.wad`, nunca das armas modernas de `textures/wad`) e só aparece no menu quando a pasta existe. `original` é a mesma barra com as imagens do `gfx.wad` do jogador. `league` tem as mesmas peças das placas (precisa da mesma arte), como painéis lisos e escuros de borda fina, com números em Saira Condensed: regras `.flat` do `hud.rml`, ligadas pelo dado `flat`. `ezquake` é o HUD por elementos, descrito abaixo. Troca em Ajustes > HUD, "Look of the HUD".

#### HUDs prontos (`hud_preset`)

Um HUD inteiro de uma vez, em Ajustes > HUD, "Look of the HUD". É a única linha de escolha: nome entre duas setas, com todos os estilos (`arena`, `edge`, `core`, `league`, `remaster`, `original`, `ezquake`) e os da tabela. `hudPresetStyle` diz qual `hud_style` cada um usa; `hud_style` continua no console. "Pictures of the elements" só aparece com o estilo `ezquake`, o único que as usa.

| Nome | Como é | Para quem |
|---|---|---|
| `corners` | vida e armadura embaixo à esquerda, munição e armas à direita, com barras finas | quer o meio da tela livre |
| `strip` | uma faixa só embaixo, com armadura, vida e munição, e as armas em cima | quer tudo em um olhar |
| `focus` | números pequenos dos lados da mira, só RL e LG | nunca olha para baixo |
| `bar` | a barra do Quake, com a arte refeita | quer o clássico |
| `plates` | as placas de aço, arte nossa | quer o visual novo |

O HUD do jogador é guardado em `hud-mine.cfg`, ao lado da cfg, antes da primeira troca; `hud_preset mine` traz de volta. Os três primeiros são feitos de elementos (`qw::hudPreset`, `client/ezhud.cpp`), então o `hud_editor` continua servindo para ajustar.

#### HUD por elementos (`hud_style ezquake`, `client/ezhud.{h,cpp}`, `ui/hud_draw.{h,cpp}`)

É o HUD do ezQuake (`scr_newhud 1`): cada elemento tem as suas cvars `hud_NOME_show`, `_place`, `_align_x`, `_align_y`, `_pos_x`, `_pos_y`, `_order`, `_frame`, `_scale`, `_style` e as próprias dele, com os mesmos nomes e padrões. `importcfg` traz o HUD de uma cfg do ezQuake e já liga este estilo.

- **Elementos:** `group1` a `group9`, vida, armadura, barras, rosto, munições, armas, chaves, poderes, runas, dano sofrido, relógios, fps, ping, rede, jogador acompanhado, placares, `frags`, `teamfrags`, `teaminfo` e os elementos abaixo. Ainda faltam os estilos 5 a 8 das armas (saem como 1 e 3).
- **`frags` e `teamfrags`:** aceitam as opções do ezQuake: `strip`, `vertical` (2 = uma coluna por time), `shownames`, `showteams`, `padtext`, `fliptext` (nome antes do número; 2 e 3 alternam por coluna), `style` (0 colchetes, 1 seta, 2 contorno, 3 nada, 4 a 8 fundo), `bignum`, `teamsort`, `showself_always`, `notintp`, `hidefrags`, `fixedwidth` e `extra_spec_info` (RL, LG, armadura, vida e poderes de cada um; nos times, quantos têm RL). O `extra_spec_info` só aparece em demo MVD ou QTV, nunca jogando. Não há `proportional`, os contadores do modo wipeout nem os medidores horizontais (`HMETER`, `PMETER`).
- **`net` e `speed`** — `hud_net_show 1` mostra ping mínimo, médio e máximo, desvio padrão em milissegundos e perda de pacotes na conexão ao vivo. `hud_speed_show 1` mostra a velocidade horizontal em unidades por segundo. `hud_speed_xyz 1` inclui o movimento vertical. Em MVD, a velocidade vem da variação da posição entre pacotes.
- **`itemsclock`** — só em demos e como espectador. Numa demo do KTX, `hud_itemsclock_show 1` lista o que volta nos próximos `hud_itemsclock_timelimit` segundos (padrão 5), o mais próximo primeiro; "spawn" fica um segundo depois de o item voltar. Os tempos vêm das marcas `//ktx took`, `timer`, `drop`, `bp` e `expire`, lidas por `ItemClock` (`demo/item_clock.{h,cpp}`). `hud_itemsclock_filter` tira itens da lista (`gl suit ga`), `hud_itemsclock_backpacks 1` inclui mochilas com RL ou LG, com o lugar e quem largou. `hud_itemsclock_style`: 0 nome colorido, 1 nome do `tp_name_*`, 4 com o lugar depois, 5 com o lugar no lugar do nome; 3 (figuras), 6 e 7 (barras) ainda saem como 0. RL e LG do mapa só contam em deathmatch 1; o mega conta depois que o efeito acaba. Sem as marcas (ao vivo ou demo antiga), mostra o tempo desde que Quad, Pent ou Ring apareceram no inventário acompanhado.
- **`ownfrags`, `tracker` e `notify`** — `ownfrags` destaca por padrão a última eliminação do jogador acompanhado por três segundos (`hud_ownfrags_timeout`). `hud_tracker_show 1` posiciona a lista de eliminações filtrada por `r_tracker`. `hud_notify_show 1` posiciona as mensagens do console, com `hud_notify_rows` linhas, `hud_notify_cols` colunas e duração de `hud_notify_time` segundos.
- **`keys` e `static_text`** — `keys` mostra as teclas seguradas por quem joga (ataque, frente, pulo; esquerda, trás, direita), a apertada na cor de destaque da fonte; em demo e assistindo não aparece, pois ponytail: a gravação MVD não as traz e o `_player` do ezQuake não foi feito. `static_text` escreve `_text` (cores, `$\` quebra a linha, `_textalign`) só em demo ou assistindo, como no ezQuake.
- **`frametime`, `centerprint`, `scoreclock`, `mapvote` e `weaponstats`** — `frametime` mostra o quadro mais lento e o médio do último meio segundo, em ms (`_spike` com `_style` 2 ou 3: só quando o mais lento passa disso). `centerprint` põe a mensagem central do servidor no lugar escolhido, em até 40 letras por 12 linhas. `scoreclock` só aparece com o placar aberto ou no fim da partida; `_format` segue o `strftime`, e um formato com letra desconhecida não desenha nada. `mapvote`, só fora de partida, mostra por 10 s o mapa que alguém pediu no KTX ("suggests map", "would rather play on"); ponytail: sem a figura do mapa que o unezQuake desenha. `weaponstats` mostra a precisão (`%N`) e os acertos (`#N`) de cada arma, de 1 (axe) a 8 (lg), com o `//wps` do KTX, que o cliente pede com `wpsx 1` no userinfo quando o elemento está ligado. O KTX também grava essas linhas nos MVD; no aquecimento, no nosso teste, não chegou nenhuma.
- **`teamholdbar` e `teamholdinfo`** — quanto do mapa cada time domina, e quem domina cada item (`hud_teamholdinfo_itemfilter`, na ordem escrita). Só onde a posição de todos é conhecida (demo `.mvd` e QTV) e há dois lados; num duelo, os dois jogadores. As contas são de `src/client/control.*` (`MapControl`): o mapa em pedaços de 128 unidades, cada um do último que passou a menos de 320, por 10 s; paredes não contam. O HUD de transmissão mostra o mesmo embaixo do relógio (`#bc-hold`), com os mesmos dois `_show`.
- **`radar`** — `hud_radar_show 1` mostra apenas em demos e como espectador as posições atuais recebidas no plano horizontal. O contorno branco identifica o jogador acompanhado. A escala se ajusta ao grupo, sem planta do mapa. Largura e altura aceitam unidades do HUD ou porcentagens da tela.
- **Medidas:** em unidades da tela 2D, que é a janela dividida por `vid_conscale` (0, o padrão, dá sempre 432 linhas). `_place` é uma área (`screen`, `top`, `sbar`, `ibar`, `hbar`...) ou outro elemento; `@NOME` conta também a moldura dele. Quem está preso num elemento escondido some junto; `_draw 0` esconde só o próprio.
- **`EzHud`:** `configure` lê as cvars (só quando alguma muda) e `build` transforma um `EzHudState` em retângulos (`HudQuad`) e caixas (`HudBox`), sem tocar em arquivo nem em GPU. O cliente refaz o estado a cada pacote, ou 50 vezes por segundo, e só monta de novo se algo mudou.
- **`HudPainter`:** desenha direto no overlay, sem RmlUi e abaixo dos menus. As figuras são reduzidas para perto do tamanho na tela; as letras têm o tamanho exato e vêm de `gl_consolefont` (`off` usa o `conchars` do jogo). Cada figura é lida e decodificada em outra thread e aparece quando fica pronta (`size` dá 0 até lá): lidas uma a uma no quadro, custavam 40 ms ao entrar no servidor. Reduzir a figura ao tamanho da tela e copiá-la para a memória da GPU também é feito fora do quadro (`Renderer::stagePicture`, `createOverlayTexture(Staged&)`): o primeiro quadro com HUD levava de 16 a 40 ms. Enquanto um tamanho novo não chega, vale outro da mesma figura. O que o carregador usa de `Settings` vai copiado, e `reload()` espera as leituras antes de o `Vfs` ser trocado.
- **Figuras:** `hud_pictures` é a pasta dentro de `textures/`, com os nomes do ezQuake (`num_0`, `face1`, `inv_rlaunch`...). O que faltar sai de `textures/wad` e depois do `gfx.wad`. `original` usa só o `gfx.wad`. Ajustes > HUD oferece `wad`, `original` e toda pasta `textures/hud_*`, só pelo nome (`setName` tira o prefixo e o código da pasta). Uma linha com mais de 16 nomes vira uma escolha com setas dos dois lados (`rowRml`). As figuras só existem no estilo `ezquake`: a linha só aparece nele, e escolher uma não muda o estilo.
- **Relógio da partida:** acertado pelo `status` do KTX (`N min left`) com o `timelimit`; quem entra no meio de um minuto fica certo na mudança seguinte.
- **`teaminfo`:** ao vivo vem do `//tinfo` do KTX, que o cliente pede com `ti 1` no userinfo. Em MVD, das estatísticas de cada jogador.
- **No aquecimento do KTX** a vida e a munição podem chegar como 1000 mais o dano causado: o HUD mostra os três últimos algarismos, como o ezQuake.

**Editor (`hud_editor`, ou Ajustes > HUD > "Move and resize the HUD"):** feito do zero, abre sobre o jogo ou um demo, com o mouse livre. Não mostra elementos nem cvars: mostra **peças** com nome comum (`hudPieces`, `client/hudedit.{h,cpp}`); as sete armas são uma peça só, e cada nome tem uma frase do que mostra (`HudPiece::about`), lida ao passar o mouse na lista. Arrastar move e gruda nas bordas, no centro e nas outras peças, com uma linha de guia (Ctrl solta); os quatro cantos mudam o tamanho; Shift ou uma área escolhem várias; Ctrl+Z e Ctrl+Y desfazem e refazem o HUD inteiro. A lista liga e desliga; ao lado da peça ficam tamanho, fundo, opacidade, visual, nove lugares da tela, padrão e esconder. Tudo some enquanto se arrasta.
- Mover uma peça não leva as que estão presas nela (elas recuam o mesmo tanto); só um painel (`groupN`) leva o que está em cima. Esconder uma peça prende na tela o que dependia dela. Ao soltar, a peça fica presa ao lado mais próximo da tela, e vale em qualquer proporção de monitor.
- Abrir a partir de um HUD sem peças (Arena, League...) começa de `corners` e oferece os outros prontos. Cancelar volta ao que era; salvar faz dele "My own". O HUD anterior do jogador fica em `hud-mine-before.cfg` quando um novo é guardado por cima.
- A página é `ui/rml/hudedit.rml`, cujos botões mandam `hud_edit ...`; `drawHudEdit` desenha contornos, cantos e guias.

**A barra do Quake** é montada por `classicBar` (`src/client/sbar.{h,cpp}`) num campo de 320x48 unidades, de 2,5dp cada: armadura, rosto, vida e munição embaixo; armas, contagens, itens e runas em cima; e os quatro melhores placares. Segue o `sbar.c` do ezQuake: rosto pela vida e pela dor, 666 com o pentagrama, números vermelhos no fim, arma recém-pega piscando por 1 s. As imagens entram no RML como `wad:NOME` (primeiro `textures/wad/NOME.png`, os nomes do ezQuake, então os pacotes de HUD dele servem) ou `wad0:NOME` (só `gfx.wad`), por `loadWadPicture`. O que faltar na nossa arte sai do `gfx.wad`. ponytail: só a barra inteira e centralizada, sem `cl_sbar 0`, `scr_compactHud` e as opções `sbar_draw*`.

As imagens ficam em `textures/hud/` na pasta do jogo (arte nossa, fora do repositório) e entram no RML como `game:textures/hud/rl.png`, lidas pelo VFS (`RmlUi::setFiles`). Sem elas, vale a barra do Quake. Os ícones das armas têm 176x80; uma skin pode trazer o seu em `arsenal/ARMA/ID/icon.png`.

### Charsets do Quake (`gl_consolefont`, `charset.{h,cpp}`)

`gl_consolefont NOME` troca as letras do console, das mensagens e do HUD por um charset: `off` (fonte de texto), `original` (o `conchars` do `gfx.wad` do jogador) ou uma imagem de 16x16 letras em `textures/charsets/`, como no ezQuake. O menu mantém a fonte dele, porque charsets não têm acento.

- `CharsetFont` estende o motor de fontes padrão do RmlUi: a família `charsetN` é nossa, as outras seguem para o FreeType. Cada charset escolhido ganha uma família nova, o que refaz o layout sozinho.
- A imagem é reduzida para o tamanho exato da letra na tela; ampliada, só em múltiplos inteiros (`charsetAt`).
- Letras acentuadas usam a forma sem acento (`charsetGlyph`). Imagem sem transparência usa o próprio brilho como transparência.
- Placar: com charset ligado, tudo usa o charset, e os nomes mantêm as letras especiais e coloridas do Quake (`qwGlyphs`, U+E000 + byte). Sem charset, `qwReadable`.

### Fonte do texto (como no unezQuake)

Configuração `ui_font` (padrão `DejaVu Sans`), comando de console `ui_font FAMÍLIA` (sem argumento válido, lista as fontes) e linha "Fonte do texto" na aba Interface.

- **Famílias disponíveis:** DejaVu Sans, Oxanium e uma por prefixo de arquivo em `ui/fonts/text`. O nome da família é o que vem antes do "-", e "Bold" no nome registra o peso negrito.
- **Fontes incluídas:** Rajdhani, Chakra Petch, Titillium Web e Share Tech Mono, todas com licença OFL (os textos estão ao lado).
- **Como é aplicada:** `Screens::setFont` põe `font-family` no body de cada documento, e isso é reaplicado depois de trocar tema ou idioma. Regras que pedem uma família explícita (títulos em Oxanium) continuam com ela. Glifos que faltam caem nas faces de fallback (DejaVu, CJK).

### Opções do ezQuake adicionadas (vídeo e controles)

Cada uma tem o mesmo nome de comando do ezQuake, é salva no `qwnext.cfg` e aparece em Ajustes.

- **`show_fps 0|1`** (Vídeo, "Contador de fps"): esconde ou mostra o contador do canto.
- **`cl_maxfps N`** (Vídeo, "Limite de fps"): 0 = sem limite, ou 30 a 10000. A linha do menu anda por 0, 60, 77, 120, 144, 165, 240, 360, 500 e 1000. O laço espera o resto da fatia do quadro com `SDL_DelayPrecise`. Fica desligado durante `--selftest`, para o benchmark medir sem limite; `--capped` liga. Um quadro atrasado não empurra os seguintes (`nextDue`), senão o fps real ficaria abaixo do pedido.
- **FPS mais liso para o monitor** (Vídeo, `src/client/pacing.h`): `smoothFps(hz)` procura de 500 a 2400 os múltiplos de 77 que caem a menos de 1% de um múltiplo do Hz, e mostra os três melhores. Em 360 Hz: 1078 (3 × 360 = 1080) e 2156 (6 × 360 = 2160). O melhor é o maior que o PC alcança sempre. O pacote ao servidor tem relógio próprio, de 13 ms (ver "Envio regular" em net.md). O último botão é para G-Sync e FreeSync: `variableFps(hz)` = hz − hz²/3600 (324 em 360 Hz), com V-sync ligado, para o monitor sempre esperar o jogo.
- **Resolução e Hz** (Vídeo): `vid_usedesktopres 1` (padrão) usa o modo da área de trabalho. Com 0, a tela cheia usa `vid_width`, `vid_height` e `vid_displayfrequency`, ou o modo mais próximo do monitor. São os nomes do ezQuake, então o `importcfg` os traz. O menu só lista o que o monitor informa.
- **`crosshair 0-3`** (Vídeo, "Mira"): desligada, cruz, ponto ou círculo, no centro do HUD e escondida com o menu aberto.
- **`invertmouse 0|1`** e **`m_pitch`** (Controles, "Inverter mouse"): `m_pitch` é o grau por pixel no eixo vertical (padrão 0.022); negativo inverte.

### Identidade do jogador (aba Jogador)

- **`team NOME`**: no máximo 4 caracteres, mesmas regras do nome; `off` apaga.
- **`skin NOME`**: só nomes seguros de skin; `off` apaga.
- **`color TOPO [BAIXO]`**: cores de 0 a 34 (tabela em `client.md`, "Cores dos jogadores"). O menu mostra todas e escreve o nome da escolhida.

Vão no userinfo da conexão seguinte (`\team`, `\skin`, `\topcolor`, `\bottomcolor`). Nas linhas de texto (Nome, Time, Skin), clicar roda `edit COMANDO VALOR`, que abre o console com a linha já digitada: basta editar e dar Enter. As cores da camisa e da calça andam de 0 a 13 pelas setas.

### Arma na mão (`r_drawviewmodel`)

A arma em primeira pessoa aparece quando jogamos e também como espectador ao vivo seguindo alguém, porque o servidor manda os stats de quem está sendo seguido. Em demo `.qwd` ela só aparece no ponto de vista de quem gravou. `r_drawviewmodel 0|1` ou a linha "Arma na mão" na aba Vídeo. O contador de fps desceu para baixo da faixa superior, para não cobrir o nome do mapa.

### Relógio e console

- **`scr_clock 0|1`** (HUD, "Time of day"; desligado por padrão): hora local (HH:MM), discreta e sem caixa. **`scr_clock_place`**: `fps` (padrão, na mesma linha do contador; sem contador, embaixo à direita), `topleft`, `topright`, `bottomleft` ou `bottomright`.
- **Sons do menu (`menu_sounds`, volume de 0 a 1, padrão 0.5; 0 desliga):** seis arquivos em `ui/sounds`, todos nossos, gerados por `tools/menu_sounds.py` (senoides e ruído, sempre os mesmos). `hover` e `click` valem para tudo que tem `data-event-click` ou é controle de uma linha dos Ajustes, e `page` para as abas: `Screens::hover` e `Screens::click` anotam o som e o cliente o busca com `takeCue()`. `page` e `back` tocam também ao abrir e fechar o menu dentro do jogo, `found` quando a QWLeague acha partida (com `menu_sounds 0` toca o aviso de conversa do Quake, porque perder a partida conta contra o jogador) e `enter` uma vez por servidor, quando o mapa aparece. Ficam fora do cache dos sons do jogo, que é esvaziado a cada fonte.
- **Faíscas (`menu_sparks`, padrão 1):** na Início de todos os temas, atrás do jogador; doze elementos `spark` com animação do RmlUi em `ui/themes/qwleague/home.rml`.
- **Cor do menu (`menu_color "R G B"`, padrão `0 112 240`, o azul do logo):** os documentos são escritos nesse azul e `src/ui/tint.h` troca o azul e seus tons mais claros e escuros pela cor escolhida enquanto o RmlUi lê cada arquivo (`FileBackend` em `rml.cpp`). `#fffffe` é a cor das palavras em cima do destaque: branca ou quase preta, a que dá para ler. Ficam de fora os azuis com significado (time, itens), `broadcast.rml` e o logo. `Screens::setLook` recarrega só o estilo, e a página fica onde estava.
- **Seta do mouse (`menu_pointer`: 0 do sistema, 1 nossa, padrão, 2 grande):** `src/ui/pointer.h` descreve a lasca do Q em triângulos, na cor do menu, com três estados: parada, em cima do que se clica e o anel de 0,16 s do clique. Vira um cursor do sistema (`SDL_CreateColorCursor`), que não atrasa; com `scr_cursor_sensitivity` diferente de 1 os mesmos triângulos são desenhados por nós.
- **Tamanho das letras (em %):** `menu_textsize` (80 a 120) muda só os `font-size` das folhas de estilo do menu enquanto são lidas (`sized`, em `tint.h`), por inteiro até 16dp e cada vez menos até 26dp, para nada sair do lugar. `scr_textsize` (50 a 300) vale para `#notify` e `#center`, e `con_textsize` para o console. Charsets recebem a porcentagem no nome da família (`charset5x130`), porque o tamanho normal deles anda por pixels inteiros.
- **Logo que gira (`menu_logo`):** `Screens::logoBox` dá o quadrado à esquerda do logo e o cliente desenha ali o nosso Quad; ver `arte.md`.
- **Quem aparece na Início** (`menu_player_ours`): 1 `ranger-rune` (padrão), 2 `ranger-forge`, 3 `ranger-arena`, 4 `ranger-remaster`, o mais parecido com o do Quake; 0, ou sem esses arquivos, o que o jogador usa. Não muda nada no jogo.
- **Jogador na Início** (`src/client/figure.{h,cpp}`; Interface, "My player on Home"): **`menu_player`** 0 não mostra, 1 gira devagar, 2 fica parado, 3 segue o mouse com o olhar (padrão): a cabeça vira no pescoço (`headShare` diz quanto cada ponto do corpo acompanha, `turnHead` gira), o corpo ajuda um pouco e mais devagar, e depois de 6 segundos com o mouse parado ele volta a olhar para a frente. Serve para qualquer corpo com as medidas do `player.mdl`. Nos testes, `QWNEXT_TEST_POINTER=X,Y` diz onde está o ponteiro. **`menu_player_weapon`** `axe|sg|ssg|ng|sng|gl|rl|lg` diz o que ele segura, com a skin escolhida no Arsenal. O corpo segue `r_newart_players`, `color` e `skin`; o nome fica em cima. Não usa mapa nem `.dat`: os arquivos são lidos em outra thread (`Assets::readModel`, `vwplayer` mais `w_*`; sem eles, `player.mdl`) e o desenho entra no overlay da interface, com profundidade (`OverlayDraw::depth`) e oito passadas finas para suavizar a borda.
- **`scr_consize 0.1-1`** e **`scr_conalpha 0-1`** (Interface, "Altura do console" e "Opacidade do console"): mesmas frações do ezQuake, guardadas como porcentagem. `Screens::frame` aplica `height` e `background-color` em `#con` quando mudam, e de novo depois de recarregar o documento.

### Balanço ao andar (`cl_bob`)

É o V_CalcBob do Quake, com cl_bob 0.02, cl_bobcycle 0.6 e cl_bobup 0.5 fixos. A câmera sobe e desce com a velocidade horizontal de quem está sendo seguido, e a arma acompanha avançando `bob * 0.4` na direção do olhar. Em MVD o servidor não manda velocidade, então lá não há balanço. `cl_bob 0` desliga, e na configuração qualquer valor diferente de zero liga.

### Luzes e partículas

- **`r_dynamic 0|1`** (Vídeo, "Luzes dinâmicas"): desligado, o renderer recebe a lista de luzes vazia.
- **Barras de força** (`bar` em `screens.cpp`): cada efeito de vídeo tem um controle como o de volume, de desligado a 100%, em 20 passos. Clique, arraste com o botão apertado ou use as setas (param nas pontas). São pastilhas de aparência `seg`, preenchidas até o valor; `RowClick::held` guarda a barra que segue o mouse e `Screens::release` a solta quando o botão sobe.
  - Quando o liga/desliga é um cvar e a força é outro, o primeiro degrau desliga e qualquer outro liga: `r_bloom` + `r_bloom_scale`, `r_dynamic` + `r_dynamic_scale`, `r_powerupglow` + `r_powerupglow_scale`, `cl_muzzleflash` + `cl_muzzleflash_scale`, `gl_polyblend` + `gl_cshiftpercent`.
  - Um cvar só: `r_shaftglow`, `r_shaftalpha`, `r_rocketlight`, `r_explosionlight`, `v_damagecshift`, `cl_bonusflash`, `gl_coronas`, `gl_caustics`, `gl_weather_rain`, `r_blood`, `fx_amount`, `r_drawviewmodel`, `v_contentblend`.
  - Novos, todos 1 por padrão: `fx_alpha` (visibilidade de todos os nossos efeitos, menos as tochas do mapa), `fx_explosions_alpha` (só as explosões) e `r_shadows_scale` (o quanto a sombra escurece).
- **`r_dynamic_scale`** (0 a 1; 1; Efeitos, "Luzes dinâmicas"): multiplica a cor de todas as luzes dinâmicas.
- **`r_bloom_scale`** (0 a 1; 0.5; Efeitos, "Bloom"): força do brilho em volta de explosões, raio e luzes fortes.
- **`r_fullbright 0|1`** (Vídeo, "Mundo sem sombras"): `Assets::animateLights` manda ao renderer uma cópia do atlas com todos os luxels em 128 (luz normal) e para de animar os lightstyles. Ao desligar, o atlas é refeito a partir dos estilos do momento.
- **`r_particles 0|1|2`** (Vídeo, "Partículas"): desligadas, clássicas do Quake ou efeitos QWNext (`render.md`).
- **Visual de cada efeito** (Efeitos), com `r_particles 2`: `fx_explosions`, `fx_trails`, `fx_impacts`, `fx_blood`, `fx_teleports` e `fx_lightning` valem `1` (novo, padrão), `2` (fogo, fumaça e faíscas) ou `0` (desligado). "Visual de todos os efeitos" troca os seis de uma vez. `fx_marks 0` tira as marcas do chão e das paredes. No visual novo, do `r_explosiontype` só valem 7 (grande) e 8 (verde), e do `r_rockettrail`/`r_grenadetrail` só 0, 8 (azul) e 10 (verde): os outros números, comuns em cfg importada, esconderiam o visual escolhido.
- **`r_wateralpha 0.1-1`** (Vídeo, "Opacidade da água"): abaixo de 1, a água própria do QWNext (`render.md`); em 1, a do Quake.
- **`r_colorlights 0|1`** (Vídeo, "Luzes coloridas"): cor nas luzes dinâmicas (`render.md`). Precisa de `r_dynamic 1`.
- **`r_msaa 0|2|4|8`** (Vídeo, "Antisserrilhado (MSAA)") e **`r_anisotropy 1|2|4|8|16`** (Vídeo, "Nitidez das texturas"): `render.md`, "Nitidez". O importador traduz `gl_multisamples`, `vid_framebuffer_multisample` e `gl_anisotropy`.
- **`r_sky3d 0|1`** (Vídeo, "Céu 3D"): nuvens com volume nas cores do céu do mapa (`render.md`). `r_fastsky 1` tem prioridade.
- **`r_newart_world|weapons|items|players 0|1|3|4|5`** (Vídeo, "Texturas do mapa", "Armas", "Itens" e "Jogadores"): a arte do Quake, a remodelada, a do nQuake ou a do camQuake, esta só quando está instalada; em armas e itens, também a Remaster (5), os modelos do jogo com pintura nova (`client.md`, "Arte nova"). `r_newart 0|1|3|4|5` muda as quatro. O 2 era a "New", que não tinha modelos: saiu do menu e vira 1 ao ler a cfg.
- **`r_bloom 0|1`** (Vídeo, "Brilho (bloom)"): brilho em volta de fogo, faíscas e texels fullbright.

### Som sem foco e sempre correr

- **`sys_inactivesound 0|1`** (Som): com 0, o mixer fica em volume 0 enquanto a janela não tem o foco do teclado e volta ao `volume` quando o foco retorna.
- **`cl_run 0|1`** (Controles, "Sempre correr"): velocidade de 400 para frente, para os lados e para cima com 1, e 200 com 0. Ainda não há o `+speed` para correr só enquanto uma tecla está apertada.

### Fotos dos mapas no Home

`showShots` põe duas fotos por quadro nos cartões: ler as 48 de uma vez segurava em 0,13 s o primeiro menu aberto numa partida.

### Placar (`scr_scoreboard_*`)

- **`showfrags`** (1): colunas de mortes feitas, mortes, companheiros mortos e suicídios, contadas pelas mensagens de morte. A conta zera na troca de mapa e quando a partida começa; quem entra no meio conta dali em diante. Voltar uma demo também recomeça a conta.
- **`teamsort`** (1): agrupa por time. **`highlightself`** (1): destaca a própria linha. **`fillcolored`** (0): linhas na cor da camisa. **`fillalpha`** (0.94): opacidade do fundo. **`afk`** (1): "(afk)" ou "(chat)" ao lado do nome.
- Os padrões de `fillcolored` e `fillalpha` são nossos; os do ezQuake (2 e 0.7) entram pela importação da cfg. **Espectadores:** `spectator_name` é o texto antes deles (vazio = "Spectators:", espaços = nada); `showtracking` (0) diz quem cada um segue, no formato de `showtracking_format` (`%n` é o nome, padrão " (%n)"), com até `showtracking_namewidth` (15) letras. `showqtvusers` (1; 0 no ezQuake) põe depois deles quem assiste pela QTV, com "(qtv)", pelo `//qul` que o MVDSV manda a quem tem `qul 1` no userinfo (o cliente põe sozinho), ao conectar e a cada mudança. Faltam `nick_*`, `showflagstats`, `proportional`, `wipeout` e `classic`.
- **Lugar e tamanho:** `centered` (1; 0 = encostado à esquerda), `posx` e `posy` (somados à nossa posição, em unidades da tela 2D), `scale` (0.3 a 3).
- **Moldura:** `drawtitle` (1) mostra a linha do servidor, do mapa e do estado; `showclock` (0) põe a hora nela; `borderless` (0 aqui, 1 no ezQuake) tira a borda; `fadescreen` (0 a 1) escurece o jogo atrás. O mapa já aparece sempre no título, por isso `showmapname` não existe.

### Faixa da partida (`hud_match`)

No topo, ao centro: os dois lados, os frags de cada um e o tempo que falta. Substitui o `cl_gameclock` e o `score_*` do ezQuake por uma peça só. `hud_match` 0 desliga, 1 (padrão) mostra nos nossos HUDs, 2 também com `hud_style ezquake`.

- **Lados (`matchSides`, `client/matchstrip.h`):** com `teamplay` e dois times ou mais, a soma de cada time; senão, jogadores. Jogando, o nosso lado fica à esquerda, contra o melhor dos outros. Assistindo, a ordem é por nome, para os lados não trocarem de lugar quando a câmera muda de jogador.
- **Tempo:** do `status` do KTX (`matchClock` em `client.cpp`, o mesmo do HUD de elementos). Fica vermelho no último minuto, vira "+0:12" na prorrogação e dá lugar a "Warmup" ou "Get ready" antes do início. Sem `timelimit`, conta para cima.
- **Assistindo:** o nome de quem a câmera segue fica logo abaixo. A faixa some com o placar aberto e no intervalo.

### HUD de transmissão (`hud_broadcast`)

A tela para quem assiste, com o desenho do modo broadcast do unezQuake (PR 54, no estilo do QHLAN). Fica em `ui/rml/broadcast.rml`, com a fonte Saira Condensed (OFL), e toma o lugar do HUD do jogador.

- **Quando aparece:** `hud_broadcast` 0 nunca, 1 (padrão) nas partidas abertas pela página Broadcast ou por `broadcast HOST:PORTA`, 2 também em demos. Assistir pela página Servers ou por `observe` mantém o HUD do jogador, sem minimapa. `viewer_broadcast [0|1]` liga e desliga na hora, só para o que está aberto, sem mudar o ajuste. Some no intervalo, com o menu aberto e com `hud 0`.
- **Minimapa (`viewer_map`: 0 não, 1 visto de cima, 2 maquete 3D, padrão):** `src/client/minimap.*` desenha o próprio mapa numa imagem de 768x768, em outra thread, uma vez por mapa e vista: paredes de costas somem, a altura dá o tom e `worldCreases` dá as linhas. O cliente marca, 60 vezes por segundo, os jogadores (número do `viewer_cam`, cor do time, direção do olhar, auréola de quad, pent e ring), as mortes dos últimos 4 s e armaduras, mega, RL, LG e poderes. O tempo de volta só aparece em demos de KTX (`ItemClock`). Assistindo ao vivo por conexão direta, o servidor não conta o que está fora de vista: ali os jogadores somem do mapa e os itens ficam sempre acesos. O ângulo da maquete é fixo.
- **Peças:** placar, relógio e mapa, as 5 últimas mortes, os times com vida, armadura e RL/LG, e, do jogador na câmera, nome, poderes, armadura, vida, munição, armas e reservas.
- **Câmeras:** o número ao lado do nome vale em `viewer_cam N`. A ordem é por time e lugar no servidor, para o número não mudar de dono.
- **Poderes:** o tempo conta de quando vimos o jogador pegar. Se ele já tinha o poder ao abrir ou após um salto na demo, aparece só o nome.
- **Ao vivo sem MVD**, o servidor só informa vida e armadura de quem está na câmera e do que o KTX manda dos times; dos outros a coluna fica vazia.
- **Tamanho:** tudo em `vh`, então ocupa a tela igual em qualquer resolução.

### Botões sobre o jogo (`ui/rml/viewer.rml`, `viewer_panel`)

Vêm do demo viewer do unezQuake. Assistindo a uma demo ou a uma transmissão, mexer o mouse mostra o painel por 3 s; `viewer_panel` 0 nunca, 1 (padrão) ao mexer, 2 sempre. A seta do mouse some junto. Ele usa o modelo de dados do menu (`setWatch`), dez vezes por segundo e só quando aparece. Clique e roda em cima dele não chegam aos binds; o teclado sempre vai para o jogo.

- **Demo:** linha do tempo, morte anterior e próxima, pausa, saltos de 10 s e velocidade.
- **Divisão (demos `.mvd` e QTV):** `viewer_split off`, `2` (um de cada time), `mix` (dois de cada), `a` ou `b` (os quatro de um time). Sem times, entram os de mais frags. Com menos de quatro no time, sobra lugar para alguém do outro.
- **Câmeras:** cada jogador, livre, `autotrack` e `viewer_auto [0|1]`. Esse também escolhe quantas vistas há (`Director::layout`): uma com alguém muito à frente ou pouca ação, duas com dois ou três em ação, quatro numa briga grande. Vale por 8 s. Cada vista fica no seu time (`Director::spread`). Não muda o ajuste `cl_multiview`.
- **Peças:** `viewer_hud PEÇA [0|1]`, com `score clock feed team stats weapons ammo powerup pov map`, `all` ou `none`. As escondidas ficam em `viewer_hud_off`.
- **Outros comandos:** `viewer_pause`, `demo_viewer_next`, `demo_viewer_prev`; `viewer_cam N` volta para uma vista só.
- **Mapa de calor (`viewer_heat`, só em demos):** 0 desligado, 1 quem está na câmera, 2 o time, 3 todos. Usa a partida inteira: a leitura da linha do tempo (`demoMoments`) guarda onde cada um estava, vivo, a cada 0,25 s, e `heatMap` desenha por cima do mapa pequeno. `viewer_hud heat` liga e desliga. Não aparece com a tela dividida.
- **Itens pegos:** armaduras e mega health, e RL e LG de quem não tinha. Vêm das estatísticas dos jogadores, então servem também para demos sem KTX. Vermelha e mega viram marcas sob a linha do tempo; a lista inteira está em **Items**, na página Demos. Clicar volta para 3 s antes.
- **Girar a maquete:** `viewer_map left|right|up|down|reset` (com `viewer_map 2`). O ângulo não vai para a cfg. Cada desenho tem nome próprio, e o anterior é solto com `Screens::dropPicture`.
- **Através das paredes (`gl_spec_xray`, padrão 0):** só em demo e QTV, nunca para quem joga nem num servidor ao vivo. `gl_spec_xray_distance` (1500; 0 sem limite). O desenho está em `render.md`.

### Teclas da transmissão (`viewer_keys`, `bind_broadcast`)

Com uma transmissão na tela (página Broadcast, `broadcast HOST`, ou o HUD de transmissão ligado numa demo), os binds de jogo descansam e valem os da transmissão; ao jogar, os de jogo voltam. Não há troca de cfg. `viewer_keys 0` desliga.

- **Padrão:** 1 a 8 câmera do jogador, E e Q próximo e anterior, K quem matou, A automática, S automática com divisão, F livre, Z/X/C/V/B divisão da tela, H HUD, M mapa, W através das paredes, Tab placar, P pausa, J e L morte anterior e próxima, F12 captura. A lista é `Settings::castActions`. Ao vivo, Espaço e o botão esquerdo passam ao próximo jogador; numa demo, Espaço e as setas seguem como antes.
- **Trocar:** Ajustes > Assistir e demos > Teclas da transmissão, ou `bind_broadcast TECLA COMANDO`; `unbind_broadcast TECLA` volta ao padrão. Fica na cfg em `castBinds`, separado de `binds`.
- **Câmera livre:** voa com as teclas de jogo que começam com `+`; elas têm prioridade enquanto ela dura.
- **Ainda valem dos binds de jogo:** captura, console, menu e placar (`Settings::castLine`).
- **Soltar a tecla** roda o par do que foi apertado (`castHeld`), mesmo que a transmissão tenha acabado no meio.

### Vídeo de uma demo (`demo_capture`)

`demo_capture start [SEGUNDOS] [NOME]` e `stop`, como no ezQuake, ou "Record video" no painel. Sem os segundos, vai até o fim da demo ou até o Esc. Grava em `demo_capture_dir` (`qwnext/capture`), sem escrever por cima de outro arquivo.

- **Relógio:** durante a gravação cada volta do laço vale um quadro do vídeo (`demo_capture_fps`, 60), demore o que demorar. Nenhum quadro se perde, nem em 4K. Com menu ou console aberto, ou o mapa carregando, a demo espera e nada é gravado. `clockAhead` guarda a diferença para o relógio real, para o tempo do jogo nunca voltar; o balanço da arma (`cl_bob`) segue esse mesmo relógio. O limite é 480 quadros por segundo.
- **`QWNEXT_UNATTENDED=1`** (variável de ambiente, para gravar por script): o cliente ignora teclado e mouse, não toma o foco e escreve `capture from SEGUNDOS [PAUSED]` na saída quando a captura começa.
- **Som:** o alto-falante para, e o misturador é chamado pelo laço com as amostras exatas de cada quadro.
- **Arquivo (`src/client/video.*`):** AVI com um JPEG por quadro (`demo_capture_quality`, 90) e som PCM, sem biblioteca nova. O JPEG sai de várias threads e entra na ordem. Acima de 1,9 GB continua em `NOME_2.avi`.
- **Imagem:** o que está na janela, no tamanho dela, sem o painel de botões. Mudar o tamanho encerra a gravação.

### Tela dividida (`cl_multiview`)

`cl_multiview` 2 mostra dois jogadores lado a lado; 3 ou 4, quatro quartos; 0 (padrão), um só. Fica em Ajustes, em HUD, e nos botões **Uma visão**, **Duas visões** e **Quatro visões** das câmeras da página Demos.

- **Onde vale:** demos `.mvd` e QTV, em que o servidor conta de todos. Numa demo de jogador, ao vivo por conexão direta, com a câmera livre e no intervalo, a tela fica inteira.
- **Quem aparece:** a primeira visão é a de sempre (`track`, câmera automática). Quem já tem uma visão fica nela; seguir alguém que está em outra troca as duas de lugar. Uma visão vaga vai para o time menos visto e, nele, para quem tem mais frags.
- **Na tela:** placar, relógio, mortes e uma legenda por visão, com nome, vida, armadura e arma, mesmo com `hud_broadcast 0`. Times, mapa pequeno, mira, nomes sobre os jogadores e as cores de dano e de líquido saem, porque são de um jogador só.
- **Som, balanço do corpo e `cl_chasecam`:** só da primeira visão.
- **Formatos (`cl_mvinset`, `SplitLook` em `render/camera.h`):** 0 lado a lado, 2 uma em cima da outra (só com duas), 1 janelas pequenas: a primeira visão ocupa a tela e as outras ficam num canto (`cl_mvinset_corner`, `cl_mvinset_size`). O ezQuake só tem isso com duas visões; aqui vão até três janelas. A janela limpa a profundidade do seu pedaço e é desenhada por cima; na passada dos efeitos, a primeira visão desenha em três recortes em volta delas. Com janelas à direita, a lista de mortes vai para a esquerda.
- **Legendas:** `cl_mvdisplayhud` 0 sem, 1 embaixo, 2 em cima (a da visão que ocupa a tela fica embaixo, longe do placar); `cl_mvinsethud` 0 tira só as das janelas; `cl_mvinsetcrosshair` 1 põe a mira em cada visão.
- **Desenho:** `Renderer::setViews`, uma passada com um recorte por visão (`viewPart`), então brilho, FXAA e FSR rodam uma vez. O ângulo vertical é o mesmo da tela inteira (`partFov`). As sombras redondas são as 32 mais próximas da primeira visão. Cada visão a mais desenha o mapa de novo.

### Gráfico da conexão (`r_netgraph`)

`src/client/nettrace.h` guarda as últimas 256 respostas do servidor e as resume; `src/ui/netgraph.cpp` desenha. Menu HUD, "Net graph". 0 desligado, 1 gráfico e uma linha, 2 com todos os números. `r_netgraph_corner` escolhe o canto (0 embaixo à direita, 1 embaixo à esquerda, 2 em cima à direita, 3 em cima à esquerda) e `r_netgraph_scale` o tamanho. Só aparece conectado; `toggle r_netgraph` numa tecla liga e desliga.

- **Barras:** uma por resposta, a mais nova à direita, dois segundos ao todo. Azul: a altura é o ping. Laranja baixa: demorou mais que as outras. Laranja cheia: o servidor segurou o pacote por causa do `rate` (`svc_chokecount`). Vermelha cheia: resposta pulada.
- **Pulado não é perda certa.** O servidor numera a resposta com o nosso último pacote. Se dois nossos chegam juntos, um número nunca vem, e daqui não dá para distinguir isso de perda. O ezQuake pinta tudo como perda. A perda que o próprio servidor conta (a do placar) aparece em outra linha.
- **A primeira linha é o diagnóstico** (`judge`), o pior problema do momento: servidor calado há mais de 250 ms, pacotes segurados (2%), pulados (3%), ping oscilando (4 ms de uma resposta à outra ou 60 ms sem nenhuma), servidor distante (100 ms) ou conexão boa.
- **"Your moves leave late by":** o quanto os nossos movimentos esperam além dos 13 ms (ver net.md). **"Frame, mean / worst":** o tempo dos quadros, porque uma travada no PC parece problema de rede.

### Companheiros (`hud_team`)

Um cartão por companheiro de time de quem está na tela: cor da camisa, nome, lugar no mapa (`.loc`), arma e duas barras, vida em cima e armadura embaixo, com a cor da armadura. `0` desliga, `1` (padrão) põe à esquerda e `2` à direita, em todos os estilos de HUD. Com `3`, o `hud_style ezquake` mostra o `teaminfo` da cfg do jogador; nos outros valores esse elemento fica escondido, para não haver duas listas.

- **De onde vem:** `watchedNow` (`client.cpp`). Em MVD e QTV, dos stats de cada jogador; jogando, do `//tinfo` do KTX, pedido com `ti 1` no setinfo. Quem não tem informação há mais de 5 s não aparece. Sem `teamplay`, o painel não existe. No KTX, o team overlay é opção do servidor (`k_teamoverlay`): se ele não manda, o painel fica vazio, e o cliente não tenta adivinhar.
- **Leitura rápida:** RL e LG aparecem as duas, porque decidem a partida; sem nenhuma, só a melhor das outras. Vida abaixo de 40 fica vermelha, morto fica apagado, e quad, pent e ring viram Q, P e R. A ordem é a do servidor, para ninguém trocar de lugar.

### Nomes sobre os jogadores (`scr_autoid`)

Níveis do ezQuake: 0 nada, 1 nome, 2 barras de vida e armadura, 3 sigla da armadura, 4 a RL de quem tem, 5 a melhor arma (padrão, a partir de `scr_autoid_weapons`, na ordem de `tp_weapon_order`). Barras, armadura e arma só existem quando se conhece a de todos (MVD e QTV); em QWD e como espectador ao vivo sai só o nome. No menu: HUD, "Over players".

- **Jogando:** como no ezQuake, nada aparece, a não ser com `scr_autoid_ingame 1`: aí os companheiros de time à vista ganham armadura/vida, nome e RL/LG, com os dados do `//tinfo` do servidor.
- **Demais cvars:** `scr_autoid_scale`, `_namelength`, `_barlength`, `_yoffset`, `_weaponicon`, as cores `_healthbar_*_color` e `_armorbar_*_armor`, e `_ingame_namelength`, `_ingame_weapon`, `_ingame_armor_health`. Falta `_proportional`.

- **Quem ganha nome:** só jogadores vivos, ou seja, corpos que vêm dos player states (`number == 0`, `progs/player.mdl`), sem contar quem está sendo seguido, entre 16 e 2000 unidades à frente da câmera.
- **Linha de visão:** um trace do hull 1 do mundo, a caixa do jogador. Frestas finas escondem o nome.
- **Desenho:** `nameTags` (`client/ezhud`) monta quadrados e letras do charset, na escala do HUD, e o `HudPainter` os desenha: um nome que anda não refaz o layout do RmlUi a cada quadro. A posição usa a projeção da câmera (fov horizontal). Só os rótulos da galeria continuam no RmlUi, em pixels do contexto da UI por `data-style-left`/`top`, num elemento filho do `data-for`; no próprio elemento do `data-for` o RmlUi avaliava o estilo fora do item.
- **Colisão:** agora é carregada também para demos, porque a linha de visão precisa dela.
- **O que foi testado:** um rótulo de teste apareceu na posição certa. Em pub1b.qwd, os quadros capturados não tinham jogador visível, então nenhum nome apareceu, o que está correto.

### Mensagens na tela e m_yaw

- **`scr_coloredText 0|1`**: `&cRGB` e `&r` pintam o chat, o console e o texto central, também com as charsets (`colorRuns` divide a linha em pedaços de uma cor). 0 tira as cores.
- **`con_notifytime 1-20`** e **`_con_notifylines 0-16`** (Interface): quanto tempo e quantas mensagens do servidor ficam na tela.
- **`m_yaw`**: graus por pixel no eixo horizontal, por unidade de sensibilidade; o padrão é 0.022 e negativo inverte.

Um teste de unidade cobre todas as opções novas do menu: cada uma precisa sobreviver a parse e serialize, e valores fora da faixa mantêm o padrão.

### Aba HUD

Os Ajustes ganharam a aba "HUD", entre Vídeo e Controles, nos três temas. Ela reúne HUD, nomes sobre os jogadores, relógio, contador de fps e mira, e a aba Vídeo fica só com imagem e efeitos. O selftest da página clica em `#tab-hud` para achar a linha do HUD.

### Placar: times e espectadores

- **Times:** quando há dois times ou mais com nome, aparece uma faixa acima da lista com o total de frags e o número de jogadores de cada um, do maior para o menor.
- **Espectadores:** embaixo aparece "Espectadores: N" (`*spectator 1` no userinfo).

Em pub1b.qwd aparecem 10 jogadores e 1 espectador. Essa demo tem um time só, então a faixa de times não aparece, como deveria.

### Velocímetro (`show_speed`)

Fica na aba HUD. Mostra a velocidade horizontal de quem está sendo seguido, em unidades por segundo, logo abaixo da mira. Demos `.qwd` não guardam a velocidade dos outros jogadores, então ali o valor fica em 0.

### Cor da mira (`crosshaircolor`)

`crosshaircolor 0-5` escolhe entre branca, vermelha, verde, amarela, ciano e rosa. A opção fica na aba HUD como "Cor da mira" e é gravada no `qwnext.cfg`. A cor vai por `data-style-color` num `span` dentro de `#cross`.

### Tamanho da mira (`crosshairsize`)

`crosshairsize` multiplica o tamanho da mira, de 0.1 a 20, com o mesmo sentido do ezQuake (padrão 1). Os `qwnext.cfg` antigos guardavam 1 a 4 em passos de 50%; um número sem ponto no arquivo ainda é lido assim, e o que gravamos sempre tem ponto. No menu fica na aba da mira, junto das formas prontas de `crosshairvec` e, com ela ligada, uma linha para cada medida. A posição de `#cross` agora usa `transform: translate(-50%, -50%)`, então a mira fica no centro da tela em qualquer tamanho.

### Ping (`show_ping`)

Quando você está jogando, o ping aparece ao lado do contador de fps, na mesma caixa. O valor vem das atualizações do placar que o servidor manda (`players[playernum].ping`). Testado como jogador no KTX local: a caixa mostrou "155 ms ping".

### Partidas do hub

A página Demos tem dois botões: "My demos" e "From the hub" (comando `demo_hub on|off`). O segundo mostra as últimas demos de `https://hubapi.quakeworld.nu/v2/demos`; um clique baixa a demo para `demo_dir/hub` e já toca. Se você entrou numa partida enquanto baixava, ela só fica salva.

- **Rede:** nada é pedido antes de abrir a lista, e a lista no máximo uma vez por minuto. Quem baixa é o `curl` do sistema, o mesmo caminho do atualizador (`downloadArgs`), fora do laço do jogo.
- **Segurança (`src/client/hub.*`):** o nome do arquivo só vale se for simples, em ASCII, terminado em `.mvd` ou `.qwd`; o endereço, só http ou https e terminado no mesmo nome. A lista tem limite de 4 MB e a demo, de 256 MB. O arquivo só ganha o nome final depois de completo.
- **Mapa que falta (`demo_getmaps`, padrão 1):** ao abrir uma demo de um mapa que não está na pasta, `fetchMap` o busca em `https://maps.quakeworld.nu/all/`, confere se é mesmo um BSP, grava em `qw/maps` e abre a demo de novo. Cada mapa é pedido uma vez.
- **Jogos ao vivo:** ficam na página Transmissão, que pergunta direto aos servidores. A linha com "QTV" abre a partida pelo QTV do servidor (`demo.md`, "QTV ao vivo"); sem ele, entra como espectador. Em Servidores, o botão "Watch over QTV" faz o mesmo e mantém o HUD do jogador.

## Escolhas à vista em Ajustes

As linhas largas (`words` em `screens.cpp`) mostram todas as opções como botões. `Swatch::look` diz como cada uma é desenhada: palavra (vazio), `letters` (as maiúsculas de um charset, recortadas da própria imagem), `mark` (a figura de uma mira) e `font` (o nome escrito na própria fonte).

- **Vídeo:** predefinições (`gfx_preset`), toda a arte (`r_newart`) e resetar ou desfazer (`cfg_reset`).
- **Mira:** desenho, figura (`crosshairimage`), tamanho e cor. Escolher uma figura com a mira desligada também a liga.
- **Fontes e charset:** a fonte de texto e o charset do console, do chat e do HUD (`gl_consolefont`; `off` volta à fonte de texto). As figuras vêm de `qw/textures/charsets`. Charsets, figuras de mira e skins de jogador mostram a imagem até 64 arquivos (`kMostPictures`); uma pasta maior vira nomes com setas, para não esgotar as 1024 texturas do menu.
- **HUD:** as figuras dos elementos (`hud_pictures`).
- **Cores do mapa:** a cor dentro dos líquidos tem o botão "Off" (`v_contentblend 0`).

### Linhas que só existiam no console

Controles: `cl_weaponpreselect` (0 a 4), `cl_weaponhide` e `cl_weaponhide_axe`, `cl_smartjump` e as teclas das demais mensagens de time (`tp_msg*`). Efeitos: `v_damagecshift`, `cl_bonusflash`, `r_powerupglow`, `cl_backpackfilter`. Interface: `ignore_spec`, `ignore_opponents`, `ignore_flood`.

A linha de uma ação mostra também a tecla que chega nela por um alias do jogador (`leads`, até três níveis): `weapon 7 3`, `+fire 7` ou `+rl` contam como a tecla do lança-foguetes.

### Contraste, aceleração, volumes de chat e confirmação ao sair

- **`v_contrast 1..3`** (Vídeo): multiplica a cena 3D depois da gama (`look.x` no buffer de luzes dos shaders); HUD e partículas ficam de fora.
- **`m_accel`** (Controles, "Mouse acceleration"): valores simples da aceleração clássica. Uma curva (`m_accel_type` 1 a 7) posta no console não marca nenhum botão, e escolher um botão a desliga.
- **`s_mm1_volume`, `s_mm2_volume`, `s_spec_volume`, `s_otherchat_volume`** (Som).
- **`cl_confirmquit`** (Interface): 2, o padrão, só no meio de uma partida; 1 sempre; 0 nunca. O próprio botão vira "Really quit?" por quatro segundos e um segundo clique sai. O comando `quit` não pergunta.

### Monitor e janela (Vídeo)

- **Volumes em barra:** o volume geral e os quatro das mensagens (aba Som) usam a mesma barra de 20 passos dos efeitos (`bar`), na cor de cada tema. As opacidades da água e do console também. "Figura da mira" e "Escolha um charset" só aparecem quando há imagens para escolher.
- **Maiúsculas com acento:** o `text-transform: uppercase` do RmlUi só conhece a-z ("INíCIO"). Um texto do .rml que começa com U+2061 é traduzido e passado a maiúsculas por nós (`TranslateString`); é o que fazem as abas dos temas esports e industrial.
- **`vid_vulkan_device`** (menu Vídeo, "Graphics card"): qual placa, na ordem da lista; -1 (padrão) escolhe a dedicada. É a única opção de vídeo que só vale na próxima abertura: tudo que está na memória da placa pertence a ela. Um número que não serve volta ao automático.
- **`vid_displaynumber`**: -1 deixa com o sistema (padrão), 0 é o primeiro monitor. Troca na hora, também em tela cheia.
- **`vid_win_borderless 1`**: janela sem moldura.
- **`vid_win_save_pos`, `vid_win_save_size`** (ligados): a janela volta ao lugar e ao tamanho de antes, guardados em `vid_xpos`, `vid_ypos`, `vid_win_width` e `vid_win_height` um segundo depois da última mudança. O lugar só vale se o monitor ainda existe. `--size` e os testes não usam nem gravam.
- **`vid_flashonactivity`** (ligado): o botão na barra de tarefas pisca quando alguém escreve ou a partida começa e o jogador está em outro programa.

### Luz do mapa, neblina e formato das capturas

- **`gl_modulate 0.5..3`** (Vídeo, "Light of the map"): multiplica só a luz gravada no mapa (`look.y`). O teto continua sendo o dobro da textura.
- **`r_fx_fog`** (Mapa, "Fog"): 0 desligada (padrão), 1 em todo lugar, 2 só com os olhos dentro de líquido. `r_fx_fog_model` 0 usa `r_fx_fog_start` e `r_fx_fog_end`; 1 e 2 usam `r_fx_fog_density`. A cor vem de `r_fx_fog_color_air`, `_water`, `_slime` ou `_lava`, e `r_fx_fog_sky` diz quanto dela o céu pega. A conta fica no fim de `world.frag`, pela profundidade; partículas e brilhos não recebem neblina. A neblina gravada no mapa (`r_fx_fog_usemap`) não é lida.
- **`sshot_format`**: `png`, `jpg` (qualidade em `image_jpeg_quality_level`) ou `tga`.

### Partículas e balanço (Efeitos)

- **`fx_amount` 0..3, `fx_size` e `fx_time` 0,2..3**: quantidade, tamanho e duração, aplicados em `Effects::take` a tudo o que os nossos efeitos emitem. Peças únicas (clarão, onda, marca, fita do rastro) não são multiplicadas nem somem; as tochas do mapa ficam como são.
- **`fx_explosion_color`, `fx_trail_color`, `fx_blood_color`** ("R G B", vazio = como feito): `dye` troca só a parte colorida. O branco do calor e o cinza da fumaça continuam.
- **`cl_bob`** agora usa os números do Quake (0 a 0,1; padrão 0,02), com `cl_bobcycle` e `cl_bobup`. O antigo `cl_bob 1` vale 0,02.
- Só agem com `r_particles 2`; o conjunto clássico segue o Quake.
- **`gl_weather_rain`** (0 desligada; 1 são 1200 tentativas de gota por segundo): `Effects::rain` sorteia pontos a até 700 unidades do olho, procura a face de céu logo acima (`skyTriangles`: os mapas da id não têm céu no conteúdo, só faces pintadas no sólido), confere que nada está no meio e desce até o chão ou a água. A gota morre onde toca e deixa um anel. Não passa por `fx_amount` nem `fx_time`.
- **Importação da cfg:** `r_explosion_color` e `gl_particle_blood_color` viram as cores acima (o roxo padrão do unezQuake é ignorado), `r_part_density` vira `fx_amount` e `r_part_rain` vira a chuva. Os outros `gl_part_*` e `gl_particle_*` escolhem entre desenhos do ezQuake que não existem aqui.
- **`gl_coronas`** (0 a 2; High e Maximum usam 1): `lamps()` acha no mapa as texturas com "light" no nome e o ponto da parede onde cai o meio de cada repetição delas (nas compridas, o meio de cada metade); a cor vem da parte que brilha sozinha na imagem desenhada, original ou nova. Sem ao menos 1% assim, a lâmpada está apagada e não ganha halo. `Effects::coronas` põe ali uma partícula `Halo`, refeita a cada 0,25 s, puxada para perto do olho para não entrar na parede. Some quando a lâmpada é vista de lado, de muito perto ou a mais de 1600 unidades. Só com `r_particles 2`.

### Arma, câmera e janela (nomes do ezQuake)

- **`r_drawviewmodel`** agora vai de 0 a 1: abaixo de 1 a arma na mão fica transparente (a transparência do poder do anel continua valendo se for maior).
- **`v_viewheight`** ganhou linha em Efeitos. Diferente de 0, substitui o balanço.
- **`cl_smartspawn 1`**: morto, o botão de tiro é enviado como pulo, então renasce sem disparar. O aperto se gasta aí: com a tecla ainda presa na volta, o jogador não atira até apertar de novo. Conferido no dm4 contra bots: antes a munição caía de 25 para 22 logo após renascer; agora fica em 25.
- **`sshot_autoname 1`** põe o mapa na frente do nome da captura. **`vid_minimize_on_focus_loss`**: vazio deixa o SDL decidir.
- Controles lista também `+left`, `+right`, `+lookup`, `+lookdown` e `centerview`.

### Linhas de Ajustes (desempenho)

- As linhas são elementos criados por `Impl::showRows` dentro de `#cfg-rows`, cada uma só com o que mostra (`rowRml`). Linha igual não é tocada; se mudou só a escolha, troca-se a classe `on`. Os cliques passam por um ouvinte só (`RowClick`), que acha a linha pela posição e o botão pelo atributo `n`.
- Antes era um `data-for` com todos os tipos de controle escondidos em cada botão. Trocar de aba levava até 299 ms (Time e inimigo), 234 (HUD) e 197 (Vídeo); agora fica em 1 a 4 ms (dm3, 1920x1080, uma execução).
- As linhas só são recalculadas a cada 100 ms, ou nos 4 quadros seguintes a um clique ou tecla: montar todas custa 3 ms e era feito em todo quadro.
- `RmlUi::prefetch` decodifica em outra thread as imagens de skins, miras, HUD e charsets, e reduz as grandes. A primeira abertura da aba Time caiu de 277 para 30 ms.

## Grade dos ajustes

Os botões de uma linha ficam em colunas de 168dp, quatro por linha (`settings.rcss`). Palavra que não cabe ocupa duas colunas: `showRows` mede a linha depois de desenhada e põe a classe `two`. Ligado/desligado, campo e −/+ têm a largura de duas colunas; setas e barras começam na primeira. `optionsShown` reprova botão fora da coluna ou com texto cortado, e `tests/menu_tabs.sh` roda isso em todas as abas, em inglês e português.

## Comparação com o menu do ezQuake

Contra `src/menu_options.c` do unezQuake, sem contar 25 itens que não se aplicam (reiniciar o vídeo, Qizmo, modos do OpenGL antigo), são 254 itens. Em 31/12/2026: 187 no menu (74%), 29 só pelo console e 38 que não existem. Na 0.1.10 os 29 do console entraram no menu: 216 de 254 (85%). `gl_textureless` não ganhou linha própria: é "Without textures: All" com a primeira cor de pisos e paredes. A meta é cobrir os 254, refeitos do nosso jeito. Entraram também mais 11 que não existiam, com o total em 227 (89%): `msg_filter` (Silence), `ignore_qizmo_spec`, `scr_conspeed`, tamanho das letras do console (`con_textsize`, no lugar de `r_conwidth` e `r_conheight`), `s_khz`, `s_desiredsamples`, `mvd_autotrack_lockteam`, `log_readable`, `r_tracker_align_right` e `cl_r2g`, que agora vale também sem o módulo do servidor. A linha de `s_desiredsamples` só aparece fora do Windows: lá o sistema entrega sempre 10 ms, pedindo 128 ou 1024 amostras (medido em 01/01/2027).

As seis opções da tela dividida e as duas do domínio do mapa, `freelook`, `scr_conback` e `con_completion_format` entraram depois da 0.1.10: 238 (94%). As 16 últimas vieram em 01/01/2027 e fecham a lista: 253 dos 254. Como cada uma ficou:

- **Com linha própria:** `r_farclip` (só aumenta: 16384, 32768 ou 65536; valor menor, como o 4096 do ezQuake, vale o normal), `gl_simpleitems_orientation`, `gl_flashblend` (bola de luz em partículas; exige os efeitos próprios), `cl_hudswap` (placas e League), `cl_sayfilter_sendboth`, `con_funchars_mode`, `mvd_status`, `scr_cursor_sensitivity`, `r_tracker_images` (no lugar de `cl_useimagesinfraglog`), `r_bloom_tonemap` (no lugar de `vid_framebuffer_hdr_tonemap`) e `cfg_folder game|home` (no lugar de `cfg_use_home`).
- **Menu dentro do jogo:** em vez de outro menu, uma fila na Início com Pronto, Não estou pronto, Entrar, Só assistir e Sair (`#hm-game`, nos três `home.rml`), enquanto há jogo aberto. `menu_ingame 0` tira.
- **Já cobertas por outra linha:** `vid_framebuffer_hdr` (o Bloom já desenha em ponto flutuante), `gl_lightmode` ("Light of the map: Darker") e `cl_earlypackets` (sempre se usa o pacote mais novo; não há o que ligar).
- **Fica de fora:** `cfg_use_gamedir`, uma cfg por pasta de mod. Aqui a cfg é uma só para todos os mods; para trocar há as configs com nome.

`cfg_folder home` copia tudo de `qwnext/configs` para `%APPDATA%/QWNext/configs` (Linux: `$XDG_CONFIG_HOME/qwnext/configs` ou `~/.config/qwnext/configs`) e deixa `in-home.txt` na pasta do jogo, que `settingsFile` lê ao abrir. Arquivo diferente que já estava no destino fica como `.old`; nada é apagado. Com `--config` a troca é recusada.

`scr_cursor_sensitivity` diferente de 1 prende o mouse no menu e desenha uma seta nossa no lugar da do sistema; com 1 nada muda.
