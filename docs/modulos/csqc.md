# CSQC (`src/csqc`)

O servidor pode oferecer um módulo em QuakeC que roda no cliente (`csprogs.dat`). O KTX usa o dele para prever armas, projéteis, gancho, teleporte e sons. A meta é compatibilidade completa com o CSQC do ezquake-source.

## Estado

1. **Feito:** máquina virtual (`vm.h`, `vm.cpp`) e builtins que não dependem do jogo (`builtins.cpp`).
2. **Feito:** baixar e conferir o módulo (abaixo).
3. **Feito:** entidades, eventos e estatísticas que chegam do servidor (`module.h`, abaixo).
4. **Feito:** o módulo roda na partida: cena, física, entrada e sons (`src/client/csqc_host.h`, abaixo).
5. **Falta:** os demais builtins do ezQuake (422 registrados lá; o módulo do KTX usa 62, todos prontos), o módulo em demos (assistindo ao vivo ele já roda, seguindo quem o cliente segue).

## Máquina virtual

- Bytecode versão 6, o que todo cliente roda. Escrita do zero; o comportamento dos builtins segue `src/csqc_builtins.c` do ezQuake (GPLv2+).
- **O módulo não é confiável.** Offsets, textos, entidades e saltos são conferidos; qualquer falha vira `VmError`, e quem hospeda desliga o módulo.
- **Limites:** 10 milhões de instruções por chamada, 64 chamadas aninhadas, 4096 entidades, 64 MB de textos.
- **Textos** criados pelo módulo vivem enquanto um global ou campo os guarda; a limpeza roda ao fim da chamada externa.
- **Entidade 0** é o mundo e só aceita escrita com `worldWritable`, durante `CSQC_Init` e `CSQC_WorldLoaded`.
- Funções declaradas `#0` são ligadas pelo nome.

## Download do módulo

`csqcOffer` (`src/fs/download.h`) lê `*csprogs`, `*csprogssize` e `*csprogsname` do serverinfo; `Session::resolveCsqc` (`src/client/live.cpp`) roda depois das skins e antes do `begin`.

- Ordem de busca: `csprogsvers/<checksum>_<tamanho>.dat`, o nome anunciado, `csprogs.dat`. Só vale arquivo com tamanho e checksum iguais aos do servidor.
- Sem cópia válida, pede o arquivo uma vez por entrada. O download só ganha o nome final depois de conferido, e o nome do servidor nunca decide onde ele é gravado.
- Falha ou 20 s sem progresso não impedem a entrada: o jogo segue sem o módulo.
- Servidor sem checksum ou tamanho válido: nenhum módulo é carregado (o `anycsqc` do ezQuake não é aceito).

## Mensagens do servidor

`Module` (`src/csqc/module.h`) é o módulo em execução; `SvcParser::csqc` aponta para ele e entrega as mensagens.

- **Entidades** (76, e 92 com tamanho): o módulo lê o conteúdo com `readbyte` e semelhantes dentro de `CSQC_Ent_Update`. Número do servidor e entidade local são ligados por `numbers_`; a remoção chama `CSQC_Ent_Remove`, e é o módulo que libera a entidade.
- **Sem tamanho, não há como pular:** se o módulo falhar no meio, o resto do pacote é descartado, como no ezQuake. Com tamanho, o cliente segue da próxima mensagem.
- **Eventos** (83 e 90): `CSQC_Parse_Event`, ou `CSQC_Parse_TempEntity` se só ela existir.
- **`svc_temp_entity`:** o módulo vê primeiro; se devolver 0, a leitura volta ao início e o cliente desenha o efeito normal.
- **Estatísticas:** até 256, em número (`statNumbers`) ou texto (`statTexts`).
- **Falha:** a primeira desliga o módulo e chama `onError`, que avisa o servidor com `disablecsqc`.

## Na partida

`CsqcHost` liga o módulo à sessão. O cliente anuncia o CSQC quando `cl_csqc` é 1 (padrão) e responde `enablecsqc` depois do `CSQC_Init`; `cl_csqc 0` volta ao caminho comum na próxima conexão.

- **Comando:** `CSQC_Input_Frame` roda antes de cada envio e pode mudar ângulos, movimento, botões e impulso.
- **Quadro:** `CSQC_UpdateView` devolve entidades, luzes, rastros e a vista. O cliente só desenha a própria arma ou as próprias entidades se o módulo pedir.
- **Tempo:** `clientcommandframe` é o comando ainda em montagem e `input_timelength`, os milissegundos já passados dele. Por isso a previsão vai até o instante do quadro.
- **Sons:** cada som do servidor passa por `CSQC_Event_Sound`; se o módulo já o tocou, não toca de novo.
- **Ajustes do módulo:** `cl_nopred_weapon`, `cl_predict_*`, `cl_r2g` e `cl_gun*` são guardados no `qwnext.cfg` e chegam ao módulo como `autocvar_*`.
- **No menu:** Settings > Prediction tem todos, cada um com Off. `cl_weaponpreselect` e `r_viewpreselgun` também chegam ao módulo. No cliente, com ou sem módulo: `cl_predict_smoothview` (0 a 2, quão devagar uma correção da visão some; 0 na hora) e `cl_nopred` (1: a visão só anda com a resposta do servidor) e, para os outros jogadores:
  - `cl_predict_players`: 0 os desenha um pacote atrás, sem adivinhar.
  - `cl_predict_half`: só metade do adiantamento. O tempo desde o último pacote não é cortado (no unezQuake é), senão eles tremeriam a cada pacote.
  - `cl_predict_scale`: quem anda abaixo de `sv_maxspeed` é adiantado em proporção à velocidade.
  - `cl_predict_lerp` (0 desligado, 1 por igual, 2 exponencial, o padrão) e `_cl_predict_lerp_time` (ms, 40): como some a diferença quando o palpite errou. No unezQuake o padrão é 1.
- **Servidor:** o KTX só manda projéteis e armas pelo módulo com `sv_antilag 1`. O `csprogs.dat` precisa vir da mesma versão do `qwprogs.so`; com versões diferentes, a leitura das mensagens falha.
- **Limites atuais:** sem mistura de poses, transparência ou escala nas entidades do módulo; os traços não acertam caixas de entidades que não são do mapa. Estão marcados com `ponytail:` no código.

**Custo** (maphub_v2, dezenas de portas e elevadores, 1920x1080): o laço leva 0,35 ms sem o módulo e 0,47 ms com ele. Eram 0,62 ms; a diferença veio de pular os modelos longe do trajeto e de guardar os índices dos campos.

## Conferência

`testCsqcHost` roda `tests/csqc/host.dat` (fonte em `host.qc`, compilada com `fteqcc -srcfile host.src`): quadro, comando, sons e ajustes. Ao vivo, no dm3 com KTX local e no maphub_v2, a vista própria se afastou do movimento suave 0,003 unidade na mediana. Gancho e raio ainda não foram testados com o módulo.


`testCsqcStream` cobre as mensagens acima. `testCsqcVm` monta um módulo à mão e roda também 3000 versões corrompidas, com ASan. Com o módulo real do KTX (compilado com `fteqcc`) e os builtins que faltam trocados por funções vazias, `CSQC_Init` termina e 1000 chamadas de `CSQC_UpdateView` levam 0,95 ms.

## Predição própria (EZCSQC)

Só para servidores que oferecem a extensão EZCSQC em vez de um módulo (`cl_pext_ezcsqc`, 1 por padrão). O ezquakesv não a oferece: lá o módulo CSQC roda como sempre. `EzPredictor` (`src/client/ezpredict.h`) lê a tabela de armas do servidor e joga nela os comandos ainda não respondidos; o som, o clarão, o raio e o projétil aparecem na hora, e o eco do servidor é calado. Obedece aos mesmos `cl_predict_*`. `cl_predict_debug 1` escreve no terminal cada tiro previsto e quando o servidor o confirmou.

- **Conferido:** teste unitário da tabela e do ritmo das armas; ao vivo com 80 ms de ping, a espingarda soa no próprio comando e o eco chega 70 a 90 ms depois, calado.
- **Falta conferir ao vivo:** foguetes, granadas, pregos e raio. ponytail: o empurrão da própria explosão não é previsto, nem há EZCSQC em demos.
