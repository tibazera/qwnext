# Vídeo: o que o ezQuake tem e nós não

## Presets, lado a lado (28/12/2026)

Há duas listas diferentes na instalação local. O ezQuake oficial usa os arquivos `gfx_gl_fast`, `gfx_gl_faithful`, `gfx_gl_eyecandy` e `gfx_gl_higheyecandy` quando se escolhe um preset no menu. Já `C:\unezquake\qw\autoexec.cfg` acrescenta aliases pessoais chamados `default`, `eyecandy`, `legoquake`, `originalquake` e `simpletextures`.

| ezQuake | O que muda | QWNext mais próximo | Diferença relevante |
|---|---|---|---|
| Fastest (`gfx_gl_fast`) | Texturas externas desligadas, filtro nearest, `picmip 5`, paredes chapadas, céu/água rápidos, sem partículas ou arma na tela. | `minimo` | Mesma direção de FPS; `minimo` também põe o mundo em fullbright. Não reproduz exatamente o pixelamento por `picmip`. |
| Faithful (`gfx_gl_faithful`) | Texturas externas ligadas, filtro bilinear, céu e água normais, sem partículas extras nem luz colorida de arquivo; mantém iluminação dinâmica e arma na tela. | `limpo` / **Competitive remastered** | Era a lacuna principal: textura remasterizada com apresentação clássica, sem os efeitos modernos do perfil QWNext. O perfil agora usa `r_newart 1`, tira bloom/luzes coloridas/céu 3D e desliga efeitos que cobrem o adversário. Mantém `16x` anisotrópico e iluminação dinâmica desligada para o foco competitivo. |
| Eyecandy (`gfx_gl_eyecandy`) | Texturas e luzes externas, partículas, flashblend, iluminação dinâmica e efeitos de projétil; céu e água normais. | `eyecandy` (o preset antigo `qwnext`) | Parecido em intenção; QWNext acrescenta bloom, luz colorida, céu 3D e partículas próprias. |
| High eyecandy (`gfx_gl_higheyecandy`) | Mais partículas, coronas, cáusticas e luzes, mantendo texturas externas. | `higheyecandy` / `maximo` | Equivalentes em qualidade alta; QWNext oferece MSAA 4x e 8x, respectivamente, além de efeitos próprios. |

### Aliases locais do unezQuake

| Alias em `autoexec.cfg` | Característica principal | QWNext mais próximo |
|---|---|---|
| `default` | Texturas externas, filtro suave, anisotrópico 16x, iluminação colorida de arquivo; sem bloom, coronas ou luz dinâmica. | **Competitive remastered**: mesma ideia geral, com arte remasterizada do QWNext e perfil mais limpo. |
| `eyecandy` | Texturas externas, céu `space`, bloom, detalhes, luz dinâmica, coronas, superfícies e partículas. | `eyecandy` ou `higheyecandy`. |
| `legoquake` | Texturas originais em nearest, `miptexlevel 3`, céu rápido e itens simples. | `minimo`, aproximado; não há preset Lego dedicado. |
| `originalquake` | Textura original, céu/água normais, sem partículas/luzes e sem arma na tela. | `classico` ou `Fast`, aproximados; ambos mantêm alguns elementos que esse alias remove. |
| `simpletextures` | Paredes e pisos chapados com cores configuráveis, céu/água rápidos e itens simples. | `minimo` mais `r_wallcolor`/`r_floorcolor`; não há um botão dedicado com esse nome. |

**Conclusão para o visual pedido:** o que faltava era o meio-termo “remaster fiel” do `default` local e do `Faithful` oficial. Ele agora é o preset **Competitive remastered**; `r_newart 1` escolhe arte remasterizada, enquanto `r_newart 2` continua sendo a alternativa de arte nova, mais moderna. `Fast`/`Faithful` mantêm a arte original para quem quiser esses estilos.

Referências do ezQuake: [os arquivos `gfx_*` são os presets da opção Graphics settings](https://github.com/QW-Group/ezquake-source/blob/master/misc/cfg/how_to_use_these_files.txt), [Fast](https://github.com/QW-Group/ezquake-source/blob/master/misc/cfg/gfx_gl_fast.cfg), [Faithful](https://github.com/QW-Group/ezquake-source/blob/master/misc/cfg/gfx_gl_faithful.cfg), [Eyecandy](https://github.com/QW-Group/ezquake-source/blob/master/misc/cfg/gfx_gl_eyecandy.cfg) e [High eyecandy](https://github.com/QW-Group/ezquake-source/blob/master/misc/cfg/gfx_gl_higheyecandy.cfg).

Comparação feita em 25/12/2026 entre `help_variables.json` do unezQuake e o cliente (567 variáveis do grupo gráfico): 75 estão no nosso menu, 114 só no console, 378 não existem aqui. A maior parte das 378 não faz falta: OpenGL antigo (`gl_program_*`, `gl_finish`, `vid_renderer`), posição de HUD antigo (`*_x`, `*_y`), regulagem fina das partículas dele (`gl_particle_*`, `r_part_*`), que aqui são outras (`fx_*`).

O que muda algo para quem joga, na ordem em que deve entrar:

1. **Monitor e janela:** feito em 25/12/2026, menos `vid_minimize_on_focus_loss`.
2. **Imagem:** `gl_lumatextures`, `gl_picmip`, `gl_playermip`, `gl_textureless`.
3. **Neblina:** feita em 25/12/2026; faltam `r_fx_fog_usemap` e `r_skywind`.
4. **Luz e efeito:** `gl_coronas`, `gl_motion_blur`, `gl_outline_use_player_color`, `r_lightflicker`, `r_lightdecayrate`.
5. **Capturas:** feito em 25/12/2026, menos `sshot_autoname`.
6. **Várias câmeras em demo:** `cl_multiview`, `cl_mvinset*`, `cl_mvdisplayhud`.

## O que refazer em Vulkan, do nosso jeito

Cada item entra desligável no menu, com efeito nosso e aceitando o nome do ezQuake quando existir.

- **Refazer:** desfoque de movimento, faíscas, decalques (marcas de tiro e sprays), HDR com tonemap, relevo fino nas paredes (`gl_detail`), várias câmeras em demo.
- **Virar poucos controles nossos:** as cerca de 50 variáveis de partículas. Quantidade, tamanho, duração e cor sobre os efeitos `fx_*`, com os nomes antigos traduzidos na importação da cfg.
- **Não refazer:** o que só existe por causa do OpenGL (`gl_finish`, `gl_program_*`, `gl_triplebuffer`, `gl_vbo_clientmemory`, `vid_renderer`, `vid_colorbits`). O Vulkan resolve de outra forma e nada mudaria na tela.
- **Já feitos:** FXAA, contorno de quad e pentagrama, neblina, sombras no chão, cáusticas, balanço ao andar e os controles de partículas (`fx_amount`, `fx_size`, `fx_time`, cores). Também o brilho em volta das lâmpadas (`gl_coronas`), a chuva (`gl_weather_rain`) e a importação dos nomes antigos de partículas.
