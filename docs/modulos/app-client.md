# Cliente com janela (`src/app/client.cpp`, executável `qwnext`)

Primeira versão do cliente do M2: toca um QWD numa janela. O espectador ao vivo vem depois.

`qwnext --basedir DIR [--game qw] --demo FILE.qwd [--track SLOT] [--size WxH] [--validation] [--selftest S [--selftest-eof]] [--timedemo]`

- **`+COMANDO`:** como no Quake, `+map dm3 +fov 110` roda as linhas depois da config e do `autoexec.cfg` (`Options::startLines`).
- **Janela:** SDL3 (`SDL_WINDOW_VULKAN`, redimensionável). As extensões de instância vêm de `SDL_Vulkan_GetInstanceExtensions`, a superfície de `SDL_Vulkan_CreateSurface` na `VkInstance` do renderizador. `Renderer::attachSurface` assume a superfície e a destrói no final.
- **Desenho:** `Renderer::present` desenha exatamente como as capturas e copia a imagem para a swapchain com `vkCmdBlitImage`. Assim a janela e o `qwnext-view` usam o mesmo caminho (critério A6).
  - Swapchain FIFO em UNORM, para não reaplicar sRGB nas cores da paleta.
  - Recriada quando o tamanho muda ou o driver devolve `OUT_OF_DATE`/`SUBOPTIMAL`.
  - Com a janela minimizada (tamanho 0), não desenha.
  - Só um quadro em voo (`ponytail:`).
- **Demo:** `DemoPlayer` avança no tempo real.
  - A cada `svc_serverdata` (primeiro mapa ou troca), `Assets::loadMap` recarrega o mundo e esquece os modelos.
  - `buildScene` dá a câmera; sem jogador atual, a câmera fica onde estava (fallback da M2-D4).
- **Teclas:** Espaço pausa e retoma uma demo gravada; no QTV passa para o próximo jogador, como o `+jump` de quem assiste; Tab passa para o próximo jogador atual, Esc sai.
- **HUD provisório:** o título da janela mostra mapa, origem (demo), estado (playing, paused ou end), tempo da demo e nome do jogador acompanhado. O HUD em RmlUi (M2-D3) substitui isso.
- **`--selftest S`:** toca a demo em 4x durante S segundos de relógio:
  - `QWNEXT_TEST_AT=X,Y` (variável de ambiente) põe a janela do teste nesse ponto da área de trabalho, sem nunca tomar o foco; vale também para `--selftest-page` e `--timedemo`.
  - pausa aos 25% e confere que o relógio da demo não anda até os 35%;
  - retoma aos 35% e confere aos 40% que o relógio voltou a andar;
  - aos 50%, redimensiona a janela para 3/4;
  - sai com erro se algum quadro falhar, se a validação reclamar ou se as verificações de pausa, retomada ou redimensionamento falharem.
- **`--timedemo`:** toca a `--demo` o mais rápido possível, um quadro por instante gravado (`DemoPlayer::nextTime`), como o `timedemo` do ezQuake e do FTE. Ignora `cl_maxfps`, sai no fim da demo e imprime quadros, fps, média, mediana, 99%, 99,9% e o pior quadro em ms. O quadro que carrega o mapa não conta.
- **Esperas do laço:** o `cl_maxfps` espera antes de ler a entrada, para a espera não virar atraso de mira. Sem origem aberta, com a demo no fim ou com o menu aberto, o limite é outro, para poupar CPU e placa: `cl_maxfps_menu` (30 ou mais) ou, com 0, a frequência do monitor. Antes era uma pausa fixa de 8 ms, que deixava o cursor do menu em cerca de 120 fps num monitor de 360 Hz. Até 2026-12-24 ela também valia em toda sessão ao vivo e prendia o jogo em cerca de 90 fps (1068 quadros em 12 s contra 32417 depois da correção, dm6, 1920x1080). O `--selftest` pula essa espera, por isso não acusava.
- **Conexão encerrada pelo servidor:** a sessão some no meio do quadro e o menu mostra o motivo. Tudo o que usa `session` depois do laço de `step` precisa ficar dentro do `if (session)`; entre 23 e 24/12/2026 uma linha fora dele derrubava o cliente em toda expulsão. O GCC agora recusa esse engano (`-Werror=misleading-indentation`) e `tests/live/kick.sh` cobre o caso.
- **Botões do mouse:** o SDL conta esquerdo, meio, direito; o Quake conta esquerdo, direito, meio. `quakeMouseName` faz a troca, então `MOUSE2` é o direito, como no ezQuake.
- **`--selftest-eof`:** com `--selftest S` em modo demo, usa 16x e exige que a reprodução chegue ao fim dentro dos S segundos.

## `client/assets.h`

`Assets` carrega no renderizador o que a cena pede:
- `loadPalette`: lê `gfx/palette.lmp`;
- `loadMap`: carrega BSP, atlas e texturas, com o nome do arquivo e o motivo em caso de erro;
- `resolve(scene, t)`: transforma as entidades em draws. Submodelos `*N` vão direto. Um `.mdl` é carregado na primeira vez que aparece; um modelo que falha é avisado uma vez e depois pulado. Sprites ainda não.

Os lightstyles ficam fixos em normal (`ponytail:`).

## Build

- **Linux:** `libsdl3-dev`.
- **Windows:** MinGW-w64 (`C:/msys64/mingw64`) com Ninja e o Vulkan SDK. O SDL3 (3.4.8, fonte oficial com hash conferido, `FetchContent`) é compilado e embutido no programa, como o runtime do MinGW: não há DLL nossa para copiar, e a `SDL3.dll` de outro cliente na mesma pasta não é usada nem trocada.
- No Windows ainda não compilam a rede (`udp.cpp`), o download (`download.cpp`), o `qwnext-spectate` nem os testes, porque são código POSIX. Portar para winsock antes do modo ao vivo no Windows.

Resultado: `qwnext.exe` no Windows 11, com `pub1b.qwd` e o pak0/pak1 local, em `--validation --selftest 12`: 4151 quadros, 0 mensagens de validação, `CLIENT SELFTEST: PASS`.

## Modo ao vivo (`--connect HOST:PORT`)

O modo ao vivo usa `LiveSession` (`src/client/live.h`), a mesma sessão do `qwnext-spectate` do M1: signon, extensões, download do mapa e reconexão. O código saiu de `spectate.cpp` e foi dividido em `start()`, `step(maxWaitMs)`, `finish()` e `summary()`. O `qwnext-spectate` virou um `main` curto que chama `step(1000)` até o prazo.

A cada quadro, a janela chama `step(0)` até 64 vezes, o que esvazia o socket sem bloquear (`ponytail:`). O mapa é carregado quando a sessão fica ativa e recarregado quando `models[1]` + `servercount` mudam, ou seja, quando o mapa troca. A demo usa a mesma chave. O título mostra `live HOST mapa - connecting` ou `spectating`.

Teste: `ezquakesv` local no WSL com KTX, `dm6` e depois `map dm4` aos 8 s. O `qwnext` roda em `xvfb-run` com lavapipe, `--validation --selftest 16` e um basedir só com pak0, então baixa o dm6 do servidor. Resultado: 3089 quadros, troca para o dm4 e 0 mensagens de validação (`CLIENT SELFTEST: PASS`).

Ainda é só POSIX, porque `download.cpp` usa chamadas `*at()`. A UDP já foi portada para winsock (`src/net/udp.cpp`, Codex). No Windows, `--connect` responde com um erro claro.

## HUD e menu (A5)

O título da janela deixou de servir de HUD provisório. Agora o HUD e o menu de `src/ui/` (veja `ui.md`) são desenhados como overlay em todos os quadros.

- **Sem `--demo` nem `--connect`:** o cliente abre no menu. Ali você digita `host:porta` ou o caminho de uma `.qwd` e confirma com Enter ou com "Abrir / conectar".
- **Origem dada na linha de comando:** se falhar, o processo sai com erro.
- **Origem aberta pelo menu:** se falhar ou cair (QWD corrompido, mapa inválido, servidor desconectou), a mensagem aparece no menu e o processo não sai.
- **Teclas:**
  - Esc abre ou fecha o menu, desde que haja uma origem aberta.
  - Space pausa a demo.
  - Tab passa para o próximo jogador.
- **Troca de origem:** cria um `Assets` novo. Os modelos já carregados no renderizador não são liberados (`ponytail:`, o teto é o pool de 256 skins). Liberar por origem fica para quando trocar for frequente.
- **Selftest:** abre o menu aos 60% do tempo e volta aos 70%. Passou com validação no WSL com lavapipe (demo, e ao vivo de dm6 para dm4) e no Windows nativo (demo).

## Ao vivo no Windows e gamedir do servidor

Com `download.cpp` portado (veja `fs.md`), o modo ao vivo também funciona no Windows. Quando o servidor anuncia um gamedir diferente do `--game`, o cliente recria o `Vfs` e o `Assets` para esse gamedir antes de carregar o mapa. É lá que o download grava os arquivos.

## Achados da revisão do Codex (aplicados)

- **Troca de origem:** chama `Renderer::unloadWorld()` e zera `Scene` e `Camera`. Assim, enquanto a origem nova conecta ou se ela falhar, o mapa antigo não fica na tela.
- **Caminhos UTF-8:** `SDL_main.h` entrega `argv` em UTF-8 no Windows, e `QwdReader`/`QwdWriter` abrem pelo `utf8Path`. Testado com `demo-日.qwd`. Basedir com caracteres fora do ASCII ainda não funciona (`ponytail:` em `qwd.h`).
- **Selftest:**
  - só abre o menu depois de haver quadros com mapa;
  - só volta depois que o menu foi desenhado;
  - falha se o menu ficar aberto no fim ou se nenhum quadro da origem for apresentado.
- **HUD:** são três faixas que não se sobrepõem. Origem e mapa são cortados com `...` (respeitando caracteres UTF-8) e o nome do jogador some se não couber.
- **Primeira execução:** sem `qwnext.cfg` e sem `--size`, abre em tela cheia, na resolução da área de trabalho. Antes abria numa janela de 1280x720, e tudo parecia de baixa qualidade.
- **Esc:** ignora a repetição da tecla segurada.

## Servidor público (A1 ao vivo)

Com `qwnext.exe --connect 45.234.93.70:27500 --validation --selftest 20` no Windows nativo, o servidor brasileiro do hub, no mapa custom `bravado`, mandou o mapa por download. Resultado: 7149 quadros, 0 mensagens de validação, PASS.

## A4 com QWD gravado: `tests/live/m2mapchg.sh`

O teste sobe o ezquakesv/KTX no WSL em dm6 e troca para dm4 aos 8 s. O `qwnext-spectate --record` grava a sessão e precisa registrar `map changes 1`. Depois, o `qwnext-view` renderiza a gravação em dois momentos: em t=3 tem de aparecer dm6, e em t=16, dm4. Nas duas capturas, a validação tem de vir sem mensagens.

Como só há espectador no servidor, o `qwnext-view` agora aceita `--pos` como câmera livre quando a demo não tem jogador para seguir. Sem `--pos`, ele dá um erro claro.

Resultado: `M2 MAPCHANGE: PASS`.

## `--selftest-bad SOURCE` (A7 no mesmo processo)

O parâmetro pode ser repetido. Antes da origem válida, cada origem ruim passa pelo mesmo `openSource` do menu. Se ela abrir e o defeito só aparecer na reprodução, a demo avança do mesmo jeito que no laço de quadros. Cada uma tem de terminar com mensagem e sem origem aberta. Depois, a origem válida roda no mesmo processo.

Testado com QWD ausente, QWD com lixo, QWD truncado e `127.0.0.1:1` (sem resposta): todos foram recusados com mensagem, e o selftest com o pub1b passou.

## `--selftest-capture FILE.ppm` (A1)

Quando o selftest termina, o último quadro de uma origem é renderizado de novo fora da tela, pelo mesmo `recordScene` e com o mesmo overlay, e gravado em PPM. Isso segue o D6: janela e captura usam o mesmo caminho de desenho.

`tests/live/a1_window.sh` usa a captura ao vivo do dm6 e verifica:
- que a imagem acima do HUD tem geometria iluminada (mais de 200 cores e menos de 50% de pixels quase pretos);
- que existe a linha de destaque do HUD.

## `--selftest-do SEGUNDOS:COMANDOS`

Pode ser repetido, em ordem de tempo. Naquele segundo do selftest, o cliente roda a linha como se ela viesse de uma tecla: `+forward`, `+attack`, `impulse 7`, `+right` e qualquer outro comando do console. Serve para jogar com roteiro num servidor de verdade e capturar o resultado. Conte com o menu, que o selftest abre entre 60% e 70% do tempo e que solta os movimentos enquanto está aberto.

```sh
qwnext --basedir DIR --connect HOST:PORTA --selftest 13 --selftest-capture arma.ppm \
  --selftest-do "2:dmm4" --selftest-do "3:impulse 7;+forward" --selftest-do "10:+attack" --selftest-do "10.3:-attack"
```

Prova da arma na mão e dos sons de impacto (24/12/2026, `dm3` original, KTX em `deathmatch 4`): colado na parede, o lançador aparece inteiro; dois foguetes, dois sons de impacto no relatório final.

## Teclado e mouse nos testes

Com `--selftest`, `--selftest-page` ou `--timedemo`, um filtro do SDL (`onlyOwn`) descarta teclado e mouse reais. Só passam os eventos do próprio teste, enviados por `pushOwn`. Sem isso, quem usa o PC mexia no jogador do teste.

## `--selftest-ui SOURCE` (A5)

O cliente abre sem origem, com o menu aberto. O selftest empurra eventos SDL na fila real, como se fosse o usuário:
1. digita SOURCE (`SDL_EVENT_TEXT_INPUT`) e aperta Enter;
2. aperta Esc;
3. clica em "Voltar", nas coordenadas do botão (`Menu::buttonCentre`, convertidas de pixels para pontos);
4. aperta Space e confere que a demo pausou e que o HUD mostra `pausado`, com origem, mapa e relógio; aperta Space de novo e confere que o relógio volta a andar e que o HUD mostra `rodando` (ao vivo, confere o estado `ao vivo`, a origem e o mapa);
5. aperta Esc;
6. clica em "Sair".

Passa se o processo termina pelo botão Sair, depois de apresentar quadros da origem, e sem mensagens de validação. Se o fluxo travar em algum passo, o selftest falha nesse passo.

## Troca de mapa sem a cena antiga (A4, segunda revisão)

Entre um `svc_serverdata` novo e o primeiro frame completo do mapa novo, o cliente descarta o mapa antigo. Isso vale para o signon ao vivo e para o intervalo dentro de uma demo. O descarte faz `unloadWorld`, cria um `Assets` novo, limpa `mapKey`, `camMap` e `scene`, e imprime `map dropped while the next one signs on`. Nesse intervalo, só o HUD aparece.

`--selftest-page servers|demos FILE.ppm` abre o menu naquela aba, espera a lista ficar completa (masters consultados, ou demos listadas), grava a captura, clica na primeira entrada e exige que a origem abra; só imprime `CLIENT PAGE SELFTEST: PASS` se a captura e o clique rodaram. O cliente consulta os masters na primeira vez que a aba aparece e a cada `Atualizar`; o `ServerBrowser::poll` roda em todo quadro e a roda do mouse vai para o RmlUi (`Screens::wheel`).

`--selftest-capture-first MAPA` captura o **primeiro** quadro apresentado daquele mapa, pelo mesmo caminho de desenho. Se esse quadro não aparecer, o selftest falha. Com `CHANGE_TO=dm4`, o `tests/live/a1_window.sh` exige o descarte e a captura do primeiro quadro de dm4, e confere geometria e HUD. Resultados:
- ezquakesv: PASS;
- MVDSV: PASS;
- demo pub1b, na troca de e1m2 para dm3 (`--selftest-eof`): PASS.

## Origens inválidas no laço de quadros (A7)

As origens de `--selftest-bad` entram numa fila e abrem dentro do laço de quadros, pelo mesmo `openSource` do menu. Cada uma precisa terminar sozinha, sem origem ativa e com uma mensagem, em até 10 s. Só depois a origem da linha de comando abre e o relógio das verificações recomeça.

Em uso normal: se a conexão cair, a demo falhar ou o mapa não carregar, `closeSource` fecha a origem (encerra a sessão ou descarta a demo), volta ao menu e mostra o motivo.


O cliente não cria mais o `qw::Font` antigo: a interface toda é RmlUi, então a falta de fonte do sistema não impede a abertura se a pasta da UI tem a DejaVu. `--font FILE.ttf` troca a fonte do corpo da interface.

## `map NOME`: partida neste computador

`map dm3` no console (ou em `autoexec.cfg`) abre o mapa como no Quake. O servidor é **interno, como no ezQuake**: o código do MVDSV é compilado dentro do `qwnext.exe` (`qwserver` no `CMakeLists.txt`) e roda numa thread nossa (`src/server/host.c`). Não abre outro programa nem janela. `src/app/local_server.h` prepara a pasta, espera ele responder com o mapa pedido e conecta como jogador.

- **Uma vez por execução:** o MVDSV guarda tudo em variáveis globais, então ele inicia no primeiro `map` e depois só troca de mapa. Sem ninguém jogando, tira todos e descansa.
- **Erro no servidor:** a saída dele não fecha o cliente. A thread para, e o console pede para reabrir o QWNext. Uma falha de memória dentro dele, porém, derruba o cliente junto, como no ezQuake.
- **Só neste computador:** o servidor escuta em `127.0.0.1`, numa porta livre escolhida na hora (`freeUdpPort`). Ninguém de fora entra, e ele não aparece nos masters.
- **Arquivos do jogo (KTX):** ficam em `qwnext/server/` na pasta do Quake (pacote) ou em `server/`, ao lado do programa, gerados por `tools/build-server.sh PASTA` a partir dos fontes do QW-Group (GPLv2; versão e licença vão junto, em `SOURCE.txt` e `LICENSE-ktx.md`). O binário não entra no repositório. Sem a pasta, o console diz que falta o jogo do servidor.
- **Pasta do Quake:** o MVDSV só lê o mod de dentro dela, então o cliente copia o nosso para `qwnext-ktx/`. Um `ktx/` que o usuário já tenha não é tocado.
- **Configuração:** `tools/server.cfg`, sobre a do KTX: modo ffa, 16 vagas, bots liberados (`addbot`). `k_defmap` recebe o mapa pedido; sem isso o KTX volta ao dm3 enquanto está vazio.
- **Observar os bots:** `observe` no próprio mapa. O KTX recarregaria o mapa dez segundos depois que a última pessoa deixa de jogar, sem os bots; `host.c` liga `k_lockmap` enquanto alguém assiste.
- **Fim:** outro `map`, `disconnect`, abrir outra origem ou sair põe o servidor para descansar.
- **Validação:** o nome só aceita os caracteres usados em mapas, sem `..`, e o mapa precisa existir em `maps/`.
- **Teste:** no Windows, com um basedir novo e `--selftest-do`: museu; dm3, `disconnect`, dm6 e dm4 na mesma execução; mapa inexistente e `../../x` recusados; `quit` com o servidor aberto; nenhum `mvdsv.exe` na lista de processos.

## Teclas, soltura e teste

- A soltura de uma tecla sempre roda a metade `-` do comando, mesmo com o mapa trocando. Sem isso, entrar num portal com W apertado deixava o jogador andando sozinho, e S só anulava o W.
- `--selftest-do "SEGUNDOS:mouse X Y [N]"` move o mouse até X Y em N eventos, `click X Y` clica ali, `mouse+` e `mouse-` apertam e soltam o botão. Todo quadro acima de 8 ms sai no log do selftest, com a parte que demorou e a página aberta.
- `key [Ctrl+|Shift+]NOME` e `wheel N` mandam uma tecla (nome do SDL) e a roda do mouse; servem para testar o editor do HUD.
- `--selftest-do "SEGUNDOS:look PAINEL"` põe a câmera na frente de um painel do museu (`look rl`); `look X Y Z YAW`, em qualquer ponto de um mapa.
- `--selftest-do SEGUNDOS:key+w` e `key-w` apertam e soltam a tecla de verdade, pelo SDL.
- Jogando ou assistindo, o cliente pede `pings` a cada 2 s, como o ezQuake com o placar aberto: o servidor só informa ping e perda a quem pede.

## Demos e Transmissão: páginas separadas

- **Demos** (`demos.rml`, comando `demo_viewer`): lista de gravações e, com uma aberta, o painel dela: linha do tempo (40 trechos, clique para saltar), pausa, ±10 s, velocidade e câmeras.
- **Transmissão** (`cast.rml`, comando `broadcast_viewer`): partidas ao vivo; um clique entra como espectador (`observe`) e o painel passa a mostrar as câmeras.
- As câmeras são o mesmo modelo nas duas (`watch.rml`): jogadores por time com frags, vida, armadura, RL/LG e poderes; clique segue; botões Automática, Livre, Anterior e Próxima. `Screens::setWatch` recebe o estado a cada quadro em que uma das páginas está aberta.
- Comandos novos: `autotrack`, `pause` (na demo, ou pedida ao servidor), `track next`, `track prev`.
- `DemoPlayer::length()` lê os registros do arquivo uma vez para saber a duração.
- O HUD de transmissão do PR 54 do unezQuake está em `ui.md` (`hud_broadcast`). O minimapa (`viewer_map`) e a tela dividida (`cl_multiview`) também estão lá. A lista de mortes navegável é a da página Demos (`demo.md`). Falta, dele: mapa de calor e ligar cada peça por comando (`viewer_hud`).

## Idioma

Inglês é o idioma do código, do console e dos documentos RML (`language en`, padrão). `language pt-BR` carrega `ui/lang/pt-BR.txt` ("English = Português"), que traduz menu e HUD; as mensagens do console ficam em inglês. Texto novo: escreva em inglês no RML ou em `screens.cpp` e acrescente a linha em `pt-BR.txt`.

## Instalar numa pasta do Quake
`sh tools/install-win.sh /c/qwnext` põe o programa, o menu e o servidor local numa pasta que já tenha `id1`, e serve também para atualizar. Não mexe em ajustes, arte, mapas nem demos. Um cliente aberto não atrapalha: o programa antigo vira `qwnext-old.exe`.

## O que vem antes da janela (`src/app/startup.*`)

`Options` guarda as opções da linha de comando, e `Options::parse` as lê e recusa o que não entende ou o que se contradiz. No mesmo arquivo ficam a busca da pasta do Quake (`findBasedir`), o arquivo de configurações (`settingsFile`) e a lista de demos (`listDemos`, `demoBeside`). `main()` só recebe o resultado.
