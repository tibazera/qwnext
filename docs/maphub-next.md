# Maphub Next — teste local

`maphub_next` é uma reconstrução experimental do `maphub_v2` fornecido pela instalação local.
O layout continua sendo de **bps**. A geometria é recuperada do BSP e recompilada;
não é um mapa desenhado manualmente do zero. As texturas são desenhadas proceduralmente,
sem copiar pixels do mapa original, com o pipeline usado pelo Museum.

O gerador está em `tools/maphub_map.py`. Ele produz um `.map` editável, WAD, BSP2,
iluminação colorida, texturas PNG, céu e relatório de verificação. Cada textura conserva
as dimensões lógicas e as coordenadas UV da referência; líquidos, animações e recortes
mantêm os prefixos que o motor reconhece. Os materiais são uma primeira interpretação
visual e ainda não reproduzem todos os desenhos e símbolos da referência.

## Gerar

Requer Python com NumPy/Pillow, `pak0.pak` do usuário e
[ericw-tools 2.x](https://github.com/ericwa/ericw-tools/releases) com `bsputil --decompile`.
Não usar o ericw 0.18.1 do Museum para este mapa: ele não tem descompilação e falha em
faces degeneradas recuperadas deste BSP.

```powershell
python tools/maphub_map.py C:/qwnext/qw/maps/maphub_v2.bsp build/maphub-rebuild/play --ericw build/maphub-rebuild/ericw
python -m unittest discover -s tests -p test_maphub_map.py
```

`--prepare` gera fonte e arte sem compilar. A compilação de colisões pode consumir vários
GB de memória. O teste usa VIS rápido e iluminação sem `extra4`, como primeira versão
para experimentar; não é uma compilação final de distribuição.

A pasta de saída é uma base isolada: o gerador copia o `pak0.pak` fornecido e grava os
assets em `qwnext/`. Para jogar nela é necessário disponibilizar o servidor local KTX
do pacote QWNext em `qwnext/server/`, assim como no Museum. `pak1.pak`, se disponível,
fornece os modelos adicionais usados pela referência. Esses arquivos locais não devem
ser adicionados ao repositório ou redistribuídos com o mapa.

O BSP recompilado tem aproximadamente 49 MB. O servidor local reserva 128 MB para
carregá-lo; é necessário usar o cliente recompilado com esse ajuste em `local_server.h`.

O comando no console é `map maphub_next`. O original `maphub_v2` continua separado.
Os dois hubs usam configurações locais `configs/usermodes/maphub_next.cfg` e
`configs/usermodes/maphub_v2.cfg` com
`srv_practice_mode 1`: o KTX ignora `trigger_multiple` durante o aquecimento normal,
o que impedia a abertura da passagem à esquerda do respawn. Os outros mapas mantêm
a configuração normal. O teste `tests/test_maphub_play.ps1 -Base PASTA` percorre essa
passagem e confirma que o jogador alcança a parte inferior.

## Verificar

Os testes cobrem nomes animados e líquidos, transparência, limites do arquivo BSP,
paleta sem fullbright acidental, determinismo da arte e leitura das árvores de colisão.
Após compilar, o gerador compara classes de entidades, propriedades de interação,
quantidade de submodelos e colisão nos spawns com a referência. Também registra diferenças
de conteúdo em 20 mil pontos do mundo, para os hulls visual e do jogador em pé.

O relatório não certifica fidelidade geométrica completa: amostragem não detecta toda
diferença, não testa movimentos de portas ou todas as rotas de teletransporte, e a
descompilação pode perder brushes de clip e detalhes do arquivo-fonte original.
O `.map` original do autor seria a melhor base para eliminar essas diferenças.
