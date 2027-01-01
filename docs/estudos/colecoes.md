# Coleções: um visual em tudo

Pedido: levar a ideia dos Rangers a armas, itens, modelos, texturas e céus. Por enquanto, tudo liberado. Este estudo diz como fazer, o que o cliente já aceita e o que falta programar. Os níveis e conquistas (`conquistas.md`) entram depois, sem refazer nada: cada peça já pode dizer o nível em que abre.

## A ideia: conjuntos

Cada conjunto tem um tema e veste tudo: o Ranger, as armas, os itens, as caixas, o céu e as paredes. O jogador usa o conjunto inteiro com um clique ou mistura peças.

| Conjunto | Tema | Ranger | Céu |
|---|---|---|---|
| **Forge** | aço escuro, bronze, luz âmbar | Forge Knight | fim de tarde sobre fundições, brasas |
| **Arena** | titânio, preto, linhas laranja | Gladiator | noite limpa, holofotes, cidade ao longe |
| **Rune** | ferro gravado, latão, couro, luz azul fria | Rune Marine | aurora sobre montanhas de pedra |

Depois, se estes agradarem: gelo, lava, deserto, pântano.

## O que já dá e o que falta

| Parte | Hoje | Falta programar |
|---|---|---|
| Ranger | pronto: `progs/players` | nada |
| Céu | pronto: `env/NOME_*.jpg`, menu "Sky pictures" | nada; `tools/art/sky_from.py` faz as seis imagens de um panorama |
| Paredes | pronto: `textures/packs/all/NOME` ou por mapa | nada |
| Armas (mão, chão e projétil) | `arsenal/ARMA/NOME`: só a imagem veste o modelo QWNext | vestir também o modelo do Quake, sem distribuir o modelo |
| Itens, chaves, caixas | cinco visuais fixos | pasta de skins como a das armas, e a escolha no menu |
| Efeitos (foguete, raio, explosão) | opções soltas | uma predefinição por conjunto |
| Conjunto inteiro | não há | um comando e um botão que escolhem tudo de uma vez |

O caminho mais simples: uma pasta por conjunto, `qwnext/sets/NOME/`, com as mesmas subpastas da Remaster e um `set.txt` (nome, autor, nível). O carregador passa a ler a pasta do conjunto escolhido antes das outras; o que faltar vem da Remaster. Assim armas, itens e caixas entram de uma vez com uma só mudança.

## Regras do desenho

1. **A forma não muda.** É a do Quake, lida do jogo do próprio jogador. Ninguém fica mais difícil de ver, e nada da id é distribuído.
2. **A cor que informa não muda.** Armadura verde, amarela e vermelha; Quad azul; Pentagrama vermelho; chaves prata e ouro; vida com cruz vermelha. O tema entra nas bordas, no material e no desgaste.
3. **Foguete, granada e raio** ficam do mesmo tamanho e com o mesmo brilho.
4. **Céu e paredes** ficam mais escuros que os jogadores e sem desenho atrás do qual alguém suma. Paredes são feitas por família, com `seams.py`, para encaixar.
5. **Sem marcas, letras ou cópia** de arte de outros jogos.

## Trabalho e tamanho

- Um conjunto: cerca de 30 peles de modelo e 22 pinturas de caixa. A Remaster ocupa 68 MB em PNG; cada conjunto, o mesmo. Por isso cada um deve ser baixado à parte, só por quem quer.
- As peças que só mudam de cor (armaduras, chaves, quadros animados) saem sozinhas de `skin_fit.py`.
- As paredes são a parte cara: milhares de texturas. Começar por um mapa por conjunto (dm3, dm2, dm6), não por todos.
- Modelos novos de verdade, com outra forma, ficam para depois dos três conjuntos.

## Ordem

1. **Piloto Forge:** lança-foguetes, armadura, Quad e céu, para aprovar o estilo.
2. Programar os conjuntos (`sets/`), com a escolha no menu e no museu.
3. Completar o Forge; depois Arena e Rune.
4. Paredes de um mapa por conjunto.
5. Ligar os níveis e as conquistas.
