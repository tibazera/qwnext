# Liga: a página da QWLeague

`src/client/league.{h,cpp}`, `ui/rml/league.rml`, `ui/rcss/league.rcss`. Aba em todos os temas; `menu_league 0` (Ajustes > Interface) tira a aba.

**O que mostra**, sem conta, de `https://qwleague.com/api/`: `season`, `queue/stats` (quem está na fila por modo), `leaderboard?mode&region` (50 primeiros; a linha do próprio jogador fica marcada quando o nome é igual), `matches` (20 últimas) e `tournaments`. Um só `curl` busca as cinco respostas, com o nome honesto `QWNext`, só sem janela de terminal (`startHidden`, `src/app/win_keys.cpp`), com a página aberta e no máximo uma vez por minuto (dez segundos depois de uma falha). Cada resposta tem limite de 2 MB, é lida por um leitor de JSON com limite de profundidade, e o que não é como se espera fica de fora. "Live now" vem da nossa própria lista de servidores: os que têm `qwleague` no nome e gente jogando.

**Demos:** um clique numa partida roda `league_demo ID`, que baixa `api/matches/ID/demo` para `demos/hub/qwleague_ID.mvd` (nome nosso, seguro de gravar) pelo mesmo caminho das demos do hub, e abre.

**Entrar numa partida.** O site aceita qualquer cliente de QuakeWorld: dá uma linha para colar, `setinfo qwleague_token T; spectator 0; cl_proxyaddr P; connect S`. O cliente não abre nada fora dele: "Copy the address" copia `qwleague.com/play` para colar no navegador; quando a janela volta ao foco, e só se o endereço foi copiado por aqui, a área de transferência é lida e, se tiver essa linha, aparece "Join the match". A mesma linha colada no console também funciona. Regras em `parseLeagueJoin`: só esses quatro comandos, com letras seguras; qualquer outro na linha e ela é recusada.

- O token vai só no pedido de conexão ao servidor daquela linha. Conectar a outro servidor o esquece. Nunca vai para a cfg nem para o histórico do console.
- O caminho (`cl_proxyaddr`) e o papel de jogador valem só para essa conexão: os do jogador não mudam.
- Não mandamos `setinfo qwl N`: é o aviso de um protocolo do cliente deles que não temos.

**O que fica no site:** conta, fila, votação de mapas, amigos. A API para isso existe, mas é feita para o cliente deles; usar daqui depende de autorização da QWLeague.

Comandos: `league`, `league_open [PÁGINA]`, `league_list MODO REGIÃO`, `league_demo ID`, `league_join ["LINHA"]`. Teste: `testLeague` em `tests/test_main.cpp` e `--selftest-page league`.
