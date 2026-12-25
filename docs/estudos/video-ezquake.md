# Vídeo: o que o ezQuake tem e nós não

Comparação feita em 25/12/2026 entre `help_variables.json` do unezQuake e o cliente (567 variáveis do grupo gráfico): 75 estão no nosso menu, 114 só no console, 378 não existem aqui. A maior parte das 378 não faz falta: OpenGL antigo (`gl_program_*`, `gl_finish`, `vid_renderer`), posição de HUD antigo (`*_x`, `*_y`), regulagem fina das partículas dele (`gl_particle_*`, `r_part_*`), que aqui são outras (`fx_*`).

O que muda algo para quem joga, na ordem em que deve entrar:

1. **Monitor e janela:** feito em 25/12/2026, menos `vid_minimize_on_focus_loss`.
2. **Imagem:** `gl_lumatextures`, `gl_picmip`, `gl_playermip`, `gl_textureless`.
3. **Neblina:** feita em 25/12/2026; faltam `r_fx_fog_usemap` e `r_skywind`.
4. **Luz e efeito:** `gl_coronas`, `gl_motion_blur`, `gl_outline_use_player_color`, `r_lightflicker`, `r_lightdecayrate`.
5. **Capturas:** feito em 25/12/2026, menos `sshot_autoname`.
6. **Várias câmeras em demo:** `cl_multiview`, `cl_mvinset*`, `cl_mvdisplayhud`.
7. **Clima:** `gl_weather_rain`, `r_part_rain`.

## O que refazer em Vulkan, do nosso jeito

Cada item entra desligável no menu, com efeito nosso e aceitando o nome do ezQuake quando existir.

- **Refazer:** brilho em volta das luzes, chuva, desfoque de movimento, faíscas, decalques (marcas de tiro e sprays), HDR com tonemap, relevo fino nas paredes (`gl_detail`), várias câmeras em demo.
- **Virar poucos controles nossos:** as cerca de 50 variáveis de partículas. Quantidade, tamanho, duração e cor sobre os efeitos `fx_*`, com os nomes antigos traduzidos na importação da cfg.
- **Não refazer:** o que só existe por causa do OpenGL (`gl_finish`, `gl_program_*`, `gl_triplebuffer`, `gl_vbo_clientmemory`, `vid_renderer`, `vid_colorbits`). O Vulkan resolve de outra forma e nada mudaria na tela.
- **Já feitos:** FXAA, contorno de quad e pentagrama, neblina, sombras no chão, cáusticas, balanço ao andar e os controles de partículas (`fx_amount`, `fx_size`, `fx_time`, cores). Falta traduzir os nomes antigos de partículas na importação da cfg.
