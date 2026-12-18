# Módulo `client` (src/client)

Liga o estado do protocolo ao renderizador. É usado tanto na demo quanto no espectador ao vivo.

## `scene.h` / `scene.cpp`

- `Scene`: o mapa (`models[1]`), o slot acompanhado, o olho e os ângulos da câmera, e as entidades visíveis (`SceneEntity`: nome do modelo, frame, origem, ângulos). Submodelos BSP aparecem como `*N`.
- `playerCurrent(parser, slot)`: diz se o jogador está no lote mais novo de `svc_playerinfo` (`PlayerState::sequence`) e não é espectador (`*spectator 1`). Um jogador fora desse lote não é desenhado e não pode ser acompanhado.
- `buildScene(parser, track, out)`:
  - segue `track` se ele estiver atual; senão, segue o primeiro jogador atual; sem nenhum, `tracked = -1` e quem chamou mantém a câmera livre (M2-D4);
  - o olho fica na origem + 22, com os ângulos do usercmd;
  - as entidades vêm do último quadro válido de packet entities, mais os outros jogadores atuais, com o corpo inclinado `-pitch/3`.

# Reprodução de demo (`src/demo/player.h`)

`DemoPlayer(path)` toca um QWD no tempo da demo:
- `advance(dt)` soma `dt` ao relógio, só quando não está pausado, e passa ao `SvcParser` todo registro com tempo até o relógio. Guarda um registro lido adiantado para saber o tempo dele.
- `dem_cmd` avança a sequência de saída e `dem_set` a redefine. Cada `dem_read` vai ao parser sem os 8 bytes do netchan.
- Um pacote connectionless com `svc_disconnect` (o EndOfDemo) marca o fim. O fim do arquivo também.
- `serverdataCount()` sobe a cada `svc_serverdata`, que é como quem chama percebe a troca de mapa.
- Um erro de arquivo ou de parse fica em `error()`, com o tempo e o motivo; depois disso, `advance` devolve `false`.

Testes (`testDemoPlayer`):
- um arquivo inexistente gera erro;
- com `QWNEXT_QWD=demo`, a demo toca até o fim em passos de 0,1 s, pausando uma vez (o relógio não anda pausado);
- depois, cópias truncadas em 3 bytes, um terço e metade precisam terminar ou dar erro com motivo.

Resultado com ASan:
- `m1.qwd`: 8 s, 1 mapa;
- `pub1b.qwd`: 599 s, 2 serverdata (e1m2 e depois dm3) e 4088 quadros com jogador acompanhado.
