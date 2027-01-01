# Roteiro: ficar e continuar à frente do ezQuake e do FTE (Capítulo 8)

Data: 2026-12-24. Base: código do QWNext, ezQuake/unezQuake de 23/12/2026 (`upstream/master`) e FTE de 04/06/2026 (`f937b9d`).

**Estado da revisão cruzada:** a análise do Claude está completa. A do Codex (`gpt-6.3-astra`) foi interrompida pelo limite de uso da conta antes de escrever a resposta. Dela só entraram três achados, todos conferidos no código: a espera de 8 ms ao vivo, a cobertura do importador e o `--selftest` que redimensiona a janela. **O cruzamento completo ainda falta**, e a ordem abaixo pode mudar com ele.

## Estado em 26/12/2026 e o que falta para a versão estável

As seções 1 a 4 descrevem o ponto de partida, em 24/12. Desde então:

| Fase | Feito | Aberto |
|---|---|---|
| 1, jogar sério | J1 a J9 | Combinar o ruleset com as ligas (D2) |
| 2, latência | L3 na AMD (Anti-Lag 2), gráfico da conexão | L2, L4 (medir do clique à tela), L5, Reflex numa placa NVIDIA |
| 3, visual | V1, V2 (sem o formato HDR), V3, V4, V5, V6, V7, V8 e MD3 | IQM, V10 |
| 4, interface e demos | H1, H2 (linha do tempo), H4 (várias câmeras), foto da tela, câmera automática, HUD de transmissão com mapa pequeno, mapa de calor, vídeo de demos (H3), demos do hub (H5), protocolo QTV ao vivo | |
| 5, engenharia | E1, E2, E4, E5 (falta testar num Steam Deck) | E3 (dividir `main()`) |

**A versão estável sai quando tudo isto valer:**

1. As verificações da seção 6 passam na mesma versão, com `fuzz-files` sem queda.
2. Uma demo inteira toca com ASan e UBSan sem erro nem vazamento.
3. O `--timedemo` no Windows fica no limite da seção 6 contra a última versão aceita.
4. Partidas reais, de quem testa o pacote completo, sem queda do programa e sem defeito que atrapalhe o jogo.
5. O usuário aprova a publicação.

Os itens abertos da tabela são melhorias e não seguram a versão estável.

## 1. Conclusão

*Escrita em 23/12/2026, antes das fases abaixo; o estado de hoje está na seção 3.*

O QWNext já desenha bem, mas ainda não é um cliente para jogar uma partida séria. O maior ganho agora não é um efeito novo: é **movimento contínuo**. A câmera do jogador e os adversários só mudam de posição quando sai um comando ou chega um pacote, cerca de 77 vezes por segundo, mesmo com 2700 quadros por segundo. Enquanto isso não mudar, nenhum gráfico vai parecer melhor que o do ezQuake em movimento.

Ordem recomendada: **suavidade, migração da config, visual, HUD e demos**, com a medição automática valendo desde já.

## 2. Corrigido durante a análise

| Defeito | Efeito | Medido |
|---|---|---|
| `SDL_Delay(8)` em todo quadro ao vivo (condição `!demo` no fim do laço) | Quem jogava ficava preso em cerca de 90 fps, com até 8 ms a mais de atraso. O `--selftest` pulava a espera e escondia o defeito | dm6 ao vivo, 1920x1080, 12 s: de 1068 para 32417 quadros |
| `cl_maxfps` esperava depois de ler o mouse | A espera virava atraso de mira | Agora espera antes de ler a entrada |
| Água opaca sem gravar profundidade | Num servidor com `watervis 0`, explosões submersas apareciam por cima da água, o que é vantagem indevida | Antes: 140 mil pixels vazando. Agora: 0 |
| `watervis nan` liberava a transparência | Mesmo tipo de vantagem | Vale 0, como no ezQuake |
| O cliente caía quando o servidor encerrava a conexão (faltavam chaves num `if`, desde 23/12) | Expulsão, queda do servidor ou mapa recusado fechavam o jogo | `tests/live/kick.sh`. O compilador agora trata esse engano como erro |
| A soma de verificação do mapa não era a do ezQuake | Um servidor com o mapa refeito para água transparente, ou com os mapas GPL, recusava o nosso `dm3` original | O `dm3` original entra num servidor com o `dm3` GPL |
| Impactos e explosões sem som; arma cortada pela parede | O cliente precisa tocar os sons das entidades temporárias; a arma usava a mesma profundidade do mapa | Corrigidos em `ce059d6` |
| Tudo andava em passos de 13 ms, a qualquer fps | O jogo não parecia liso, e o raio mudava 10 vezes por segundo | `src/client/motion.cpp`, com teste a 1000 quadros por segundo |
| A física da previsão era a de 1999, arredondava a posição a cada comando e ignorava os avisos do servidor | A nossa posição errava 0,4 unidade em média e até 22 em degraus e pulos seguidos; ao vivo isso é tremor | Porte do MVDSV atual: média de 0,02 a 0,05 (`tests/live/predict.sh`) |
| Demo de jogador tocava com a mira parada, e a nossa gravação salvava a mira zerada | Demos em primeira pessoa inúteis | `testRecordedAngles` |
| `svc_maxspeed`, `svc_entgravity`, `svc_setpause` e `svc_intermission` descartados | Predição errada quando o modo muda a velocidade, na pausa e no fim da partida | Aplicados |
| Botões direito e do meio trocados nos binds | O `MOUSE2` importado do ezQuake ia para o botão do meio | Corrigido no código; falta conferir com um mouse de verdade |

## 3. Onde estamos

| Área | Situação | Prova |
|---|---|---|
| Sensação de jogo | **Feito; falta o julgamento em partidas reais** | A própria câmera, os outros jogadores e os projéteis andam a cada quadro (`client.md`, "Movimento" e "Predição") |
| Retorno de dano | **Em dia** | Clarão de dano, itens e powerups, com força ajustável (`client.md`, "Dano, itens e powerups na tela") |
| Migração da config | **Em dia no que mais se usa** | `importcfg` com relatório, scripts, `weapon`, aliases gráficos e página no menu (`client.md`). Em 26/12/2026, das 587 variáveis que mudam de uma config para outra nesta máquina (76 arquivos, sem `hud_*` nem `sv_*`), 281 são aproveitadas; das `hud_*` que mudam, 706 de 915. A primeira contagem, 12 de 526, foi feita de outro modo e não se compara com esta. O resto é sobretudo de outros menus, joystick, voz, partículas do ezQuake e servidor |
| Jogo em time e liga | **Em dia no código; as ligas ainda não nos conhecem** | `.loc`, mensagens de time, quadro do time, rulesets e respostas `f_*` (`client.md`). Falta combinar com as ligas (D2) |
| Partículas, bloom e água | **Diferencial nosso**, falta comparar lado a lado | Partículas calculadas na GPU (`src/render/fx.vert`). As do ezQuake (`r_particles_qmb.c`) e do FTE (`p_script.c`) são calculadas na CPU |
| Iluminação e texturas do mapa | **Em dia** | Texturas externas, luma, `.pk3`, MD3, texturas animadas e luz colorida do mapa (`.lit`). Falta o formato HDR do BSPX |
| Nitidez da imagem | **À frente do ezQuake oficial** | Filtro anisotrópico, MSAA, FXAA, FSR 1 e FSR 2. DLSS escrito, sem teste numa RTX |
| Luz em tempo real, refração, decalques | **Atrás do FTE na luz em tempo real (V10)** | Refração, espuma e reflexo na água desde 26/12/2026; marcas nas paredes feitas (V5) |
| Demos e transmissão | **Em dia; à frente na tela dividida e na linha do tempo** | QTV ao vivo desde 26/12/2026 (`demo.md`, "QTV ao vivo"), testado num duelo real. Tela dividida, câmera automática, foto e vídeo. |
| Desempenho | **Empate com o ezQuake (1 demo na frente, 1 atrás), atrás do FTE** | 26/12/2026, 4on4 do dm3 a 1920x1080 numa RX 6800 XT: ezQuake padrão 3395 fps, QWNext competitivo 3515 e 3594 (`render.md`, "Contra o ezQuake"). Com `pub1b.qwd`, no mesmo dia, mediana de três: FTE 4358, ezQuake 3504, QWNext competitivo 3413 (seção 6) |
| Processo | **Em dia** | CI passando em cada envio: ASan e UBSan, fuzz, imagens de referência e pacote Linux |

## 4. Fases

Esforço: P pequeno, M médio, G grande. Cada item só termina quando o teste da última coluna passa.

### Fase 1: dá para jogar sério

| ID | Entrega | Esforço | Como provamos |
|---|---|---|---|
| J1 | Câmera própria contínua: prever também o comando em formação, a cada quadro | M | Correndo em linha reta, a posição muda em pelo menos 95% dos quadros. O erro médio em `join.sh` continua em até 0,5 unidade |
| J2 | Interpolar jogadores, foguetes e portas entre pacotes, ao vivo e em MVD, sem interpolar teleporte | M | A mesma medida, em adversários e projéteis |
| J3 | Suavizar degraus e erro de predição | P | Escada do dm3 sem salto acima de 4 unidades entre dois quadros a 1000 fps |
| J4 | `importcfg` aproveita tudo o que já temos e explica o resto | P | As 26 variáveis hoje ignoradas entram, com teste unitário por nome |
| J5 | Comando de arma com ordem de reserva (`weapon 7 8 5`), com scripts comuns do ezQuake convertidos | M | Binds reais de arma das 49 configs funcionam sem edição |
| J6 | Clarão de dano, item, quad, pentagrama e água, com intensidade ajustável, e indicador de direção do dano | P | Captura por evento. Em 0, imagem idêntica à atual |
| J7 | `.loc`, relatórios de time nativos e quadro do time | G | Mensagens iguais às do ezQuake para o mesmo estado, em 4on4 no KTX local |
| J8 | Ruleset e respostas `f_version`, `f_ruleset` e afins | M | Combinado antes com quem administra as ligas (decisão D2). Identificar-se sempre como QWNext |
| J9 | Outros jogadores sólidos na predição, `if`, `set` e macros mais usadas | M | Encostar num adversário não faz a câmera tremer. Aliases reais rodam |

### Fase 2: latência e quadro estável

| ID | Entrega | Esforço | Como provamos |
|---|---|---|---|
| L1 | Comparação automática dos três clientes (`tools/bench.sh`), usando `--timedemo` | P | Tabela com mediana, 99% e 99,9% na mesma demo, janela e máquina |
| L2 | Tela cheia sem passar pelo compositor do Windows | M | Medido em 26/12/2026 e descartado: a tela cheia exclusiva dá os mesmos fps, a espera é do driver (`render.md`, "Onde vai o tempo") |
| L3 | Poucos quadros em fila, com `VK_KHR_present_wait` e `VK_AMD_anti_lag` ou `VK_NV_low_latency2` quando houver | M | Atraso do clique até a apresentação, em ms, com e sem |
| L4 | Medidor na tela: tempo de CPU, de GPU e atraso de entrada | P | Bate com uma ferramenta externa |
| L5 | Menos chamadas por quadro e corte do que está fora da vista | M | Ganho em placa integrada. Sem perda na RX 6800 XT |

### Fase 3: visual acima dos dois

Em ordem de diferença a olho nu em dm3, dm6 e aerowalk, na minha estimativa. Pode andar junto com a fase 1.

| ID | Entrega | Esforço | Observação |
|---|---|---|---|
| V1 | **Feito em 2026-12-24.** `.pk3`, texturas externas e camada luma | M | Libera os pacotes que os jogadores já têm |
| V2 | Luz colorida do mapa: `.lit` e BSPX (`RGBLIGHTING`, `LIGHTING_E5BGR9`) | M | Base para tudo o que vem depois |
| V3 | **Feito em 2026-12-24** (`render.md`, "Nitidez"). Filtro anisotrópico e antisserrilhado | P | Nitidez no chão e nas bordas. Desligado no competitivo |
| V4 | Sombra de contato sob jogadores e itens | M | Tira a impressão de que flutuam |
| V5 | Marcas de explosão, tiro e sangue nas paredes | M | Combina com as partículas novas |
| V6 | Água com refração, reflexo e espuma na borda; efeitos submersos atenuados | M | Hoje a explosão submersa aparece com força total na água transparente, como no ezQuake |
| V7 | Brilho de quad e pentagrama no corpo, contorno de jogador | P | O contorno depende do ruleset |
| V8 | Céu em skybox e névoa do mapa | P | Nuvens com volume já prontas (`r_sky3d`), nas cores do céu de cada mapa. Nem o ezQuake nem o FTE têm |
| V9 | Modelos MD3 e IQM | M | |
| V10 | Luzes do mapa em tempo real com sombra, num modo cinema | G | Só depois de V2 e V4. Nunca no competitivo |

### Fase 3B: arte nova (pedido de 24/12/2026)

Refazer do zero as texturas e os modelos das armas: fiéis às formas e às cores do Quake, com detalhe e materiais atuais, para telas 4K. **O visual antigo continua disponível**, com escolha por categoria. A arte será feita com o Codex; o código que a carrega vem antes.

| ID | Entrega | Esforço | Como provamos |
|---|---|---|---|
| A1 | **Feito em 2026-12-24** (`client.md`, "Arte nova"); falta a textura comprimida para 4K. Carregar texturas e modelos externos, com a opção clássico ou novo para mundo, armas, itens e jogadores | M | Com "clássico", imagem idêntica à de hoje |
| A2 | **Ferramenta pronta** (`arte.md`). Inventário por uso: primeiro o que aparece em dm3, dm6, dm2, dm4 e nos mapas da comunidade | P | Lista gerada dos `.pak`, com contagem |
| A3 | **Estilo fiel aprovado pelo usuário em 24/12/2026** (`arte.md`). Guia de estilo e uma sala piloto do dm3 aprovada antes do resto | M | Aprovação do usuário |
| A4 | Texturas do mundo com cor, relevo, rugosidade e brilho | G | Sem emendas; 2048 por padrão e 4096 opcional, dentro da memória de vídeo combinada |
| A5 | Armas em primeira pessoa | G | Mesmas posições e animações das originais |
| A6 | Itens, projéteis, mochila e jogador | G | Silhueta e tamanho iguais, por justiça no jogo |
| A7 | Segundo conjunto, totalmente novo: mapas, armas, projéteis e itens (modelos e pinturas) com outra cara, sem seguir o desenho original. Pedido do usuário em 24/12/2026, para depois do conjunto fiel | G | O jogador escolhe entre Quake, fiel e novo; um piloto aprovado antes do resto |

Regra: nada de ampliar ou retocar as texturas originais, que são da id Software. A arte é nova e nossa, para poder ser distribuída.

### Fase 4: interface, HUD, demos e transmissão

| ID | Entrega | Esforço |
|---|---|---|
| H1 | HUD editável em RmlUi e importação das posições `hud_*` mais usadas | G |
| H2 | Linha do tempo com frags, quads e trocas de armadura, e busca instantânea por índice | M |
| H3 | Captura de tela e de vídeo | M |
| H4 | QTV, câmera automática e múltiplas câmeras | G |
| H5 | Partidas ao vivo e estatísticas do hub.quakeworld.nu | M |

### Fase 5: engenharia, em paralelo

| ID | Entrega | Esforço | Motivo |
|---|---|---|---|
| E1 | CI rodando de novo | P | Depende do pagamento ou limite do GitHub, ou de abrir o repositório (decisão D6) |
| E2 | Conferir a olho e reaprovar as referências de imagem; corrigir `invalid.sh` | P | Falham há dias, então ninguém percebe uma quebra nova |
| E3 | Dividir a `main()` de `client.cpp`, hoje com cerca de 1500 linhas, em entrada, sessão, câmera, comandos e testes | M | A espera de 8 ms ficou escondida ali. Fazer antes de J5 e J7 |
| E4 | Fuzzing de BSP, MDL, SPR, PCX, WAV e MVD | M | Hoje só o parser de rede tem |
| E5 | Pacote Linux e Steam Deck, aviso de versão nova | M | |

## 5. Onde dá para vencer os dois

1. **Latência visível e provada.** Não achei uso de `present_wait` nem das extensões antiatraso no ezQuake e no FTE. Primeira entrega: L4.
2. **Efeitos modernos a custo quase fixo.** As partículas já são da GPU. Primeira entrega: V5 pelo mesmo caminho.
3. **Trocar de cliente em um minuto.** Importador que aplica, converte e explica. Primeira entrega: J4.
4. **Relatórios de time sem script.** Ações prontas, configuráveis no menu, em português e inglês. Primeira entrega: um relatório com `.loc`.
5. **Demo como ferramenta de estudo.** Linha do tempo com eventos e busca instantânea. Primeira entrega: H2 com frags.

## 6. Processo para continuar na frente

**Toda mudança precisa passar por:**

| Verificação | Limite que reprova |
|---|---|
| Testes unitários com ASan e UBSan | Qualquer falha |
| Validação do Vulkan | Qualquer mensagem |
| Imagens do modo clássico | Qualquer pixel diferente sem aprovação |
| Entrada ao vivo e troca de mapa no servidor local | Qualquer falha |
| `--timedemo` no perfil competitivo | Mediana mais de 3% pior, ou 99,9% mais de 10% pior que a última versão aceita, em três rodadas |
| Suavidade (depois de J1 e J2) | Menos de 95% dos quadros com posição nova em movimento |
| Documento do módulo | Não atualizado no mesmo commit |

**Medição de desempenho.** O `--selftest` não serve: toca a 4x, pausa, abre o menu e encolhe a janela para 3/4 na metade. Os números de fps publicados antes de 24/12/2026 saíram dele e não valem como 1920x1080. A partir de agora vale o `--timedemo`, com um quadro por instante da demo, como no `timedemo` do ezQuake e do FTE.

Medição de 24/12/2026 na RX 6800 XT, `pub1b.qwd` (primeiros 200 s), 1920x1080, sem v-sync, três rodadas alternadas:

| Cliente | Quadros | fps em cada rodada | Mediana |
|---|---|---|---|
| ezQuake 3.7.0-dev (23/12), config padrão | 30284 | 2324, 2286, 2495 | 2324 |
| FTE (04/06), config padrão, sem som | 15141 | 3297, 3563, 3528 | 3528 |
| QWNext, predefinição `classico` | 30622 | 2505, 2524, 2543 | 2524 |
| QWNext, predefinição `qwnext` | 30622 | 2323, 2577, 2552 | 2552 |

Repetida em 26/12/2026, depois do desenho direto na janela (`render.md`), mesma demo e máquina:

| Cliente | fps em cada rodada | Mediana |
|---|---|---|
| FTE (04/06), config padrão, sem som | 4199, 4447, 4358 | 4358 |
| ezQuake 3.7.0-dev (23/12), config padrão | 3416, 3513, 3504 | 3504 |
| QWNext, predefinição `competitivo` | 3678, 3414, 3388 | 3413 |

Em 31/12/2026, com o Ironwail e o QSS-M, que não tocam `.qwd`: a mesma demo foi convertida para `.dem` (mesma câmera, jogadores, itens e efeitos, um quadro por instante). RX 6800 XT, 1920x1080 sem borda no terceiro monitor, sem v-sync, cinco rodadas alternadas. Vale a mediana.

| Cliente | Desenho | Mediana | Menor e maior |
|---|---|---|---|
| QWNext, visual `competitivo` | Vulkan | 3808 | 3533 a 3925 |
| QWNext, visual `classico` | Vulkan | 3789 | 3542 a 3864 |
| QWNext, visual `qwnext` | Vulkan | 3483 | 3452 a 3504 |
| FTE git-30-c781d13 | Vulkan | 3177 | 2860 a 3408 |
| FTE git-30-c781d13 | OpenGL | 3137 | 2968 a 3153 |
| QSS-M 1.7.0 | OpenGL | 2991 | 2932 a 3175 |
| ezQuake 3.7.0-dev | OpenGL | 2983 | 2874 a 3029 |
| Ironwail 0.8.2 | OpenGL | 2934 | 2877 a 2965 |

Controle, três rodadas com a `.qwd` original: ezQuake 2990, FTE 3103 (OpenGL) e 3083 (Vulkan). O formato da demo não muda o resultado.

**Não prova que somos mais rápidos que o FTE:** em 26/12, com outra janela, ele fez 4358 e nós 3413. Os clientes de fora ficaram todos perto de 3000, o que sugere que quem limita é a entrega do quadro à janela, e não o desenho. Falta repetir em tela cheia exclusiva, num mapa pesado. Os clientes usam o visual padrão deles, sem MSAA no Ironwail e no QSS-M; o Ironwail rodou com uma `SDL2.dll` intermediária que só responde que a janela tem foco, porque sem foco ele dorme. O `gfx_preset` escrito numa cfg só guarda o nome: para medir, as opções vão por extenso.

Nas medições de 24 e 26/12, o FTE e o ezQuake usaram OpenGL. O nosso quadro tem uns 120 µs de placa e 50 de processador; o resto é espera dentro do driver Vulkan (`render.md`, "Onde vai o tempo").

Limites: cada cliente usa o próprio visual padrão, então a cena não é idêntica; o FTE desenha metade dos quadros, porque junta mensagens; o ezQuake precisou de `sys_inactivesleep 0` para não dormir sem foco; com a configuração de um jogador, os números do ezQuake e do FTE mudam.

**Toda semana:** listar os commits novos do ezQuake e do FTE e marcar cada um como adotar, fazer melhor ou ignorar, com o motivo.

**Toda versão:** gerar a matriz de paridade a partir do código (`help_variables.json` do ezQuake contra os nossos comandos e o importador) e a tabela de desempenho dos três clientes. Só dizemos "melhor" na área em que o teste mostra.

### Abertura, mapa e conexão

Em 31/12/2026, no mesmo computador, em janela de 1920x1080, já com a troca de mapa nova. Medianas em milissegundos; um relógio de fora lê o log de cada cliente. Rodadas com outro jogo aberto foram descartadas.

| Cliente | Abrir (n 4 a 5) | Abrir já no dm3 (n 6 a 7) | Trocar de mapa (n 4 a 5) | Conectar (n 7) |
|---|---|---|---|---|
| QSS-M | 429 | 444 | 43 | outro protocolo |
| QWNext | 485 | 772 | 153 | 672 |
| ezQuake | 802 | 2069 | 121 | 631 |
| Ironwail 0.8.2 | 813 | 708 | 38 | outro protocolo |
| FTE OpenGL | 873 | 1117 | 45 | não medido |
| FTE Vulkan | 959 | 1426 | 262 | não medido |
| QWNext com a arte nova | 942 (n 2) | 2439 | 766 (n 2) | não medido |

No QWNext o tempo vai até o último modelo e textura; o mundo aparece um pouco antes (137 na troca, 616 com a arte nova). Conectar só se compara entre QWNext e ezQuake, no mesmo servidor QuakeWorld (mvdsv no WSL, e1m2): Ironwail e QSS-M entraram num servidor NetQuake (1576 e 2561), que tem outro aperto de mão. O FTE não mandou pacote algum com `connect` neste arranjo, causa não encontrada. Depois da segunda passada na carga (render.md, "Troca de mapa mais rápida"), na mesma noite, contra os dois mais rápidos: troca de mapa, quatro rodadas: **QWNext 28**, QSS-M 51, Ironwail 80 (38 na medição de cima: varia muito), QWNext com a arte nova 615. Abrir já no dm3, três rodadas: QSS-M 473, **QWNext 549**, Ironwail 730. **Falta vencer:** a abertura (o QSS-M é uns 80 ms mais rápido) e a primeira carga da arte nova. Terceira passada, ainda na mesma noite (só o QWNext foi medido de novo): **18** com os arquivos do Quake e **243** com a arte nova. Em 01/01/2027, com as texturas rápidas (`r_texturecache`, render.md): **102** com a arte nova.

## 7. O que não fazer

- **Perseguir as 2464 variáveis do ezQuake.** 1120 são de HUD. A meta é o que as configs reais usam.
- **Efeito novo antes de J1 e J2.** Movimento a 77 Hz estraga qualquer efeito.
- **Gravar comandos em várias threads agora.** A CPU gasta cerca de 70 µs por quadro; o peso está na espera da apresentação.
- **Ligar visual pesado no competitivo.** Cada efeito tem chave própria e fica desligado nesse perfil.
- **Copiar código ou arte de outros jogos e clientes.** Só comportamento e princípios, com a origem registrada.

## 8. Pendências desta análise

- Repetir a medição com a configuração real de um jogador e em tela cheia exclusiva.
- A revisão deste documento pelo Astra 6.3 foi dispensada pelo usuário em 24/12/2026: a cota do Codex fica para a arte.
- Comparar as imagens lado a lado com ezQuake e FTE na mesma cena.

## Tecnologias das placas de vídeo (pedido do usuário em 24/12/2026)

| Item | O que é | Estado e caminho |
|---|---|---|
| T1 | AMD Anti-Lag 2 | **Feito** (`r_lowlatency`, `render.md`). Falta medir do clique até a tela |
| T2 | NVIDIA Reflex | Pela extensão `VK_NV_low_latency2`, sem SDK, na mesma chave `r_lowlatency`. Precisa de teste numa placa NVIDIA |
| T3 | FSR 1 | **Feito** (`r_fsr`, `render.md`). Medido: rende a 4K; a 1080p e 1440p, numa placa forte, não |
| T4 | FSR 2 ou posterior, com suavização na resolução nativa | **Feito** (`r_fsr 2`, `render.md`), com o código oficial do FSR 2.2.1. É opção de imagem: custa mais do que economiza numa placa forte. Falta testar em placa integrada e no Steam Deck |
| T5 | DLSS | **Escrito, sem teste numa RTX** (`r_fsr 3`, `render.md`). Entra, por decisão do usuário (24/12/2026): desenvolver como módulo opcional, desligado na compilação padrão, com a biblioteca da NVIDIA fora do repositório. **Antes de distribuir um programa com ele:** a biblioteca é fechada e o QWNext tem código GPLv2+ de terceiros (`pmove`, `chktbl.h`, partículas); mudar a nossa licença não basta, é preciso reescrever essas partes ou ter autorização dos autores. Precisa de uma placa RTX para testar |

Geração de quadros (FSR 3, DLSS 3) fica de fora: aumenta o atraso entre o clique e a tela, o contrário do que este cliente busca.
