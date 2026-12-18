# Módulo `ui`: fonte, HUD e menu (M2 A5)

O código fica em `src/ui/`. Entra na biblioteca `qwrender` e não depende de SDL. Por decisão do D13, a interface é moderna e não reaproveita o menu clássico do Quake.

## Por que ainda não é RmlUi

O M2-D3 escolheu o RmlUi. Quando fui fazer o download da biblioteca (FetchContent), a ação foi bloqueada nesta sessão. Para o piloto, a interface foi feita direto sobre o overlay 2D do renderizador (veja `render.md`). Esse overlay segue o modelo de dados do `RenderInterface` do RmlUi 6.x: triângulos com posição, cor RGBA8 pré-multiplicada e UV, uma textura por draw, translação e scissor. Por isso, quando o RmlUi entrar, o backend Vulkan dele vai só traduzir chamadas para `Overlay`. As telas abaixo podem ser reescritas em RML/RCSS sem mexer no renderizador.

## `font.{h,cpp}`: `Font`

- O FreeType rasteriza os glifos Latin-1 (32–126 e 160–255) de um TTF, em um tamanho só, num atlas de 512 px de largura. O empacotamento é em prateleiras, com 1 px de folga entre glifos.
- O atlas é branco pré-multiplicado pela cobertura do glifo. Ele vira uma textura de overlay (`createOverlayTexture`).
- `draw()` gera um quad por glifo e junta draws seguidos que usam a mesma textura.
- `latin1()` converte UTF-8 para Latin-1. Tudo acima de U+00FF, e qualquer sequência malformada, vira `?`. Os acentos do português funcionam.
- `defaultFontPath()` procura DejaVu Sans no Linux e Segoe UI ou Arial no Windows. O cliente aceita `--font` para escolher outra.
- No MinGW, o FreeType é ligado estaticamente via pkg-config, junto com os codecs que ele puxa. O `.exe` depende só de DLLs do sistema, de `SDL3.dll` e de `vulkan-1.dll`.

## `hud.{h,cpp}`: barra inferior

`buildHud(overlay, font, HudState, w, h)` desenha uma faixa escura no rodapé, com uma linha de destaque azul. Da esquerda para a direita:
- selo de estado (`rodando`, `pausado`, `fim`, `conectando`, `ao vivo`);
- origem (`demo arquivo.qwd` ou `live host:porta`);
- `seguindo <nome>`, centralizado;
- mapa e relógio da demo, à direita.

`overlayRect()` é a primitiva de retângulo e usa a textura 0, que é branca.

## `menu.{h,cpp}`: `Menu`

O menu é um painel central com:
- um campo de texto, onde se digita `host:porta` ou o caminho de uma `.qwd`;
- uma linha de aviso, que mostra o último erro;
- os botões "Abrir / conectar", "Voltar" (só quando há uma origem aberta) e "Sair".

O cliente repassa ao menu o texto digitado, o Backspace, o Enter, o movimento do mouse (hover) e os cliques. Em troca, o menu devolve uma `Action`. As coordenadas são em pixels: o cliente converte pontos da janela para pixels por causa de HiDPI.

## Teste

- `qwnext-view --hud` e `--menu` desenham a interface na captura offscreen, com validação limpa.
- O `--selftest` do `qwnext` abre e fecha o menu com uma origem rodando.
- Ainda não há verificação por região dos pixels da interface. Ela entra junto com o A6.
