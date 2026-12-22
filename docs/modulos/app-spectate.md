# Aplicação `qwnext-spectate`: o piloto M1

**Arquivo:** `src/app/spectate.cpp`. Contém a classe `Session` e as funções `parseArgs`, `realipProbe`, `oobText`, `splitCommands` e `firstToken`.

## 1. Uso
```
qwnext-spectate <host[:porta]> [--duration s] [--record arquivo.qwd] [--basedir dir] [--name nome] [--skin nome] [--no-chunked] [--play]
```

`--skin` põe `skin` no userinfo do espectador (só nomes seguros); serve para o teste de download de skins.

Quando a porta é omitida, o cliente usa `27500`.

| Opção | Padrão | Função |
|---|---|---|
| `--duration` | 1800 | Duração da sessão, em segundos |
| `--record` | (nenhum) | Grava a sessão em QWD |
| `--basedir` | `.` | Raiz com `id1/`, `qw/` e o gamedir, para achar os mapas |
| `--name` | `qwnext-m1` | Nome no userinfo |
| `--no-chunked` | (desligado) | Não anuncia downloads chunked. Serve para testar o modo clássico |
| `--play` | (desligado) | Entra como jogador, anda para frente mudando de direção e imprime `PLAY PASS/FAIL` com a distância percorrida pela própria origem |

Envia um pacote a cada 13 ms (cerca de 77 por segundo).

**Saída:**
- uma linha de log por evento (`[tempo] categoria texto`);
- um resumo com pacotes, sequências puladas (`skipped seq`: inclui perda real e números que o servidor não usou, porque cada resposta leva a sequência do último pacote recebido do cliente), trocas de mapa, flushes e contagem por opcode;
- se houver RD, o número de entidades;
- `max |coord| seen` mostra o maior valor absoluto entre as coordenadas das baselines clássicas, dos frames clássicos no anel, do estado RD publicado e dos estados de jogadores consultados no fim da sessão;
- `RESULT: OK` (exit 0) ou `RESULT: FAIL (causa)` (exit 1). Exit 2 indica erro de uso, servidor que não resolve ou QWD que não abre.

## 2. Handshake (`Session::handshake`)
1. Envia `getchallenge` por OOB, até 5 tentativas de 2 s.
2. A resposta `c<challenge>` traz pares (id, máscara) das extensões **oferecidas**.
3. **Anunciadas** = oferecidas ∩ `kSupported`, com CHUNKEDDOWNLOADS removido se `--no-chunked` for usado. As máscaras oferecidas e anunciadas vão para o log durante o handshake. As efetivas saem no `serverdata`.
4. Envia `connect 28 <qport> <challenge> "<userinfo>"`. O userinfo leva `\spectator\1`, `rate 25000`, `msg 1` e `*z_ext`; depois vem uma linha `0x<id> 0x<máscara>` por extensão anunciada.
5. A resposta `j` significa aceito. Com `n<texto>`, a conexão foi recusada e a causa é informada.
6. Logo depois do handshake: `parser.announced = anunciadas`, o relógio do signon começa e o cliente envia `new`.

O texto OOB não tem NUL garantido e pode começar com `\n`. `oobText` lê até o primeiro NUL ou até o fim do datagrama, o que vier antes, e apara os espaços.

## 3. Signon e stufftext (`onStufftext`)
Os comandos são separados com `splitCommands`, por `\n` e por `;` fora de aspas. O nome é comparado sem diferenciar maiúsculas de minúsculas.

| Comando do servidor | Reação |
|---|---|
| `cmd pext` | Responde `pext <id> <máscara> ...` em decimal com as máscaras anunciadas |
| `cmd X` | Repassa `X` como `stringcmd` |
| `packet <end> "ip <slot> <nonce>"` | A sonda realip. Só é aceita no formato exato (`from_chars`, slot de 0 a 31) e só **antes de ficar ativo**. O datagrama vai **sempre ao servidor conectado**, nunca ao endereço indicado |
| `skins` | Envia `begin <servercount>`. Arma a ativação só se o `serverdata` deste signon já chegou |
| `reconnect` / `changing` | `leaveActive()` e, no caso de `reconnect`, envia `new` |
| `fullserverinfo "\k\v..."` | Substitui o `serverinfo` do parser. É dele que vem `*version`, usado para concluir o download chunked |
| Qualquer outro | Vai para o log como ignorado |

**Sequência típica:** `new` → `cmd pext` → sonda realip → `serverdata` → `soundlist`/`modellist` (com continuação) → `prespawn <sc> 0 <checksum>` → `cmd spawn` → `skins` → `begin` → frames.

`onModellistDone` carrega o BSP pelo VFS. Se o mapa não existir localmente, a sessão o baixa (seção 4a) e depois retoma o signon.

## 4a. Download do mapa
1. Com o mapa ausente, cria um `Download` e envia `download <mapa>` (reliable). Um mapa que já foi baixado e continua ilegível falha a sessão, em vez de entrar em laço.
2. **Clássico:** cada `svc_download` grava um bloco e, se não for o último, envia `nextdl`.
3. **Chunked:**
   - O anúncio incrementa `chunkNumber_`, que nunca é zerado.
   - A cada pacote, `sendMove` acrescenta até 5 comandos `nextdl <bloco> <pct> <número>` na parte **não confiável**, como no ezQuake.
   - Blocos OOB `n\chunk` com outro número são descartados.
4. **Fim:**
   - Com chunked, envia `nextdl -1 100 <número>` quando `*version` é MVDSV ou EZQUAKE, e `stopdownload` nos demais. O `stopdownload` limparia a fila de demos desses dois servidores.
   - Depois, chama `onModellistDone(0)` de novo: lê o mapa, calcula o checksum e envia `prespawn`.
5. Só mensagens de download com progresso renovam o prazo de signon. Assim, uma transferência longa não estoura os 20 s, e blocos repetidos não mantêm a sessão viva.
6. **Troca de mapa durante o download:** igual ao ezQuake (`CL_Changing_f`/`CL_Reconnect_f`), `changing` e `reconnect` não interrompem a transferência. O `reconnect` fica pendente (`reconnectPending_`). Quando o download termina, a sessão envia `new` em vez de `prespawn`, e o servidor recomeça o signon no mapa novo, que pode ser baixado em seguida. Mandar `new` no meio do download fazia o servidor empilhar o signon novo sobre os dados pendentes e nos derrubar (`overflowed`).
   **`reconnect` fora de download:** todo comando de signon que levamos com o servercount antigo (`soundlist`, `modellist`, `prespawn`, `spawn`, `begin`) faz o servidor recomeçar o signon sozinho. Um `new` explícito por cima geraria dois signons. Por isso o `reconnect` fica pendente por 1,5 s (`reconnectDeadline_`). Se chegar um `serverdata` nesse prazo, o pedido é cancelado. Se não chegar, a sessão envia `new`. Enquanto o pedido está pendente, os `cmd`/`skins` do mapa velho são ignorados e a sessão não fica ativa no mapa velho. A exceção é `cmd new`, que é o próprio servidor pedindo o signon: ele é enviado e encerra a espera.
   **Risco residual conhecido (aceito no M1, revisado pelo Codex):** um `serverdata` que demore mais de 1,5 s pode cruzar com o nosso `new`. Se a primeira resposta do servidor ainda estiver na fila reliable, o segundo signon pode passar dos 1.450 bytes do buffer, e o servidor **nos derruba com `overflowed`**, mesmo sem download (MVDSV `sv_user.c:503`, `sv_send.c:1170`; ezquake-source `sv_user.c:207`). O ezQuake corre o mesmo risco de forma mais ampla, porque manda `new` na hora. Para eliminar o risco, o `new` teria de ser retirado da fila quando chega um `serverdata` antes do envio, ou o prazo teria de vir do RTT medido. O prazo fixo cobre uma rota de 225 ms; se for preciso, ele pode ser derivado do RTT medido (`ponytail:` no código).
   **Um `new` por signon:** `requestNew()` não envia um segundo `new` antes do `serverdata` que responde ao primeiro. Dois `new` fazem o servidor enfileirar dois signons, com o mesmo estouro.
6. **Ciclo de vida:** a transferência pertence a um signon. Um `serverdata` novo cancela o download em andamento e limpa o marcador `downloaded_`.
7. **Blocos OOB:** só são aceitos com CHUNKEDDOWNLOADS efetivo, transferência ativa, número correspondente e índice de bloco não negativo. O datagrama precisa ter exatamente um bloco de dados (11 + 4 + 1 + 4 + 1024 bytes). Anúncios e cancelamentos nunca vêm por OOB. Fora disso, o bloco é descartado.

Medido contra ezquakesv, dm6 com 659 KB: 5 s no modo chunked e 23 s no clássico.

## 4b. Download de skins

Na etapa `skins` do signon (QW `Skin_NextDownload`), salvo com `LiveOptions::skinDownloads` desligado (o cliente desliga com `noskins 1`), a sessão junta as skins dos jogadores (`playerSkinName`, sem repetição) que não existem em `skins/NOME.pcx` no VFS e pede uma de cada vez pelo mesmo `Download`. Depois da última, manda `begin`. Uma skin que falha (o servidor não tem, ou o arquivo não é um PCX de 8 bits válido) só é registrada no log; no modo chunked a sessão manda `stopdownload`, e a fila segue. Um `reconnect` durante o download é adiado como no download do mapa. ponytail: só no signon; skins de quem entra depois ficam com a skin do modelo até a próxima troca de mapa. Teste ao vivo: `tests/live/skindl.sh` (chunked, clássico e skin ausente, todos PASS contra ezquakesv).

## 4. Máquina de estados de ativação
- **`active_`:** a sessão está recebendo o mundo.
- **`begun_`:** o `begin` do signon atual foi enfileirado no reliable.
- **`haveServerdata_`:** o `serverdata` do signon atual chegou.
- **Ativação:** só quando há `begun_`, um frame válido e um `validSequence` diferente do anterior. Um frame do mapa antigo não ativa o novo.
- **`leaveActive()`:** chamado por `changing`, `reconnect` e por um `serverdata` em estado ativo. Abre **uma** janela de signon só ao sair do estado ativo; repetições não a estendem. Marca a troca como pendente.
- **Contagem:** a troca de mapa só conta quando o novo mapa fica ativo.

## 5. Laço principal (`run`)
1. A cada 13 ms, `sendMove`.
2. Verifica o prazo de signon (20 s) **antes** de cada `recv`.
3. Recebe um datagrama. Descarta o que não vem do servidor. Um OOB `n` guarda o texto.
4. `chan.process` descarta cabeçalhos incompletos e pacotes duplicados ou fora de ordem.
5. `parser.parse`. Em caso de exceção: `FAIL` com um dump hexadecimal de até 48 bytes ao redor do erro.
6. Se estiver gravando, escreve o pacote, já com os stufftexts reescritos pelo `StuffFilter`.
7. Verifica a ativação.

**Saída do laço:** fim da duração, erro, desconexão ou 15 s sem pacotes. Se não houve desconexão, inclusive depois de uma falha, `drop` é enfileirado uma vez e `transmit()` é chamado três vezes, para que o comando chegue mesmo com perda.

### `sendMove`
- `clc_move` com checksum (`blockSequenceCrcByte`), byte de perda 0 e três `usercmd` nulos (bits 0 e msec).
- Expira a base de delta mais velha que o anel.
- Acrescenta `clc_delta` só se estiver ativo, houver `validSequence` e **não** estiver gravando.
- Registra em `Frame::deltaSequence` o que foi pedido, para o parser validar.
- Se estiver gravando, escreve o `dem_cmd`. Isso só acontece depois do `serverdata`.
- Durante um download chunked, acrescenta os pedidos `nextdl` (seção 4a).

## 6. Falhas que a sessão reporta
- recusa no handshake, com o motivo do servidor;
- nenhuma resposta;
- o servidor colocou o cliente como jogador;
- mapa ausente ou BSP inválido;
- signon acima de 20 s;
- 15 s sem pacotes;
- desconexão inesperada, com o último print do servidor;
- erro de parse, com dump;
- comando grande demais para o reliable;
- overflow do filtro;
- erro de escrita da demo;
- falha de download, com a causa.

## 7. Testes ao vivo
Ver [testes.md](testes.md). Os scripts estão em `tests/live/`.

## Reorganização no M2

A sessão (`Session`) foi movida para `src/client/live.cpp`, atrás de `LiveSession` (`src/client/live.h`), para o cliente com janela usar a mesma lógica. `Session::run()` virou:
- `start()`: resolve o endereço, faz o handshake e pede `new`;
- `step(maxWaitMs)`: uma volta do antigo loop, onde `continue` passou a ser `return true` e `break` passou a ser `return false`;
- `finish()`: manda `drop` e fecha a demo;
- `summary()`: imprime o resumo do M1 e devolve o código de saída.

O comportamento não mudou. Rodei de novo `mapchg.sh` (2 trocas, OK), `dlcancel.sh` (PASS) e `rec.sh` (OK).
