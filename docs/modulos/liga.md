# Liga: a página da QWLeague

`src/client/league.{h,cpp}`, `ui/rml/league.rml`, `ui/rcss/league.rcss`. Aba em todos os temas; `menu_league 0` (Ajustes > Interface) tira a aba.

**O que mostra**, sem conta, de `https://qwleague.com/api/`: `season`, `queue/stats` (quem está na fila por modo), `leaderboard?mode&region` (50 primeiros; a linha do próprio jogador fica marcada quando o nome é igual), `matches` (20 últimas) e `tournaments`. Um só `curl` busca as cinco respostas, com o nome honesto `QWNext`, só sem janela de terminal (`startHidden`, `src/app/win_keys.cpp`), com a página aberta e no máximo uma vez por minuto (dez segundos depois de uma falha). Cada resposta tem limite de 2 MB, é lida por um leitor de JSON com limite de profundidade, e o que não é como se espera fica de fora. "Live now" vem da nossa própria lista de servidores: os que têm `qwleague` no nome e gente jogando.

**Demos:** um clique numa partida roda `league_demo ID`, que baixa `api/matches/ID/demo` para `demos/hub/qwleague_ID.mvd` (nome nosso, seguro de gravar) pelo mesmo caminho das demos do hub, e abre.

**Entrar numa partida.** O site aceita qualquer cliente de QuakeWorld: dá uma linha para colar, `setinfo qwleague_token T; spectator 0; cl_proxyaddr P; connect S`. O cliente não abre nada fora dele: "Copy the address" copia `qwleague.com/play` para colar no navegador; quando a janela volta ao foco, e só se o endereço foi copiado por aqui, a área de transferência é lida e, se tiver essa linha, aparece "Join the match". A mesma linha colada no console também funciona. Regras em `parseLeagueJoin`: só esses quatro comandos, com letras seguras; qualquer outro na linha e ela é recusada.

- O token vai só no pedido de conexão ao servidor daquela linha. Conectar a outro servidor o esquece. Nunca vai para a cfg nem para o histórico do console.
- O caminho (`cl_proxyaddr`) e o papel de jogador valem só para essa conexão: os do jogador não mudam.
- Não mandamos `setinfo qwl N`: é o aviso de um protocolo do cliente deles que não temos.

## Conta e fila

`src/client/league_account.{h,cpp}` (estado, fila, partida), `src/net/https.{h,cpp}` (perguntas ao site), `src/net/signin.{h,cpp}` (entrada pelo navegador). Uso da API autorizado pela QWLeague, informado pelo dono do projeto em 01/01/2027. Nos identificamos como `QWNext`; não mandamos `X-QWL-Client`, que é do cliente deles. Resposta 426 vira "atualize o cliente".

**Entrar.** E-mail (ou nome) e senha na própria página: `POST /api/login`. Google e Discord só aceitam senha no navegador: um clique no botão deles abre o navegador em `/api/auth/PROVEDOR/login?client=PORTA&state=S&challenge=H`, e o site devolve um código para uma porta nossa em 127.0.0.1 (`SignInDoor`); a troca é `POST /api/auth/client/exchange {code, verifier}`. O `state` recusa código de outra pessoa, o `verifier` (PKCE) torna inútil um código copiado. É a única coisa que o cliente abre fora dele, e só por esse clique.

**O que é secreto.** A senha é apagada da memória ao ser enviada; nunca vai para arquivo, console, histórico nem linha de comando. Fica guardada só a sessão, fora da pasta do jogo: `%APPDATA%/qwnext/league.session`, selada para aquele usuário do Windows (DPAPI); no Linux, `~/.local/share/qwnext/`, com permissão 0600. Sair apaga o arquivo. No Windows usamos WinHTTP, sem programa de fora; no Linux, `curl` recebendo tudo pela entrada padrão. Nenhum redirecionamento é seguido, então a sessão não vai para outro site.

**Uma linha só** faz as perguntas, uma de cada vez, e o jogo só lê o estado: nada espera pela rede num quadro. Ritmo: `heartbeat` a cada 3 s na busca ou na partida, 8 s com a página aberta, nada no resto; a partida a cada 1 s enquanto se forma e 3 s depois. Fechar o jogo buscando sai da fila.

**Buscar.** O pareamento usa o ping medido até cada servidor: antes da fila, se não há medida da última hora, oito pacotes STUN para cada servidor e proxy do continente (`measurePings`) e `POST /api/pings`. Modos em `league_modes`, `league_quick 1` para jogo rápido. Continente e ping máximo ficam na conta.

**Partida.** `ready_check` (aceitar ou recusar; com `league_alert 1` a página abre sozinha, com som), `banning` (escolher e vetar mapas), `spawning`, `active`: entra no servidor sozinho, pelo caminho escolhido pela liga, com até três tentativas (a partir da segunda, direto). Uma partida que já estava em andamento ao abrir o jogo não é entrada sozinha: há o botão. Endereço, porta, token e mapas só passam com letras seguras.

**O que fica no site:** criar conta, amigos, conversa, times, partidas combinadas e torneios, e a oferta de jogar acima do ping máximo (`cap-offer`).

Comandos da conta: `league_login [google|discord|stop]`, `league_logout`, `league_pool ranked|quick`, `league_want MODO`, `league_home CONTINENTE`, `league_cap +|-`, `league_search`, `league_leave`, `league_accept`, `league_decline`, `league_vote MAPA pick|ban`, `league_enter`.

Testes: `testLeagueAccount` em `tests/test_main.cpp`; `tests/league_server.py PORTA [ETAPA]` é uma liga de mentira em 127.0.0.1, usada pelo cliente em `--selftest` com `QWNEXT_LEAGUE_TEST=http://127.0.0.1:PORTA` (a conta do jogador não é tocada).

Comandos: `league`, `league_open [PÁGINA]`, `league_list MODO REGIÃO`, `league_demo ID`, `league_join ["LINHA"]`. Teste: `testLeague` em `tests/test_main.cpp` e `--selftest-page league`.
