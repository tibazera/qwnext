# Arte nova (`tools/art`)

Como as texturas do QWNext são feitas. O carregador que as mostra no jogo está em `client.md`, "Arte nova".

## Regra

A arte é nossa. O gerador de imagens nunca recebe uma textura da id Software: recebe uma descrição em palavras e, quando a posição de rebites e chapas importa, uma guia plana desenhada por nós a partir das medidas. Do original só se aproveitam o nome, o tamanho, essas medidas e a cor média.

## Passos

1. **Inventário:** `python tools/art/inventory.py ID1 SAIDA dm3 [mapas]` lista as texturas por área visível (`inventory.csv`) e monta folhas para olhar. No dm3 são 57; em dm2, dm3, dm4 e dm6 juntos, 104.
2. **Geração:** Codex, modelo `gpt-6.3-astra` com esforço `low` (decisão do usuário), uma imagem por textura, de 1254x1254.
3. **Acabamento:** `python tools/art/finish.py ID1 BRUTO PRONTO dm3` faz as bordas opostas se encontrarem, puxa a cor média 80% na direção da original, para o mapa manter o clima, e grava `textures/NOME.jpg` com o lado maior em 1024. Os frisos (`tech04_*`) são tiras cortadas de outra textura nossa, listadas em `BRUTO/trims.txt`. Lâmpadas ficam em `BRUTO/glow.txt` e saem em `NOME_luma.jpg`, para brilharem sozinhas.
4. **Conferência:** cada ponto de nascimento do mapa, arte do Quake contra a nossa, no `qwnext-view --newart all`.

## Estilo

Metal, pedra e cabos com aparência real, envelhecidos e foscos; vista plana e de frente, luz só de cima e suave, sem sombra projetada; mesma disposição de chapas e rebites do original, para paredes vizinhas casarem.

## Limites atuais

- As imagens vêm com 1254 pixels; 4K de verdade depende de gerar por partes ou de detalhe procedural.
- Só cor: relevo e brilho ainda não existem no renderizador.
