# Instalador do Windows

`tools/QWNextSetup.cs` (C# 5, .NET Framework que já vem no Windows), montado por `tools/package-installer.ps1`. O desenho segue a ideia do instalador da QWLeague (um cartão sem moldura, apresentação à esquerda, etapas à direita), com código e imagens nossos. Imagens: `tools/setup/slide1..3.jpg`, capturas do próprio jogo. Letras: Saira Condensed, a do menu, dentro do programa.

- **Primeira tela:** procura um Quake sozinho (quem abre links `qw://`, Steam, GOG e as pastas de costume em cada disco), prefere um jogo completo e diz se é completo ou shareware. Mostra o espaço livre no destino.
- **Instalação** (`CopyGame`): tudo é montado numa pasta provisória ao lado e só no fim toma o lugar do destino; uma falha não deixa nada. Recusa, dizendo por quê: pasta com arquivos, QWNext já instalado, Arquivos de Programas e Windows (o jogo grava ao lado de si), falta de espaço.
- **Desinstalar** (`RemoveGame`): entrada em Aplicativos do Windows e `uninstall.exe`, o mesmo programa sem os pacotes. Só mexe numa pasta com `qwnext/installed.txt`, a lista do que foi instalado. Sem a caixa marcada, apaga só essa lista: configs, demos e o que foi acrescentado ficam. Com ela, apaga a pasta toda. Recusa com o jogo aberto. Os atalhos só saem se apontam para essa pasta.
- Inglês, ou português quando o Windows está em português. Tab, Enter, Espaço e Esc funcionam.
- `QWNext-Setup.exe /preview N` mostra a tela N (0 a 6) sem fazer nada.

Teste: `powershell -File tests/test_installer.ps1`.
