# Módulo `fs`: sistema de arquivos virtual e checksum do mapa

**Arquivos:** `src/fs/vfs.h`, `vfs.cpp`

**Referência:** `common.c` / `fs.c` do Quake (`COM_FindFile`, `COM_LoadPackFile`) e `CM_LoadMap` do MVDSV, que calcula o checksum.

## 1. API
```cpp
Vfs vfs(basedir, gamedir);                    // gamedir vem do servidor (svc_serverdata)
std::optional<std::vector<uint8_t>> f = vfs.read("maps/dm6.bsp");
std::optional<MapChecksums> cs = mapChecksums(*f);
bool bspOk = validBsp(*f);
bool ok = safeRelativePath("maps/dm6.bsp");
```

## 2. Ordem de busca (igual à do Quake)
Para cada diretório, em ordem: `gamedir` (se for válido e diferente de `qw`/`id1`/`qwnext`), depois `qwnext`, depois `qw`, depois `id1`.

**A pasta `qwnext/`** (`kOwnFolder`) guarda o que é nosso, como a `ezquake/` do ezQuake: `textures`, `progs` e `maps` (`.md3`), `new`, `arsenal`, `configs`, `demos`, `screenshots`, `logs` e, no pacote, `ui` e `server`. Um servidor não pode usá-la como mod nem gravar nela. Os mapas `.bsp` ficam em `qw/maps`, porque o servidor local também os lê. No Linux o programa também se chama `qwnext`: deixe-o fora da pasta do Quake e use `--basedir`.

1. Os `.pak` do diretório, do **maior número para o menor** (`pak9` vence `pak0`). A enumeração vai de `pak0` até `pak99` e para no primeiro erro ao consultar o tamanho de um PAK, inclusive quando o arquivo está ausente.
2. Os arquivos soltos do diretório.

O primeiro que contiver o arquivo vence. Nomes dentro do PAK são comparados em minúsculas.

### Pacotes `.pk3`

Um `.pk3` é um zip com texturas, modelos, mapas ou sons. Todos os da pasta são indexados na abertura, e entre eles vence o último nome em ordem alfabética, como no Quake 3 e no ezQuake.

- `read(nome)`: os `.pk3` ficam por último. Eles só acrescentam o que falta, e o visual do Quake não muda por ter um pacote instalado.
- `read(nome, true)`: os `.pk3` vêm primeiro. É o que a arte nova usa (`client.md`, "Arte nova").

São aceitas entradas guardadas (método 0) e comprimidas (método 8, com o inflate da `stb_image`), de até 256 MB. O arquivo é tratado como hostil: diretório, cabeçalhos e tamanhos são conferidos, e uma entrada que mente sobre o tamanho não é entregue.

## 3. Segurança: o nome vem do servidor
O servidor escolhe o `gamedir` e os nomes dos modelos, então tudo é tratado como entrada hostil.
- `safeRelativePath` rejeita:
  - caminho vazio ou absoluto;
  - `\`, `:` (drive do Windows), componente vazio (`a//b`), `.` e `..`.
- `gamedir` precisa ser **um único componente** seguro. Um `gamedir` inválido é ignorado e a busca continua em `qw` e `id1`.
- **Contenção real:** diretórios, PAKs e arquivos soltos passam por `weakly_canonical`. Assim, um link simbólico que aponte para fora de `basedir` é recusado.
- **PAK:**
  - O cabeçalho precisa ser `PACK`.
  - O diretório (`dirofs`/`dirlen`) precisa caber no arquivo, com `dirlen` múltiplo de 64. Só então ele é lido para a memória, então a alocação tem como teto o tamanho do arquivo.
  - Cada entrada (`pos`/`len`) é verificada contra o tamanho do arquivo antes de entrar no índice.
  - Entradas inválidas são ignoradas.

## 4. Checksum do mapa (`mapChecksums`)
O servidor confere o checksum no `prespawn`.
- `checksum` é o XOR dos MD4 dobrados (`blockChecksum`) de cada lump, **menos as entidades**.
- `checksum2` também ignora visibilidade, folhas e nós.
- `mapChecksums` verifica o tamanho do cabeçalho e os limites dos lumps usados no cálculo. A validação da versão e de todos os lumps, inclusive o de entidades, fica em `validBsp`, usado antes de publicar um mapa baixado.
- **O que o cliente envia:** o `checksum2`, passado por `clientMapChecksum`, como o ezQuake. Assim um mapa refeito só na visibilidade (água transparente) continua valendo, e os mapas GPL contam como os originais da id (tabela `Com_TranslateMapChecksum`). O servidor compara com os dois valores dele. Prova: `tests/live/kick.sh`.

## 5. Download de arquivos (`download.h`, `download.cpp`)
A classe `Download` guarda o estado de uma transferência e o arquivo. Quem decodifica o fio é o `SvcParser` ([proto.md](proto.md), seção 6), e quem conversa com o servidor é a sessão ([app-spectate.md](app-spectate.md)).

**O que pode ser baixado:** mapas e skins. `mapDownloadName` aceita apenas `maps/<nome>.bsp` e `skins/<nome>.pcx`, com o nome em `[A-Za-z0-9_.+-]`, porque ele também vai como argumento do comando `download`. O nome é o que **nós** pedimos; o que o servidor devolve no anúncio é ignorado.

**Destino:**
- O arquivo vai para `basedir/<gamedir>/<nome>`. Com um `gamedir` inválido, vai para `basedir/qw/<nome>`.
- O `basedir` precisa existir.
- O caminho até o destino é percorrido **por descritores**: cada nível é criado com `mkdirat` e aberto com `openat(O_DIRECTORY|O_NOFOLLOW)` relativo ao nível anterior. Um link simbólico em qualquer nível é recusado.
- O descritor do diretório de destino (`dirfd_`) fica aberto. Criação do temporário, publicação (`renameat`) e limpeza (`unlinkat`) são todas relativas a ele. Nenhum caminho é resolvido de novo depois, então trocar um diretório por um link no meio da transferência não redireciona nada.

**Escrita atômica:**
- A gravação vai para um temporário exclusivo no diretório de destino, `<nome>.qwnext-<aleatório>.tmp`.
- Ele é aberto com `openat(O_CREAT|O_EXCL|O_NOFOLLOW)`, então nunca segue link nem trunca um arquivo existente. O ezQuake também abre o temporário de forma exclusiva.
- No fim, o temporário é lido de volta e precisa passar por `validBsp` (`vfs.h`) ou, para skins, por `loadPcxSkin` (PCX de 8 bits menor que 320x200): versão 29 (Quake), 30 (Half-Life) ou BSP2/2PSB, com os 15 lumps dentro do arquivo, inclusive o de entidades. Só então ocorre o `renameat`.
- Qualquer falha remove o temporário: escrita, `fclose`, BSP inválido, `rename` ou o fim da sessão no meio. Um arquivo incompleto ou inválido nunca recebe o nome definitivo.

**Progresso:** `onMessage` devolve `true` quando recebe bytes novos ou muda de estado (início, anúncio, fim, falha). Blocos chunked duplicados, fora da faixa ou antecipados devolvem `false`. Um bloco clássico vazio só conta se mudar o estado.

**Modo clássico:** cada bloco é anexado. `percent == 100` termina o download; antes disso, `wantsNextdl()` pede à sessão um `nextdl` reliable.

**Modo chunked:**
- O anúncio define o tamanho total, com teto de 64 MiB (`kMaxSize`), e cria um vetor de estado por bloco de 1 KiB.
- `due(max, agora)` devolve até `max` blocos que ainda faltam, em rodízio. Um bloco só é pedido de novo depois de 1 s (`kRetryMs`).
- Blocos fora da faixa, duplicados ou recebidos antes do anúncio são ignorados, como no ezQuake.
- O último bloco é cortado no tamanho real.

**Falhas:**
- nome inseguro;
- diretório fora do basedir;
- arquivo inexistente, negado ou cancelado no servidor;
- tamanho acima do teto;
- erro de escrita ou de rename;
- arquivo que não é BSP;
- nome fora de `maps/*.bsp`;
- segundo anúncio na mesma transferência.

## 6. Limites conhecidos
- `.pk3` com zip64 ou criptografia não abre, e o `pak.lst` do ezQuake não é lido: todo `.pk3` da pasta vale.
- Não há cache: cada `read` abre o arquivo de novo. Para o M1 basta, porque só o BSP é lido.

## 7. Testes
- `testSafePath` cobre traversal, absoluto, drive, barra invertida e barra dupla.
- O checksum é validado ao vivo: o servidor aceita o `prespawn` em dm1–dm6.
- `testDownload` cobre:
  - blocos fora de ordem e duplicados;
  - novo pedido só do bloco que falta;
  - corte do último bloco;
  - recusa sem deixar arquivo;
  - modo clássico com `nextdl`;
  - nome com traversal;
  - nome fora de `maps/*.bsp` ou com espaço;
  - BSP inválido, recusado sem deixar arquivo final nem temporário;
  - cabeçalho completo com versão não suportada, e lump de entidades fora do arquivo;
  - cancelamento no meio, que é o que acontece num signon novo: o temporário some e nada é publicado;
  - bloco clássico vazio, que não conta como progresso;
  - `gamedir` que é link simbólico para fora do basedir, recusado sem criar nada lá fora;
  - `gamedir` inválido, que cai em `qw`.
- Ao vivo (`tests/live/dl.sh`), contra ezquakesv e MVDSV, nos dois modos: o dm6 baixado sai idêntico ao do servidor e a sessão fica ativa.

## Download no Windows (M2)

`download.cpp` agora também compila com MinGW. Os dois sistemas compartilham a lógica de mensagens, blocos e validação. Só as operações de arquivo mudam: `createExclusive`, `unlinkTemp`, `renameTemp` e `dirOk`.

- **POSIX (sem mudança):** um descritor no diretório de destino. Todas as operações usam `*at()` com `O_NOFOLLOW`.
- **Windows:** cada nível, do basedir até `<gamedir>/maps`, é criado com `CreateDirectoryW` e verificado:
  - nível que não é diretório ou que é reparse point (symlink, junction) faz o download ser recusado;
  - cada nível fica com um handle aberto sem `FILE_SHARE_DELETE` até o fim do download, então nenhum nível pode ser renomeado ou trocado no meio.

  O temporário é criado com `CREATE_NEW` e `FILE_FLAG_OPEN_REPARSE_POINT`, sem compartilhamento. A publicação final usa `MoveFileExW(..., MOVEFILE_REPLACE_EXISTING)`, que equivale ao `renameat` do POSIX.
- **Vfs:** um diretório de jogo que ainda não existe passa a entrar como fonte de arquivos soltos. Antes ele era ignorado, e um mapa recém-baixado num basedir novo não era encontrado. As verificações `inside()` continuam valendo.

Teste no Windows nativo: `qwnext.exe --connect <ip do WSL>:27611 --validation --selftest 25`, com basedir só com pak0. O servidor é o ezquakesv/KTX no WSL, que começa em dm6 e troca para dm4 aos 14 s. Resultado: os dois mapas foram baixados e publicados, 8955 quadros, 0 mensagens de validação, PASS. No Linux, `dlcancel.sh` continua passando.

## Revisão de segurança do download no Windows (substitui a seção anterior)

Com a primeira versão por nome, um ator local conseguiria redirecionar a escrita (revisão do Codex). O código atual funciona assim:
- `openAt()` chama `NtCreateFile` relativo ao handle do diretório pai, sempre com `FILE_OPEN_REPARSE_POINT`;
- `plainDirectory()` confere o handle aberto (`FileAttributeTagInfo`): precisa ser diretório e não pode ser reparse point;
- o temporário é criado com `FILE_CREATE`, sem compartilhamento, com acesso `DELETE`;
- `renameTemp()` publica pelo handle do arquivo validado (`NtSetInformationFile`/`FileRenameInformation` com `RootDirectory` igual ao diretório fixado; `SetFileInformationByHandle` recusa `RootDirectory`, com o erro 87);
- `discard()` marca delete-on-close pelo handle.

O ntdll é ligado no WIN32. `mapDownloadName` recusa nomes de dispositivo e stems terminados em `.`. O gamedir não pode terminar em `.` nem em espaço.

Teste portátil: `tests/download_check.cpp` (`qwnext-dlcheck`).

**exFAT e FAT32:** não têm reparse point e recusam `FileAttributeTagInfo` (erro 87), então `plainDirectory` lê os atributos por `GetFileInformationByHandle`. Antes, todo download falhava com `cannot open a contained directory`. Nesses discos o `qwnext-dlcheck` acusa 4 falhas nos casos de junction, que ali não podem existir.

### Diretórios travados durante o download (segunda revisão do Codex)

- **Compartilhamento:** os handles de diretório não compartilham deleção, então nenhum nível pode ser renomeado ou substituído. Os níveis acima do destino compartilham só leitura, então ninguém consegue abri-los para escrita (o `FSCTL_SET_REPARSE_POINT` exige isso).
- **Destino:** o diretório de destino precisa aceitar escrita, porque o rename para dentro dele abre o diretório assim (sem isso, dá `STATUS_SHARING_VIOLATION`). Mesmo assim ele não pode virar reparse point no lugar: o nosso temporário fica dentro dele da criação até a publicação, e o NTFS recusa transformar em reparse point um diretório que não está vazio.
- **Testes:** `qwnext-dlcheck` confere isso no Windows:
  - um helper cria um junction num diretório vazio (controle positivo);
  - o mesmo helper falha no destino com o temporário dentro;
  - os pais ficam travados contra escrita e os níveis contra rename;
  - tudo é liberado quando o download termina.

### A janela antes do temporário existir (terceira revisão do Codex)

Entre a checagem do destino e a criação do temporário, o destino ainda está vazio e aceita escrita. Em teoria, dá para transformá-lo em junction nesse intervalo. Duas defesas cobrem isso:
1. O temporário é criado relativo ao handle já aberto do destino, e não pelo nome. Quando o diretório desse handle vira reparse point, o NTFS recusa a criação (resultado: `cannot create a temporary file`).
2. Logo depois de criar o temporário, o handle do destino é conferido de novo (`plainDirectory`). Se ele tiver virado link, o temporário é apagado pelo próprio handle e o download falha.

O `qwnext-dlcheck` reproduz o ataque nessa janela: abre o destino vazio, transforma-o em junction e manda o primeiro bloco. O download é recusado e nada é gravado do outro lado. No fim, o teste remove o próprio junction, para que a limpeza nunca o percorra.

## Caminhos UTF-8

O basedir chega como texto UTF-8 e vira `std::filesystem::path` por `utf8Path` (`demo/qwd.h`); fontes, pastas de jogo e paks ficam como `path`, sem passar por `string()` (que no Windows converteria para a página de código ANSI e perderia acentos). O download abre o basedir pelo mesmo caminho largo.

## Atalhos e maiúsculas

`id1`, `qw` e `qwnext` são do jogador: podem ser atalhos (links simbólicos) para outro lugar, e os `.pak` e `.pk3` dentro deles também. A pasta que o servidor escolhe continua presa ao basedir, e um arquivo solto nunca pode levar para fora da pasta de onde é lido. Um download não consegue criar atalho. `anyCase` acha `Id1/PAK0.PAK`, como vem na Steam e no CD, em sistemas que diferenciam maiúsculas. Isso vale para essas três pastas e para os `pakN.pak`; arquivos soltos precisam do nome exato. Coberto por `testLinkedFolders`.
