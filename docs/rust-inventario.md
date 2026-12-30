# Inventário de paridade C++ → Rust

Referência inicial: `3a6c016`, cliente 0.1.6 preparado. Fundação Rust integrada pela PR #6. Este inventário deve acompanhar novos recursos e correções do cliente C++. Não confundir existência de teste C++ com paridade Rust aprovada.

## Como usar

Cada linha tem um identificador estável. O implementador da etapa correspondente registra a evidência, revisão e cenário executado nesta matriz. Estados: **Pendente** (ainda sem comparação Rust), **Em validação**, **Validado** ou **Diferença aprovada** (com justificativa e aceite explícito). Não remover recursos para fechar uma etapa.

Os nomes `test...` abaixo são funções de `tests/test_main.cpp`, não testes selecionáveis individualmente por CTest. A suíte é executada inteira com `qwnext-tests`. Documentação técnica: `docs/modulos/`. A introdução de `docs/modulos/README.md` ainda descreve o piloto M1 e não representa sozinha o cliente atual; esta matriz usa também fontes e testes atuais.

## Matriz de recursos

| ID | Recurso e fonte C++ | Referência existente / cenário a preservar | Etapa | Estado Rust |
|---|---|---|---|---|
| P01 | Mensagens e extensões: `src/proto/` | `testMsgRoundTrip`, `testSvcBasics`, `testFloatCoords`, `testReplacementDeltas`, `testLimits`; mesmas mensagens/estados e rejeição de truncados | 03 | Validado no corpus sintético da etapa 03; integração com rede/demos ainda pendente |
| P02 | VFS, prioridades, PAK/PK3: `src/fs/vfs.cpp` | `testSafePath`, `testLinkedFolders`, `testGunzip`; busca equivalente e contenção de caminhos | 04 | Validado no corpus sintético da etapa 04 (`assets.cpp` × `examples/assets.rs`); testes de links/gzip de download continuam nas etapas 21/23 |
| P03 | BSP/BSP2, modelos, imagens: `src/world/`, `client/textures.cpp` | `testBspWorld`, `testMdl`, `testSprite`, `testPcxSkin`, `testCollisionRejects`; geometria/dados iguais | 04 | Validado no corpus sintético da etapa 04 (`world::{bsp,mdl,lightmap,textures}`, `image` puro Rust no lugar de `stb_image`) |
| P04 | UDP/netchan/reliable: `src/net/` | `testNetchanReliable`; handshake, perda, duplicação, reordenação e timeout em integração | 06 | Pendente |
| P05 | Browser, busca e rotas: `net/browser.*`, `route.*` | `testBrowserParse`, `testStatusSearch`, `testRoutes`, `testProxyRoute`; mesmos servidores/rotas | 06 | Pendente |
| P06 | QTV e sessão espectador: `net/qtv.*`, `client/live.*` | `testQtv`; conectar, trocar mapa e encerrar ao fim da partida | 06 | Pendente |
| P07 | QWD/MVD, gravação/playback: `src/demo/` | `testDemoPlayer`, `testMvdPlayerinfo`, `testMoments`, `testStuffFilter`; estados/eventos por timestamp, seek e comandos filtrados | 07 | Pendente |
| P08 | Colisão e movimento: `world/pmove.*` | `testBoxCollision`, `testPlayerMove`; comparar posição/velocidade/flags por passo em escadas, rampas, água e plataformas | 08 | Pendente |
| P09 | Input e pulo rápido: `client/live.*`, `app/client.cpp` | `testUsercmd`, `testMouse`, `testBinds`; cenário adicional de soltar/reapertar jump abaixo de 26 ms | 10, 12 | Pendente |
| P10 | Predição/reconciliação: `live.*`, `motion.*`, `ezpredict.*` | `testMotion`, `testOwnView`, `testRecordedAngles`; teleporte, respawn, latência e perda de pacotes | 10 | Pendente |
| P11 | Armas e efeitos previstos: `client/ezpredict.*`, `arsenal.*` | `testWeaponSim`, `testArsenal`, `testEvaluate`; eventos, munição, animação e lightning | 10 | Pendente |
| P12 | QuakeC e CSQC: `src/csqc/`, `client/csqc_host.*` | `testCsqcVm`, `testCsqcStream`, `testCsqcHost`; mesmo bytecode/resultado, falhas isoladas e limites | 09, 15 | Pendente |
| P13 | Console, scripts, binds: `console.*`, `script.*` | `testConsole`, `testScript`, `testBinds`; execução e persistência compatíveis | 05 | Validado no corpus sintético da etapa 05 (`cfg.cpp` × `examples/cfg.rs`); integração com UI na etapa 14/17 |
| P14 | Configs e import ezQuake: `settings.*`, `cfgimport.*` | `testSettings`, `testCfgImport`, `testCfgParts`; salvar/carregar/desfazer/resetar e chasecam equivalente | 05, 17 | Núcleo validado na etapa 05 (`settings`, `cfgimport` com inversão de `cl_chasecam`); telas de ajustes na etapa 17 |
| P15 | Janela, input, pacing: `src/app/`, `client/pacing.h` | `testPacing`, `testMouse`; foco, resize, captura do mouse e frame times no mesmo hardware | 12 | Pendente |
| P16 | Áudio: `client/sound.*`, integração em `app/client.cpp` | `testSound`; posição, volume, eventos KTX e dispositivo real | 12 | Pendente |
| P17 | Vulkan e apresentação: `render/renderer.*` | Job render do CI; validation, resize e lifetime GPU; capturas e tempos CPU/GPU | 11 | Pendente |
| P18 | Mundo, modelos, cores e skins: `client/scene.*`, `assets.*`, `figure.*` | `testPlayerColors`, `testPlayerColorScene`, `testPlayerPresent`, `testVwep`; mesmas posições, modelos e materiais | 13 | Pendente |
| P19 | Luz, céu, partículas e efeitos: `src/render/`, `client/effects.*` | `testLights`, `testLightstyle`, `testSky`, `testParticles`, `testEffects`, `testBeams`, `testWetEffects`; capturas por preset | 16 | Pendente |
| P20 | Outlines, bloom e upscaling: `src/render/` | Capturas de quad/pent de perto/longe e presets; FSR/temporal/DLSS conforme disponibilidade | 16 | Pendente |
| P21 | Menus, temas e fontes: `src/ui/`, `ui/` | `testHub`, `testGallery`, `testVideo`, `testHudPresets`; navegação teclado/mouse, QWLeague e layouts | 14, 17 | Pendente |
| P22 | HUD, scoreboard, charset, minimapa: `ui/hud*`, `client/ezhud.*`, `minimap.*` | `testSbar`, `testEzHud`, `testCharset`; placares e minimapa com jogadores, mortes e itens | 17 | Pendente |
| P23 | Chat, teamplay e respostas f_: `client/chatfilter.*`, `teamplay.*`, `fchecks.*` | `testChatFilter`, `testTeamplay`; corpus `tools/compat/fchecks.tsv` e fluxo em jogo | 18 | Pendente |
| P24 | Transmissão, diretor e multiview: `director.*`, `match.*`, `demo/` | `testDirector`, `testPickViews`, `testDirectorViews`, `testMatchName`; troca de câmera e eventos | 16, 18 | Pendente |
| P25 | Speed Jump e runs: `client/race.*`, `ui/race_view.*` | `testRace`; gravar tentativas, replay, guia, melhores tempos e leitura de runs existentes | 18 | Pendente |
| P26 | Captura de demos/imagens/vídeo: integração app/render | Cenários manuais de gravação e captura, conferir duração, resolução e multiview | 16, 18 | Pendente |
| P27 | Servidor MVDSV e jogo KTX: `src/server/`, `tools/build-server.sh` | Partida local, bots, regras, countdown, placar e fim; comparar eventos com servidor de referência | 19, 20 | Pendente |
| P28 | Downloads e arte: `fs/download.*`, `client/assets.*` | `testDownload`, `testSafePath`, `tests/download_check.cpp`; pausa/retomada, contenção e exFAT/FAT32 | 21 | Pendente |
| P29 | Atualizador: `client/updater.*` | `testUpdater`; falha/interrupção, reinício e preservação de configs em instalação descartável | 21 | Pendente |
| P30 | Pacotes/instalação: `tools/package-*`, `install-linux.sh`, `release.sh` | Windows/Linux, charsets e arte essencial, cópia de PAKs do usuário, hash/versão/commit iguais | 22 | Pendente |

## Dependências e limites da reescrita

| Dependência atual | Local / uso | Decisão a registrar na etapa |
|---|---|---|
| MVDSV (C) | FetchContent no CMake; servidor incorporado | 19: substituir host/serviços, compatibilidade e licença |
| KTX | `tools/build-server.sh`, versão fixada, `qwprogs.*` | 20: distinguir biblioteca nativa/bytecode e preservar regras/bots |
| RmlUi (C++) | CMake e `src/ui/rml.*` | 14: prova de backend, substituição ou ponte transitória |
| SDL3 (C) | CMake e app | 12: integração nativa ou alternativa; listar código fora das garantias Rust |
| FreeType (C) | CMake e fontes | 14: backend de fontes e equivalência visual |
| stb_image (C) | `src/fs/stb_image.cpp` | 04: decodificação segura e compatibilidade de formatos |
| Vulkan / shaders GLSL | `src/render/` e SDK | 11/16: fronteira unsafe, shaders reutilizados e validation |
| AMD FSR e NVIDIA Streamline/DLSS opcional | `src/render/fsr*`, `dlss.*`, opção CMake | 16: recursos, dependências nativas e restrições de distribuição |
| APIs Windows/POSIX, sockets e filesystem | app, net, fs, server | 06/12/21: comportamento por plataforma e contenção |
| Arte, fontes e dados do Quake | `ui/fonts`, pacotes arte-v2, PAKs do usuário | Preservar créditos/licenças; nunca colocar dados comerciais no corpus |

A lista é um inventário de integração, não uma revisão jurídica. Cargo.lock deve registrar dependências Rust novas. Nenhuma ponte FFI torna a biblioteca chamada segura por memória automaticamente.

## Corpus inicial e harness

Arquivos: `tools/compat/fchecks.cpp` (adapter C++), `fchecks.tsv` (golden versionado) e `check.py` (compila, executa e compara). Os cinco cenários são sintéticos, escritos no projeto e não contêm assets de terceiros.

Executar a partir de qualquer pasta, com Python 3 e compilador GCC compatível com C++20:

```sh
python tools/compat/check.py
python tools/compat/check.py --cxx /caminho/para/g++
python tools/compat/check.py --candidate /caminho/para/adapter-rust
```

Contrato do adapter: sem argumentos, stdout TSV UTF-8, uma linha por cenário, campos `entrada`, `pedido reconhecido`, `resposta` (valor `-` representa campo vazio); ordem e bytes iguais ao corpus, fim de linha normalizado pelo harness. Código de saída zero no sucesso. Logs ficam em stderr. Um candidato que divergir ou retornar erro faz o harness falhar. Binários temporários são removidos automaticamente. O harness não conecta em servidores nem carrega PAKs.

| Caso | Entrada | Resultado esperado |
|---|---|---|
| F01 | `f_version` | versão fixa 0.1.6, build `reference`, plataforma `Windows` |
| F02 | `f_version 123` | mesma resposta, sufixo numérico aceito |
| F03 | `f_versionevil` | pedido e resposta vazios |
| F04 | `hello` | pedido e resposta vazios |
| F05 | `f_ruleset` | ruleset `default`, identificação experimental e não certificada |

Os valores fixos não detectam hardware nem dependem da versão do executável compilado: exercitam a API pura `FFacts` e a formatação. A versão real permanece coberta pelo teste Cargo existente. Ao portar fchecks, criar adapter Rust com os mesmos inputs e usar `--candidate`; não copiar o resultado golden como implementação.

## Próximos corpora, nas respectivas etapas

- 03/04: mensagens e arquivos sintéticos válidos, truncados e fora dos limites; reaproveitar builders do teste C++.
- 07: demos sintéticas com estados por timestamp; demos reais somente quando houver direito de uso/redistribuição.
- 08/10: sequências de usercmd com estados por passo e casos de pulo curto, água, escada e teleporte. Registrar política de diferenças numéricas antes de aceitar divergências.
- 11/16/17: capturas com câmera, resolução, preset, assets e versão de driver identificados; métricas CPU/GPU no mesmo hardware.
- 19/20: sequência de eventos de servidor e partida com bots.
- 21/22: fixtures temporárias de instalação/download e falhas injetadas, sem dados do usuário.

## Evidência e limites desta entrega

A comparação inicial de fchecks demonstra comportamento determinístico da referência C++ contra golden. A etapa 03 acrescentou implementação Rust do protocolo, corpus de primitivas/checksums e comparação de snapshots do parser C++ real com Rust em 1.685 pacotes/prefixos sintéticos. Ver [contratos, comandos e limites](modulos/rust.md). O CI dessa entrega valida Windows/Linux. Isso não é comparação de gameplay, render ou performance; as demais linhas continuam pendentes. Testes existentes indicam cobertura disponível, não cobertura completa de cada cenário manual listado.
