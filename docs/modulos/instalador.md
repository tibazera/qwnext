# Instalador do Windows

`tools/QWNextSetup.cs` (C# 5, .NET Framework que já vem no Windows), montado por `tools/package-installer.ps1`. O desenho segue a ideia do instalador da QWLeague (um cartão sem moldura, apresentação à esquerda, etapas à direita), com código e imagens nossos. Imagens: `tools/setup/slide1..3.jpg`, capturas do próprio jogo. Letras: Saira Condensed, a do menu, dentro do programa.

- **Primeira tela:** procura um Quake sozinho (quem abre links `qw://`, Steam, GOG e as pastas de costume em cada disco), prefere um jogo completo e diz se é completo ou shareware. Mostra o espaço livre no destino, ou que o QWNext já está ali e será atualizado. As duas pastas podem ser digitadas ou coladas, além de escolhidas no botão.
- **Instalação** (`CopyGame`): tudo é montado numa pasta provisória ao lado e só no fim toma o lugar do destino; uma falha não deixa nada. Recusa, dizendo por quê: pasta com arquivos de outra coisa, jogo aberto, Arquivos de Programas e Windows (o jogo grava ao lado de si), falta de espaço.
- **Instalar por cima** (`Merge`): vale para a pasta que tem o QWNext, para a que sobrou com configs e demos depois de desinstalar e para qualquer uma chamada `qwnext`. Troca só os arquivos do programa; PAKs, mapas, configs, demos e os outros pacotes de arte ficam. Se um arquivo não puder ser trocado, todos voltam ao que eram. O destino já vem preenchido com a instalação que o Windows conhece. Se a pasta já tinha arquivos sem a lista `installed.txt`, a lista nova começa com `*shared`, e desinstalar com tudo apaga só a lista e a pasta `qwnext`, nunca a pasta inteira.
- **Desinstalar** (`RemoveGame`): entrada em Aplicativos do Windows e `uninstall.exe`, o mesmo programa sem os pacotes. Só mexe numa pasta com `qwnext/installed.txt`, a lista do que foi instalado. Sem a caixa marcada, apaga só essa lista: configs, demos e o que foi acrescentado ficam. Com ela, apaga a pasta toda. Recusa com o jogo aberto. Os atalhos só saem se apontam para essa pasta.
- **Destino sugerido:** `C:\QWNext` (o disco do Windows), ou onde o QWNext já foi instalado. Um usuário comum pode criar pasta ali, sem pedir administrador.
- **Antivírus:** o programa não é assinado, então o Defender pode barrar por desconfiança. "Jogar" mostra isso em palavras e onde ver o nome da detecção. O que resolve de vez é assinar o `qwnext.exe` e o instalador, e enviar o arquivo barrado à Microsoft como falso positivo.
- Inglês, ou português quando o Windows está em português. Tab, Enter, Espaço e Esc funcionam.
- `QWNext-Setup.exe /preview N` mostra a tela N (0 a 6) sem fazer nada.

Teste: `powershell -File tests/test_installer.ps1`.
