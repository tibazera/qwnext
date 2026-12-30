# Módulo `net`: UDP e netchan

**Arquivos:** `src/net/udp.h`, `udp.cpp`, `netchan.h`, `netchan.cpp`

**Referência:** `net_chan.c` do Quake/ezQuake (`Netchan_Transmit`, `Netchan_Process`).

**Port Rust:** `rust/crates/qwcore/src/net/`; contratos de UDP/netchan, QTV, browser e probes, comandos de comparação e limites estão em [rust.md](rust.md#retomada-da-etapa-06). O cliente C++ segue como referência jogável.

## 1. `udp`: socket IPv4

| API | Comportamento |
|---|---|
| `Addr` | IP e porta em ordem de rede. `str()` gera `a.b.c.d:porta`. `resolve("host:porta")` usa o resolvedor do sistema, com porta `27500` quando omitida |
| `UdpSocket()` | Socket não bloqueante. O sistema atribui a porta efêmera no primeiro envio |
| `send(to, data, len)` | `sendto`. Erros são ignorados, porque UDP já é com perda |
| `recv(out, from, timeoutMs)` | Espera um datagrama com `poll`. Devolve `false` se o tempo esgotar |

Funciona em Linux e Windows; IPv6 não existe.

### Porta fixa (`cl_net_clientport`)

0 (padrão) deixa o sistema escolher. Com um número, os pacotes saem sempre dessa porta UDP (`UdpSocket::bindPort`), o que serve a quem tem uma regra no roteador; a melhor rota deixa de ser procurada, pois ela funciona trocando de porta. Se outro programa já usa a porta, a conexão segue por outra e o console avisa. Na importação de uma cfg do ezQuake, 27001 é ignorado: é o padrão que ele grava em todo arquivo.

### Melhor rota (`Routes`, `cl_portpingprobe_enable`)

Roteadores no caminho dividem os pacotes entre vários enlaces conforme endereço e porta. Por isso a mesma máquina pode ter pings diferentes para o mesmo servidor, só mudando a porta local. Com `cl_portpingprobe_enable 1` (menu Player, "Look for the best route when connecting"; padrão 0), a thread da conexão testa antes de pedir o desafio:

- 24 portas, 4 rodadas de A2A_PING, uma porta por milissegundo. Antes delas vai uma rodada que não conta, porque o primeiro pacote paga o aquecimento do caminho. São no máximo 120 pacotes. O ezQuake faz de 500 a 1000 sondas, com um pacote por porta por padrão, e assim uma medida de sorte pode vencer.
- Vale a **média** das 4, e só de portas que responderam a todas. A porta de sempre só perde se a outra ganhar 1 ms ou mais, porque menos que isso é ruído.
- O console diz o que achou. Servidor que não responde ao ping custa meio segundo e nada muda.
- As variáveis `cl_portpingprobe_probes`, `_port_probes` e `_delay` do ezQuake não têm efeito.

### Passar por proxies (`route.h`, `cl_bestroute`, `connectbr`)

Para servidor distante, ir por um ou dois proxies qwfwd pode ser mais curto que o caminho do provedor. `findProxyRoute` roda na thread da conexão:

- Pergunta aos masters e acha os proxies pelo `*version` da resposta (só na primeira vez de cada execução; depois a lista fica guardada).
- Mede o nosso ping até cada proxy e até o servidor (o menor de três) e pede a cada um os pings dele (`pingstatus`).
- `shortestRoute` escolhe com no máximo dois proxies. Cada um conta 3 ms a mais, porque é outra máquina que pode falhar; ganho menor que isso fica no caminho direto. O ezQuake não tem essa margem nem esse limite.
- A conexão vai para o primeiro proxy, com o resto do caminho em `prx` no userinfo.
- Leva uns dois segundos. O console diz os pings: `Proxies: 162 ms through A and B, down from 217` (medido num servidor da Europa em 25/12/2026).

| Ajuste | O que faz |
|---|---|
| `cl_bestroute` | 1 = em toda conexão (menu Player; padrão 0) |
| `connectbr` / `observebr ENDEREÇO` | só nesta conexão |
| `cl_proxyaddr` | caminho fixo, `PRIMEIRO@SEGUNDO`; vale por cima dos outros |

A sonda de IP real do servidor (`packet`) é respondida direto a ele, sem passar pelo proxy.

## 2. `netchan`: o canal do QuakeWorld

### Cabeçalho que o cliente envia
```
int32  outgoing_sequence | 0x80000000 quando o pacote leva o reliable
int32  incoming_sequence | (incoming_reliable_sequence << 31)
int16  qport
...    reliable (se houver), depois o não confiável
```

O cabeçalho recebido do servidor tem 8 bytes (sequência e ack) e não traz qport.

### API
| Método | Faz |
|---|---|
| `queueReliable(cmd)` | Enfileira um comando **inteiro**, por exemplo `clc_stringcmd` com o texto. Recusa um comando vazio ou maior que 1450 bytes, que nunca caberia |
| `transmit(unreliable)` | Monta um pacote: reenvia o reliable se for preciso, ou abre um reliable novo com os comandos da fila que couberem; depois acrescenta o não confiável se couber |
| `process(pkt, len, off)` | Recebe `off` por referência. Devolve `false` para cabeçalhos com menos de 8 bytes e pacotes duplicados ou fora de ordem. Ao aceitar um pacote, atualiza os acks e `dropped()`, a lacuna desde a última sequência aceita |

### Regras do reliable, iguais às do Quake
- Só existe um reliable em voo, marcado por `reliableSequence_`, que alterna entre 0 e 1.
- **Reenvio:** acontece quando `incomingAcknowledged > lastReliableSequence`, ou seja, o servidor já respondeu a um pacote posterior ao reliable, e o bit de ack ainda não bate com `reliableSequence_`.
- **Confirmação:** quando o bit de ack do servidor bate com `reliableSequence_`, o buffer é liberado.
- `lastReliableSequence_` recebe a sequência de saída **depois** do incremento, como no `Netchan_Transmit`.
- Comandos nunca são divididos entre pacotes. Isso foi corrigido na revisão do Codex: dividir quebrava `stringcmd` no servidor.

### Invariantes
- Comandos reliable chegam inteiros e na ordem em que foram enfileirados.
- Um pacote antigo nunca é processado duas vezes, porque as sequências crescem estritamente.
- O netchan não interpreta o conteúdo; quem faz isso é o `SvcParser`.

## 2b. `browser`: lista de servidores dos masters
- **Fluxo:** `ServerBrowser::refresh(masters)` resolve os masters (`kDefaultMasters`: master.quakeworld.nu, qwmaster.fodquake.net, master.quakeservers.net; o qwmaster.ocrana.de não resolve mais) e manda `c\n` a cada um. O `poll(nowMs)`, chamado uma vez por quadro, lê as respostas sem bloquear:
  - Resposta de um master (`\xff\xff\xff\xffd\n` seguido de entradas de 6 bytes, IP e porta já em ordem de rede): os endereços entram na lista sem repetição, até 1024.
  - Resposta de um servidor (`\xff\xff\xff\xffn` com o serverinfo e uma linha por jogador): preenche `ServerInfo`. O ping é o tempo entre o `status` enviado e a resposta.
- **Fronteira de confiança (revisão do Codex):** a resposta do master precisa ter o enquadramento exato (`d\n` + múltiplos de 6 bytes), e só passam IPv4 públicos unicast (nada de 0/8, 10/8, 100.64/10, 127/8, 169.254/16, 172.16/12, 192.168/16, multicast, broadcast, 192.0.0/24, as TEST-NETs ou 198.18/15). Linhas de jogador acima de `maxclients` invalidam a resposta. A lista é indexada por endereço (`unordered_map`), então cada datagrama custa O(1) por entrada. O socket novo de cada `refresh` envia antes de o antigo fechar, para o SO não devolver a porta antiga. Um `status` só vale com serverinfo começando em `\` e `maxclients` entre 1 e 255 (`from_chars`, campo inteiro); linhas de jogador precisam de nome entre aspas. Cada `refresh` abre um socket novo, para resposta atrasada de uma consulta antiga não cair na nova, e cada `poll` lê no máximo 256 datagramas.
- **Favoritos:** `refresh(masters, favoritos)` consulta os favoritos sempre, mesmo sem resposta dos masters. Podem estar na rede local ou fora de qualquer master. Um favorito guardado por nome mantém o nome em `ServerInfo::named`.
- **Ritmo:** no máximo 16 consultas `status` por `poll`. A atualização termina (`busy() == false`) 2,5 s depois da última consulta enviada.
- **Campos:** `hostname`, `map` e o `status` do KTX (ex.: "Standby", "5 min left"); bytes de texto "vermelho" do QW viram ASCII. O modo sai de `maxclients` e `teamplay`: 2 jogadores dá `1on1`; sem teamplay, `ffa`; com teamplay, `2on2` (4), `4on4` (8) ou `team`. Espectadores (nome com prefixo `\s\`) não contam como jogadores.
- **Detalhes:** a consulta é `status 23` (serverinfo, jogadores, espectadores e times). `ServerInfo::people` guarda nome, time, frags, ping e se assiste; `rules`, o serverinfo inteiro. O `mode` que o KTX informa vale mais que o deduzido.
- **Limites:** o DNS dos masters bloqueia o quadro uma vez por atualização (`ponytail:` no cliente). No WSL a resposta do master não chega (datagrama grande e fragmentado, perdido no NAT do WSL), mas o `status` direto funciona: a verificação ao vivo da lista roda no Windows.
- **Ferramenta:** `qwnext-spectate --browse [master:porta...]` imprime a lista e o total de servidores que responderam.

## 3. Testes
Em `tests/test_main.cpp`:
- **Reliable básico:** enfileira um comando, ele sai com o bit 31 e é liberado no ack.
- **Browser:** `testBrowserParse` lê uma resposta de master (só o IP público passa; privado, loopback, multicast e zero caem; enquadramento quebrado é recusado), recusa um print e um `maxclients` fora da faixa, e uma de `status` (texto vermelho, modo `4on4`, espectador fora da contagem, `status` do KTX), e recusa um cabeçalho errado.
- **Perda:** transmite as sequências 1, 2 e 3, o servidor confirma a 3 sem o bit de reliable, e o reliable precisa ser reenviado no próximo pacote.

## 4. Limites conhecidos e próximos passos
- Não há fragmentação de pacotes grandes. O QW 28 não usa; o FTE negocia isso como `PROTOCOL_VERSION_FRAGMENT` ("FRAG"), que fica para depois do M1.
- O byte de perda do `clc_move` leva a perda medida (`net().loss`), que o servidor repassa a todos: é o PL do nosso jogador no placar. Não contam como perda o pacote que o servidor segurou (choke) nem a resposta única a dois movimentos que saíram juntos (abaixo de 77 fps). Até 25/12/2026 ia sempre 0.
- **`cl_delay_packet_target MS`** (0 a 155; menu Player, "Play with the ping of") segura o que chega até o ping dar esse valor, para igualar com quem está longe. **`cl_delay_packet MS`** (0 a 150) soma um valor fixo, metade em cada sentido. Os pacotes saem na ordem em que entraram (`hold`). A mudança é dita no chat e recusada durante a partida, como no ezQuake; falta o `_deviation`.
- **`cl_c2sdupe 0..3`** (menu Player, "Send each move again") manda cada pacote de movimento de novo, contra perda. O servidor descarta a sequência repetida. Desligado por padrão: cada pacote já leva os três últimos movimentos.

## Envio regular (`cl_steadysend`)

Ligado por padrão (menu Player, "Steady sending to the server"). O servidor espera um movimento nosso a cada 13 ms. Com `cl_maxfps`, o laço dorme entre os quadros, e o movimento vencido esperava o quadro seguinte. Agora, se um movimento vence antes do quadro, o laço acorda na hora dele, lê o mouse e o teclado, fala com o servidor, não desenha nada e volta a esperar o quadro (`sendOnly` em `client.cpp`). O tempo dessas voltas entra no próximo quadro desenhado.

Atraso médio de cada movimento, em servidor local (25/12/2026):

| `cl_maxfps` | Desligado | Ligado |
|---|---|---|
| 144 | 3,24 ms | 0,58 ms |
| 324 | 1,62 ms | 0,60 ms |
| 1078 | 0,64 ms | 0,50 ms |

Sem limite não há espera, e fica em 0,30 ms. Com V-sync ligado e sem `cl_maxfps`, quem segura o laço é o driver, e isto não ajuda. A medida sai no fim do `--selftest` ao vivo ("moves sent"); com `--capped` o selftest obedece ao limite.

**Troca de mapa:** o servidor manda `changing` e `reconnect`. Quem estava jogando pede o mapa novo (`new`) na hora; só quem ainda estava entrando espera até 1,5 s, porque um comando já a caminho faz o servidor recomeçar sozinho e um `new` a mais daria duas entradas.
