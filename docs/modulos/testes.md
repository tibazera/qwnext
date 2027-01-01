# Testes, fuzzing e CI

## 1. Unitários (`tests/test_main.cpp`, alvo `qwnext-tests`)
- Usam apenas `assert`, sem framework. São compilados com `-UNDEBUG`, então valem também no build de release.
- Ao final imprimem `tests: OK`.

| Teste | Cobre |
|---|---|
| CRC / MD4 | Valor de verificação 0x29B1, MD4("abc") |
| `MsgReader`/`MsgWriter` | Ida e volta dos tipos. O NUL obrigatório não tem teste unitário; o fuzzer o exercita |
| Netchan | Reliable, ack, reenvio com perda |
| svc básico | serverdata, stufftext, baseline, opcode desconhecido |
| `testFloatCoords` | FTEX e MVD1 em baselines, `packetentities` e `playerinfo`, com coordenadas fracionárias além de 4096 e comparação exata |
| `testSafePath` | Travessia de diretórios, caminho absoluto, unidade do Windows, barra invertida e barra dupla |
| `testStuffFilter` | Separação de comandos, retenção, CRLF, aspas, comentário, macro, teto de 8 KiB |
| `testLimits` | Índice de som estático, cursor de soundlist e teto de 4096 estáticas: rejeita além do limite e mantém o alinhamento no limite |
| `testStatics` | `svc_spawnstatic` chega à cena com modelo, quadro, skin e posição, e o modelo 0 fica de fora; a chama das tochas não tem falha em nenhum ritmo de quadros e não é emitida longe |
| `testNewArt` | `.pk3` guardado e comprimido, ordem entre pacotes, solto e novo, arquivo cortado em cada byte e com cada byte trocado; nomes de textura, luma e o que fica de fora; texturas animadas; MD3 válido, cortado e corrompido; as chaves `r_newart_*` |
| `testReplacementDeltas` | Frame RD completo, delta, remoção de um slot vazio, frame fora de ordem rejeitado com estado preservado |
| `testDownload` | Download chunked fora de ordem, duplicado, novo pedido, corte do último bloco, recusa, clássico com `nextdl`, traversal, `gamedir` inválido |

Com `-DQWNEXT_SANITIZE=ON`, tudo roda sob ASan/UBSan com `-fno-sanitize-recover=all`: qualquer diagnóstico aborta o processo.

## 2. Fuzzing (`tests/fuzz_svc.cpp`, alvo `fuzz-svc`)
- Compilação: `CC=clang CXX=clang++ cmake -DQWNEXT_FUZZ=ON`. A biblioteca `qwcore` inteira também é instrumentada.
- A entrada é uma sequência de `[u16 tamanho][pacote]` aplicada a **um único** parser, com sequências crescentes e `deltaSequence` definido como faria o cliente. Assim, os deltas alcançam bases válidas.
- As sementes ficam em `tests/fuzz-seeds/`. Além dos pacotes encadeados de uma demo do dm6, há sequências sintéticas para RD (reinício do mundo e delta), download clássico e chunked (anúncio e bloco) e coordenadas MVD1 em `packetentities` e `playerinfo`.
- Uma exceção é o resultado esperado para entrada ruim. Crash, leak ou UB são os bugs procurados.

```sh
CC=clang CXX=clang++ cmake -S . -B build-fuzz -DQWNEXT_FUZZ=ON -DCMAKE_BUILD_TYPE=RelWithDebInfo
cmake --build build-fuzz -j --target fuzz-svc
mkdir -p corpus
./build-fuzz/fuzz-svc corpus tests/fuzz-seeds -max_total_time=3600 -max_len=65536
```

### Arquivos danificados (`tests/fuzz_files.cpp`, alvo `fuzz-files`)
- Cobre quem lê arquivos vindos de fora: `.bsp`, `.mdl`, `.spr`, `.md3`, `.pcx`, `.wav`, `.loc`, `.cfg`, `.gz`, `.mvd` e `.qwd`. O arquivo ruim precisa ser recusado; queda, estouro ou comportamento indefinido é defeito.
- Com `-DQWNEXT_SANITIZE=ON` o programa estraga arquivos reais sozinho, sem precisar do clang: `./fuzz-files SEGUNDOS SEMENTE ARQUIVO...`. Antes de cada leitura, o arquivo estragado fica em disco, para repetir uma queda. Com `-DQWNEXT_FUZZ=ON` o mesmo código é um alvo do libFuzzer.
- Os arquivos do Quake não entram no repositório: use os do seu jogo. Na CI as sementes são as sintéticas de `tests/render/make_basedir.py`.
- Em 2026-12-26 foram 412 mil arquivos sem queda, depois de corrigir quatro defeitos: tipo de plano usado como índice na colisão, extensão de face e vértice fora do que cabe num inteiro, cantos de sprite e coordenada de skin.

### Partida inteira sob ASan e UBSan
Cinco clientes ao mesmo tempo, em `xvfb-run`, cada um a partir de um ponto da mesma demo (`--selftest 80 --selftest-do "5:demo_jump SEGUNDOS"`, a cada 240 s), com `--validation`. Cobre 20 minutos de jogo em dois. Marque o `demo_jump` antes de um quarto do tempo do `--selftest`: durante a pausa ele é acusado como relógio andando. Inclua sempre um pulo para 0, que esvazia o estado do servidor.

Em 26/12/2026 (QTV ao vivo e água com refração): a demo 4on4 da dm3 inteira, com `r_refraction 2`, bloom, MSAA e tela dividida, e uma sexta cópia num QTV local com 4 s de travada: nenhum erro, vazamento ou aviso do Vulkan. No mesmo dia, 216 mil arquivos estragados sem queda; as demos `.mvd` passam também pelo caminho do QTV. **Use sementes pequenas:** cortar as demos em pedaços de 20 a 200 KB rende 20 vezes mais arquivos por minuto.

### Thread do QTV sob ThreadSanitizer (`tests/live/qtv_thread.cpp`)
Compile `qwcore` com `-DCMAKE_CXX_FLAGS=-fsanitize=thread` e ligue este arquivo a ela. Com `fake_qtv.py` servindo na porta dada, ele abre e larga seis transmissões, uma delas num endereço que não existe. Sem avisos em 26/12/2026.

## 3. Testes ao vivo (`tests/live/`, sempre em Linux/WSL)
Ambiente em `~/qwnext-srv`:
- ezquakesv (branch `csqc`, `EZQUAKE_SERVER_ONLY`) e MVDSV;
- KTX (`ktx/qwprogs.so`, `-progtype 1 -game ktx`);
- mapas GPL dm1–dm6.

O `csprogs.dat` e o `qwprogs.so` de `ktx/` precisam sair da **mesma compilação** do KTX. Um par misturado desalinha a leitura das entidades do CSQC, e o cliente cai com `unknown server message` sem ter culpa.

| Script | Critério | O que faz |
|---|---|---|
| `rec.sh` | A1, A2 | Sessão curta gravando `~/m1.qwd`, que alimenta o `play.sh` |
| `mapchg.sh` | A3 | dm6 → dm4 → dm2 via fifo no stdin do servidor (`SRV=./mvdsv PORT=27599` para o MVDSV) |
| `a7.sh` | A7 | Servidor com `spectator_password`: precisa falhar com o motivo |
| `rd.sh` | RD | ezquakesv com `sv_pext_replacementdeltas 1`, troca de mapa, gravação |
| `dl.sh` | Download | Basedir sem mapas: baixa o dm6 nos modos chunked e clássico, compara com o original e grava `~/dl.qwd` e `~/dl--no-chunked.qwd` para o `play.sh` (`SRV=./mvdsv` para o MVDSV) |
| `dlcancel.sh` | Download + troca de mapa | Troca dm6→dm4 no meio de um download clássico: sem temporário, dm6 concluído, dm4 baixado idêntico, sessão ativa |
| `maps.sh` | Matriz de mapas | Um ezquakesv local por mapa, sem e com RD; uma linha de resultado por execução (`MAPS="..."` troca a lista) |
| `kick.sh` | A7 | O cliente com o mapa só refeito na visibilidade entra; com outro mapa é recusado, e continua aberto no menu (`SRV=./mvdsv` para o MVDSV) |
| `predict.sh` | Predição | Oito partidas ao mesmo tempo (dm2, dm3, dm4, dm6 e as opções de física `pm_*`), 40 ms por sentido: pelo menos 80% das previsões a menos de 1/4 de unidade do servidor. Em 2026-12-24: 98,8% ou mais |
| `join.sh` | Jogar | Uma partida como jogador, com a mesma comparação |
| `play.sh` | A5 | ezQuake `csqc` em `timedemo` sob `xvfb-run` (sem janela). `DEMO=` escolhe o arquivo |

`tests/maps/build.sh` gera as salas distantes `farroom.bsp` (BSP29) e `farroom2.bsp` (BSP2) em `~/qwnext-srv/id1/maps`, com o `qbsp` indicado por `QBSP`.

## Desempenho (`qwnext --timedemo`)

`qwnext --basedir DIR --demo FILE.qwd --size 1920x1080 --timedemo`, com `vsync 0`. Use a mesma demo, o mesmo tamanho de janela e a mesma máquina nos três clientes, sem outro jogo aberto, em pelo menos três rodadas alternadas. No ezQuake e no FTE, o comando é `timedemo`, numa cópia isolada (`-basedir` próprio e `-nohome`) para não mexer na instalação do jogador. O ezQuake só abre uma instância por vez e encerra a demo se faltar um modelo. O `--selftest` não serve como medida de fps.

**Queda de fps na máquina de quem joga:** abaixo de 600 fps por cinco segundos de jogo (menu fechado, janela em foco), o cliente acrescenta uma linha a `configs/slow-fps.txt`, ao lado do `qwnext.cfg`: fps, mapa, predefinição, limites, escala, arte e os microssegundos por quadro de jogo, HUD, apresentação e GPU. No máximo 40 linhas por execução; o arquivo não sai do PC.

Para o custo de um efeito, compare o tempo de GPU: `qwnext-view ... --bench` com e sem a opção, na mesma vista, em rodadas alternadas (`render.md`, "Tempo de GPU"). O fps da demo não mostra a diferença enquanto a CPU for o limite.

## Suavidade (`qwnext --selftest`, ao vivo)

Jogando, o `--selftest` imprime três linhas `smooth` (nossa visão, outros jogadores, entidades): quantos passos mediu, em quantos a coisa ficou parada tendo velocidade, e quanto cada passo fugiu da velocidade. Serve com adversários andando (`qwnext-spectate --play` no mesmo servidor). `cl_nolerp 1` mostra o caso ruim: 97% parados. A linha `selftest` traz os tempos de quadro (mediana, 99%, 99,9%, pior); o pior inclui o redimensionamento da janela que o roteiro faz.

### Todas as abas das configurações
`cfg_menu ABA` abre uma seção (`jogador`, `mundo`, `hud`...). Percorra todas numa execução só, com mapa e com os pacotes de arte instalados: `--selftest 30 --selftest-do "1:map e1m2" --selftest-do "6:cfg_menu mundo" --selftest-do "7:cfg_menu hud"`..., uma vez com `--validation`. Precisa terminar em `PASS`, sem `slow frame` acima de 100 ms. Em 31/12/2026 isso reproduziu o travamento do menu de HUD, que só acontecia depois de abrir Mapa e modelos. Com `--capped`, a linha `selftest` não conta o tempo com o menu aberto.

## 4. CI (`.github/workflows/ci.yml`)

> Em 2026-12-24 a CI não está rodando: a última execução verde é de 2026-12-18, e hoje os jobs nem começam por falha de pagamento ou limite de gastos no GitHub. Até voltar, os testes são locais.

- **A cada push/PR:**
  - build ASan/UBSan e unitários;
  - fuzz de 5 min.
- **Toda noite (cron 05:00 UTC):** fuzz de 1 h, que é o critério A6.
- **Disparo manual (`workflow_dispatch`):** build ASan/UBSan, unitários e fuzz de 1 h.
- `UBSAN_OPTIONS=halt_on_error=1`.
- **Rust (`.github/workflows/rust.yml`):** fmt, clippy, testes e build de release em Windows e Linux, só quando `rust/` muda. Ver [rust.md](rust.md).

## 5. Estado dos critérios do M1
Ver `docs/06-relatorio-piloto-m1.md`.

## Pacote para Linux (`tools/package-linux.sh`)

Gera `dist/qwnext-linux64.tar.gz` com o programa, os menus, os mapas e o KTX do servidor local. SDL3, FreeType e a biblioteca do C++ vão dentro do programa; do sistema ele só pede glibc e o carregador do Vulkan, e o SDL procura som e janela ao abrir. O script falha se aparecer outra dependência. A glibc só é compatível para a frente, então ele deve rodar no sistema mais antigo que se quer atender: Ubuntu 22.04 (glibc 2.35), que cobre o Steam Deck e as distribuições desde 2022. O CI faz isso a cada envio, no trabalho `linux-package`, sem guardar o arquivo. Ainda sem teste num Steam Deck de verdade. O cliente não se atualiza sozinho no Linux.

## Partida de verdade no ezquakesv

Os servidores em uso rodam `ezquakesv`, não o mvdsv embutido: reclamação de partida se testa nele (`ezquakesv -progtype 1 -game ktx`, com o `qwprogs.so` e o `csprogs.dat` de produção). Roteiro: `connect`, `cmd 1on1`, `cmd botcmd addbot`, `cmd ready`; a contagem leva 10 s. Com a janela sem foco ou o menu aberto o cliente se marca como ausente e o servidor, mvdsv ou ezquakesv, recusa o tiro: o teste precisa de `cl_chatstatus 0`.

## Cfg de outro cliente

Reclamação de crash ao carregar uma cfg se testa pelos três caminhos, com mapa aberto e depois reabrindo o cliente: `importcfg ARQUIVO apply` (o botão Importar), `exec ARQUIVO` e a cfg crua copiada para `qwnext/configs` e escolhida na lista (`cfg_load`). Em 31/12/2026 passaram 58 cfgs de ezQuake e unezQuake, também em 4K, e cfgs feitas para quebrar. Caiu com `nan` num tamanho do HUD: `std::clamp` deixa `nan` passar e o FreeType morre com essa letra. Por isso todo número de texto do jogador é lido por `numberOf`/`realOf` (`src/client/number.h`), nunca por `atof`/`strtof` direto.
