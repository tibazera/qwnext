# Relatório do piloto M2 (cliente gráfico)

Data: 2026-12-18. Especificação: `docs/07-especificacao-m2.md`. Documentação dos módulos: `docs/modulos/`.

O piloto entrega:

- o binário `qwnext`, com janela SDL3 e Vulkan 1.3;
- o renderizador de BSP29 e BSP2, com lightmaps, lightstyles animados, submodelos e modelos MDL;
- reprodução de QWD e modo espectador ao vivo, com download de mapa e troca de mapa;
- HUD e menu modernos, sem o menu clássico (D13);
- testes offscreen com validação Vulkan.

O código roda em Linux (WSL, com lavapipe) e no Windows nativo (MinGW, com GPU AMD).

## Critérios de aceite

**Piloto M2 aprovado.** A quinta revisão de fechamento do Codex (2026-12-18, commit `2701aab`) aprovou A1–A7 e a segurança do download no Windows. As revisões anteriores bloquearam o fechamento; os itens que elas levantaram estão resolvidos nos commits citados na tabela. Condição aceita: o cliente com janela não roda na CI, porque o ubuntu-24.04 não tem SDL3; os testes dele rodam localmente.

| Critério | Estado | O que existe | O que falta para fechar |
|---|---|---|---|
| A1: espectador ao vivo | Cumprido | `tests/live/a1_window.sh`: janela (xvfb) ao vivo no dm6, sem jogadores (câmera no spawn). O último quadro, lido pelo mesmo caminho de desenho com o HUD (`--selftest-capture`), mostra a sala vista por dentro (377 cores, 7% de pixels quase pretos) e a faixa do HUD. Também rodou no ezquakesv e no MVDSV de referência (Linux), no Windows nativo e no servidor público do hub. | O dm6 do servidor de teste vem sem texturas, então a textura é verificada no A2. |
| A2: mundo, profundidade, entidades, jogadores | Cumprido (local) | `tests/render/a2_local.sh`: câmera e tempos fixos do QWD fixado, regiões de superfície, entidade (itens BSP, agora desenhados), oclusão por parede e jogador, comparadas com referências aprovadas (`--bless`). O jogador muda de posição entre t=130 e t=135. Controle negativo falha como deveria. | Casos de coordenada estendida e RD só têm evidência no protocolo (M1), não na imagem. |
| A3: demo | Cumprido | `tests/live/a3_offline.sh`: o QWD gravado pelo M1 (`m1.qwd`, dm6, 20 s) toca do começo ao fim sem rede nenhuma (`unshare -rn`, nenhuma interface ativa). Os estados do HUD vêm na ordem certa (rodando, pausado, rodando, fim), com o relógio parado na pausa e andando depois de retomar. O pub1b inteiro (10 min, partida ativa) também toca sem rede até o fim (`DEMO=pub1b`, a 16x), com a mesma ordem de estados. Corrigido: no playback, a demo agora também segue o gamedir que gravou (antes só a sessão ao vivo seguia). | — |
| A4: troca de mapa | Cumprido | Transição testada num único processo do cliente (`CHANGE_TO=dm4 tests/live/a1_window.sh`): o servidor troca de dm6 para dm4 ao vivo, o cliente descarta o mapa antigo durante o signon e captura o **primeiro** quadro de dm4 (só o mundo já conta), com HUD e geometria verificados. Passou no ezquakesv e no MVDSV. Em playback, `pub1b` faz a troca e1m2→dm3 no mesmo processo (`--selftest-capture-first maps/dm3.bsp`). A gravação dm6→dm4 (`m2mapchg.sh`) também é reproduzida num só cliente. O dm6 é descartado, o primeiro quadro de dm4 é capturado com a câmera no spawn de dm4 (384 -960 54, yaw 90) e sem nenhuma entidade de dm6 (0 entidades nesse quadro; as de dm4 chegam depois). Sem estado velho: o `svc_serverdata` zera entidades, jogadores, frames e lightstyles (teste unitário). | — |
| A5: interface | Cumprido | `--selftest-ui SOURCE`: o cliente abre sem origem, no menu, e recebe eventos SDL sintéticos pelo caminho real. O fluxo digita a origem, aperta Enter (abrir/conectar), Esc, clica em Voltar, aperta Space para pausar a demo (o HUD mostra "pausado", com origem, mapa e relógio) e Space de novo para retomar (o relógio volta a andar e o HUD mostra "rodando"), Esc, e clica em Sair (o processo termina pelo botão). PASS em demo e ao vivo, no Linux e no Windows (com uma demo de nome UTF-8 e o servidor público do hub). | — |
| A6: referências offscreen | Cumprido | Na CI, com dados sintéticos (D7):
- `golden.sh`: BSP29 contra BSP2, mais referências por região em `tests/render/refs/`, comparadas com a tolerância do D6 (≤2 por canal em ≥99,5% dos pixels) e regeneradas só por `--bless`. As mesmas referências passam no lavapipe (Linux) e na RX 6800 XT (Windows).. Uma regressão que afete os dois formatos ao mesmo tempo falha; o teste negativo confirmou.
- `golden_mdl.sh`: entidade e jogador MDL.
- `golden_d5.sh`: coordenadas além de ±4096 e entidades RD.

Os pacotes de Mesa, loader e validação estão fixados na CI, e a CI falha se o `render-env.txt` divergir das versões fixadas. Local: `a2_local.sh`, com referências aprovadas e regeneradas só por `--bless`. | O cliente com janela não roda na CI, porque o ubuntu-24.04 não tem SDL3. O teste do A7 no cliente roda local. |
| A7: entradas inválidas | Cumprido | Em um processo só do cliente (`invalid.sh` com `QWNEXT_CLIENT`): demos que apontam para mapa ausente, truncado ou Half-Life, e um QWD truncado, passam pelo laço de quadros, um depois do outro, como uma origem aberta pelo usuário. Quando o mapa falha, a origem é fechada e o cliente volta ao menu com a mensagem. Antes, a demo continuava sem mundo. Em seguida, no mesmo processo, uma demo com o modelo do jogador ausente toca (o modelo é pulado com aviso). O `qwnext-view` também recusa cada caso e segue renderizando. Servidor mudo: `--selftest-bad 127.0.0.1:1`. | — |

O que já está sólido: o cliente com janela, a reprodução de demo, o espectador ao vivo nos dois sistemas e o download contido de mapas.

### Segurança do download no Windows (corrigido depois da revisão)

O Codex achou três falhas de severidade alta no `download.cpp` para Windows:
- caminhos eram resolvidos de novo depois de o diretório ser fixado;
- reparse points eram checados pelo nome, e não pelo handle;
- o arquivo temporário era publicado pelo nome depois de fechado.

Correção:
- cada nível é aberto com `NtCreateFile` relativo ao handle do nível pai, com `FILE_OPEN_REPARSE_POINT`;
- o handle aberto é verificado com `FileAttributeTagInfo`;
- o temporário é criado relativo ao diretório fixado e fica aberto, exclusivo, da validação até a publicação, que é um rename pelo handle (`NtSetInformationFile`, `FileRenameInformation` com `RootDirectory`);
- o descarte usa delete-on-close pelo handle;
- nomes de dispositivo do Windows (`con`, `nul`, `com1`…), stems terminados em `.` e gamedirs terminados em `.` ou espaço são recusados em todas as plataformas.

Teste: `qwnext-dlcheck` roda no Windows e no Linux e dá `DLCHECK: PASS`. Ele cobre publicação, bytes publicados iguais aos validados, substituição de arquivo, BSP inválido, ausência de temporários, nomes reservados, e junction/symlink apontando para fora do basedir (recusado, nada é escrito fora). O `dlcancel.sh` continua passando, e o hub ao vivo no Windows baixou `aerowalk` com PASS.

Fica de fora: diretórios acima do basedir não são verificados, porque o basedir é escolha do usuário.

## Evidências contra o servidor de referência (D7)

Servidores no WSL, em `~/qwnext-srv`, ambos com KTX (`-progtype 1 -game ktx`) e `+map dm6`:
- **MVDSV:** `MVDSV 1.20-dev-ezcsqc`.
- **ezquakesv:** fork qw-ctf, que substitui o MVDSV.

A troca de mapa vem do console do servidor (`map dm4`, por FIFO).

| Teste | ezquakesv | MVDSV |
|---|---|---|
| A1: `qwnext --connect`, janela com validação, download dm6 e dm4 e troca | PASS (Linux e Windows) | PASS (Linux: 5149 quadros, 0 mensagens) |
| A4: troca de mapa | Cumprido | Transição testada num único processo do cliente (`CHANGE_TO=dm4 tests/live/a1_window.sh`): o servidor troca de dm6 para dm4 ao vivo, o cliente descarta o mapa antigo durante o signon e captura o **primeiro** quadro de dm4 (só o mundo já conta), com HUD e geometria verificados. Passou no ezquakesv e no MVDSV. Em playback, `pub1b` faz a troca e1m2→dm3 no mesmo processo (`--selftest-capture-first maps/dm3.bsp`). A gravação dm6→dm4 (`m2mapchg.sh`) também é reproduzida num só cliente. O dm6 é descartado, o primeiro quadro de dm4 é capturado com a câmera no spawn de dm4 (384 -960 54, yaw 90) e sem nenhuma entidade de dm6 (0 entidades nesse quadro; as de dm4 chegam depois). Sem estado velho: o `svc_serverdata` zera entidades, jogadores, frames e lightstyles (teste unitário). | — |
| M1: `mapchg.sh` (espectador headless, 2 trocas) | OK | OK |
| M1: `dlcancel.sh` e `rec.sh` | PASS / OK | (não rodado) |

## Ambiente fixado (D6)

- **Linux:** Debian 13 no WSL2, g++ 14.2.0, Mesa 25.0.7 (lavapipe, LLVM 19.1.7), xvfb para a janela.
- **Windows:** Windows 11, MinGW-w64 g++ 16.1.0 (MSYS2), Vulkan SDK 1.4.350 com o SDL3 que vem nele, AMD Radeon RX 6800 XT. O executável é estático: depende só de DLLs do sistema, `SDL3.dll` e `vulkan-1.dll`.
- **Dados locais** (os primeiros 16 hex do sha256; não vão para a CI, que usa só dados sintéticos e GPL):
  - `pub1b.qwd`: `608ddd7c14ff74d9`
  - `m1.qwd`: `8cb9ec33de0c02ef`
  - `id1/pak0.pak`: `35a9c55e5e5a284a`
  - `id1/pak1.pak`: `94e355836ec42bc4`

## Desvios da especificação

1. **RmlUi (M2-D3).** O download da biblioteca foi bloqueado nesta sessão. A interface foi feita sobre o overlay 2D do renderizador, que segue o modelo do `RenderInterface` do RmlUi 6.x: triângulos, cor pré-multiplicada, textura por draw e scissor. Trazer o RmlUi depois exige um backend que traduza as chamadas para `Overlay` e reescrever o menu e o HUD em RML/RCSS. Não é preciso mexer no renderizador. **Decidido pelo usuário em 2026-12-18:** RmlUi 6.3. Ele está integrado, com versão e hash fixados (`34d3e7b`); o menu e o HUD do cliente são documentos RML (`fc3bcec`, `a751cb1`).
2. **Basedir com caracteres fora do ASCII no Windows.** Resolvido depois do piloto: o `Vfs` guarda basedir, pastas e paks como `std::filesystem::path` vindos de `utf8Path`, e o download abre o basedir do mesmo jeito. O `qwnext.exe` reproduziu uma demo com basedir `básé` no Windows (PASS, 0 mensagens de validação). O `qwnext-view` ainda recebe o argv em ANSI (não usa `SDL_main`).

## Pendências conhecidas (fora do aceite)

- Sprites (`.spr`), rastros de partículas e efeitos de luz dinâmica. Céu e água animados, raios e partículas de temp entities entraram depois do piloto (`render.md`, `client.md`).
- Liberar modelos por origem ao trocar de origem várias vezes. O limite atual é o pool de 256 skins.
- ~~O player de QWD ainda não bloqueia `packet` na reprodução.~~ Conferido depois: o `DemoPlayer` não registra tratador de `stufftext` (`src/demo/player.cpp`), então nenhum comando de uma demo é executado, `packet` incluído. Quando a reprodução passar a executar comandos da demo, o `StuffFilter` entra antes.
- O HUD de broadcast do `uq-demo-viewer` (D13) será a referência do próximo HUD.

## Commits do piloto (2026-12-17/18)

Da decisão de API até aqui: `3d1a1c2` … `16313eb` (cliente com janela), `41e79e8` (ao vivo na janela), `2c38b23` (A7), `e60f245` (overlay, HUD e menu), `9282be8` (lightstyles), `6cfdde8` (ao vivo no Windows), `cd32794` (A6), `2c22b9b` (correções da revisão) e `05744ed` (A4 gravado).
