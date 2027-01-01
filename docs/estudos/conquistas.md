# Conquistas e níveis: estudo

Pedido: ter muitas coisas para vestir e ganhá-las jogando no próprio cliente, ligadas a quem faz login. Tudo só no cliente, sem mexer na mecânica.

## O que o Dota 2 faz

| No Dota 2 | O que interessa | No QWNext |
|---|---|---|
| Nível por herói (Dota Plus): terminar a partida dá 50 de XP, vencer dá mais 50 | sobe quem joga, e vencer conta mais | nível por arma e nível do jogador |
| Até o nível 5 é de graça; acima, só assinante | o começo é aberto a todos | tudo de graça, sem assinatura |
| Desafios por herói em três dificuldades, trocados de tempos em tempos | há sempre algo a tentar | desafios por arma: bronze, prata e ouro |
| Cada nível dá fragmentos, gastos numa loja de conjuntos | o jogador escolhe o que abrir | fragmentos ganhos jogando; nunca dinheiro |
| O emblema do herói aparece na partida | mostrar a conquista é parte da graça | emblema no perfil e na Início |
| Passe de Batalha: níveis por missões ou comprados | os prêmios visíveis adiante puxam o jogo | só por missões |

Fontes: página do Dota Plus (dota2.com/plus), passes de 2018 e 2019 (dota2.com) e Liquipedia (The International 10 Battle Pass). Os números são dessas páginas e podem ter mudado.

## Regras

1. **Só aparência.** Nada muda acerto, velocidade, tamanho do corpo ou informação na tela. O corpo novo usa as mesmas medidas do antigo.
2. **O que já é livre continua livre.** Clássico, Remaster, nQuake, camQuake e QWNext não trancam. As conquistas abrem peças extras.
3. **Nunca dinheiro.**
4. **Sem login também funciona**, guardado no computador. Com login, vai junto para qualquer computador.
5. **Dá para desligar** os avisos, e o prêmio só aparece depois da partida.

## Como se ganha

- **Nível do jogador:** hoje, os frags de todas as armas somados (`playerLevel`): nível 2 com 50, 3 com 150, 5 com 500, 8 com 1400. Depois, também partida terminada e vitória, para não premiar só frag.
- **Domínio da arma:** os frags com ela abrem as skins dela (já existe, `skin.txt`).
- **Conquistas**, medidas no que o cliente já lê:

| Nome | O que fazer | Prêmio sugerido |
|---|---|---|
| First blood | o primeiro frag | 1 fragmento |
| Direct line | 10 frags seguidos sem morrer | skin de foguete |
| Conductor | 100 frags de raio | skin da shaft |
| Carpenter | 100 frags de nailgun e super nailgun | skin das nailguns |
| Old school | vencer um duelo só com shotguns | skin da shotgun |
| Lumberjack | 10 frags de machado | skin do machado |
| Quad damage | 5 frags com um quad | skin do quad |
| Four of us | vencer 10 partidas de 4on4 | um Ranger |
| Map keeper | vencer em 5 mapas diferentes | emblema |
| Regular | jogar em 20 dias diferentes | um Ranger |

## O que precisa ser honesto

O cliente roda no computador do jogador, e o arquivo local pode ser editado. Para aparência que só ele vê, isso basta. Se um dia os outros virem a conquista, quem decide tem de ser o servidor:

- **Agora:** só contam partidas de verdade: terminadas e com outro jogador humano; bot e servidor vazio não contam. Limite por dia.
- **Com login:** o serviço na Cloudflare guarda nível, conquistas e fragmentos por conta, recebe o resumo da partida e recusa o impossível (mais frags que o tempo permite, a mesma partida duas vezes).
- **Conferido:** comparar com o resultado publicado pelo servidor de jogo (estatísticas do KTX). Só estes ganham o selo "verificado".

Ao entrar com login pela primeira vez, vale o maior valor entre o computador e a conta; nada se perde.

## Etapas

1. **Feita:** nível do jogador, Rangers por nível, aviso ao subir, cadeado no menu e no museu.
2. Página Conquistas no menu (o que falta, progresso, prêmio) e a contagem das dez acima.
3. Login próprio (Discord, depois Google) e a conta guardando tudo.
4. Fragmentos e a escolha do que abrir.
5. Resultados conferidos e emblema visível a quem também usa o QWNext.

Espaço: uma linha por jogador e uma por conquista, bem dentro do plano gratuito.
