# Módulo `net`: UDP e netchan

**Arquivos:** `src/net/udp.h`, `udp.cpp`, `netchan.h`, `netchan.cpp`

**Referência:** `net_chan.c` do Quake/ezQuake (`Netchan_Transmit`, `Netchan_Process`).

## 1. `udp`: socket IPv4

| API | Comportamento |
|---|---|
| `Addr` | IP e porta em ordem de rede. `str()` gera `a.b.c.d:porta`. `resolve("host:porta")` usa o resolvedor do sistema, com porta `27500` quando omitida |
| `UdpSocket()` | Socket não bloqueante. O sistema atribui a porta efêmera no primeiro envio |
| `send(to, data, len)` | `sendto`. Erros são ignorados, porque UDP já é com perda |
| `recv(out, from, timeoutMs)` | Espera um datagrama com `poll`. Devolve `false` se o tempo esgotar |

Hoje só existe a versão POSIX (Linux, inclusive o WSL). Windows e IPv6 entram junto com o cliente gráfico.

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

## 3. Testes
Em `tests/test_main.cpp`:
- **Reliable básico:** enfileira um comando, ele sai com o bit 31 e é liberado no ack.
- **Perda:** transmite as sequências 1, 2 e 3, o servidor confirma a 3 sem o bit de reliable, e o reliable precisa ser reenviado no próximo pacote.

## 4. Limites conhecidos e próximos passos
- Não há fragmentação de pacotes grandes. O QW 28 não usa; o FTE negocia isso como `PROTOCOL_VERSION_FRAGMENT` ("FRAG"), que fica para depois do M1.
- O byte de perda do `clc_move` é sempre 0. Ele vai passar a mostrar a perda real quando existir HUD (`ponytail:` no código).
