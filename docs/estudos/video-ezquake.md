# Vídeo: o que o ezQuake tem e nós não

Comparação feita em 25/12/2026 entre `help_variables.json` do unezQuake e o cliente (567 variáveis do grupo gráfico): 75 estão no nosso menu, 114 só no console, 378 não existem aqui. A maior parte das 378 não faz falta: OpenGL antigo (`gl_program_*`, `gl_finish`, `vid_renderer`), posição de HUD antigo (`*_x`, `*_y`), regulagem fina das partículas dele (`gl_particle_*`, `r_part_*`), que aqui são outras (`fx_*`).

O que muda algo para quem joga, na ordem em que deve entrar:

1. **Monitor e janela:** `vid_displaynumber`, `vid_win_borderless`, `vid_win_save_pos`, `vid_win_save_size`, `vid_flashonactivity`, `vid_minimize_on_focus_loss`.
2. **Imagem:** `vid_framebuffer_fxaa`, `gl_modulate`, `gl_lumatextures`, `gl_picmip`, `gl_playermip`, `gl_textureless`.
3. **Neblina:** `r_fx_fog*`, `r_skywind`.
4. **Luz e efeito:** `gl_powerupshells`, `gl_caustics`, `gl_coronas`, `r_shadows`, `gl_motion_blur`, `gl_outline_use_player_color`, `r_lightflicker`, `r_lightdecayrate`.
5. **Capturas:** `sshot_format`, `sshot_autoname`, `image_jpeg_quality_level`.
6. **Várias câmeras em demo:** `cl_multiview`, `cl_mvinset*`, `cl_mvdisplayhud`.
7. **Clima:** `gl_weather_rain`, `r_part_rain`.
