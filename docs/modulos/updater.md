# Atualização do cliente (`updater`)

O cliente procura uma versão nova quando abre. Se houver, baixa e confere ao lado do menu, e troca os arquivos quando o jogador clica em "Restart now" ou fecha o cliente. Código em `src/client/updater.{h,cpp}`; a ligação com o menu e o console está em `client.cpp` (`followUpdate`).

## Para o jogador

- **Menu:** Settings, Interface, "New versions of QWNext": `Install by itself` (padrão, `cl_update 1`), `Ask me` (`2`, só avisa) ou `Off` (`0`, nem procura). A linha abaixo procura na hora, igual ao comando `update`.
- **A caixa:** aparece por cima do menu, igual em todos os temas (`ui/rml/update.rml`), com o que mudou, a barra do download e os botões. Baixando: "Hide". Pronta: "Restart now", que troca e reabre, ou "Later", que deixa para quando o cliente for fechado; a próxima abertura já é a nova. Com `cl_update 2`: "Update now" ou "Later" antes de baixar. Se um pedido do jogador falhar, ela mostra o motivo e "Try again". `update later` é o comando de "Later".
- **A versão:** no canto de baixo à direita de todas as páginas do menu.
- **Na Home:** a última linha da coluna da direita mostra a versão, com "Look for updates", "Up to date", "Downloading..." ou, em laranja, "Update now" e "Restart now"; um clique é o comando `update`. Depois de atualizar, o menu diz "Updated to QWNext X". Um cliente que fica aberto procura de novo a cada meia hora; se há jogo aberto, o aviso sai no canto da tela e a troca espera o fim.
- **Nunca durante um jogo:** o download só começa e a troca só acontece sem servidor nem demo abertos. Se a partida começar durante o download, a troca espera ela acabar.
- **O que muda:** `qwnext.exe`, `qwnext/ui`, `qwnext/server` e os textos de ajuda. `qwnext/configs`, mapas, texturas, demos e o resto da pasta do Quake ficam como estão.
- **Sem internet ou sem versão nova:** nada aparece; só o comando `update` mostra o motivo.

## Arte e reparo

- **A atualização não traz arte.** As texturas e modelos vêm em pacotes separados (`kArtPacks` em `src/fs/vfs.h`), presos por tamanho e SHA-256. Quando uma versão passa a conhecer mais um pacote, quem atualiza fica com parte da arte: a caixa diz isso (`part`), mostra quantos GB faltam e baixa só o que falta. O que já está instalado continua valendo.
- **Queda de conexão:** o download continua de onde parou enquanto ainda vier algo; desiste depois de três tentativas seguidas sem receber nada.
- **`repair`** (Settings, Interface, "Something is missing? Check the files"): lê de novo cada pacote instalado, apaga e baixa o que estiver danificado ou faltando, e depois repõe os arquivos da versão (`update again`: programa, `qwnext/ui`, `qwnext/server`). Configs, demos e mapas ficam como estão. Quem não tem nenhum pacote só tem os arquivos da versão repostos. Se a versão publicada for mais velha que a do cliente, o programa não é trocado.
- **Mapas da arte no servidor local:** o comando `map` os copia para o servidor com qualquer conjunto de pacotes instalado. Antes exigia todos, e o mapa "sumia" depois da atualização.

## Como funciona

1. `curl.exe` do Windows (10 em diante) busca `update.txt` (no Linux, `curl` e `update-linux.txt`) da última release do GitHub: `version`, `file`, `size` (para a barra), `sha256` e `notes`, um por linha. O programa é chamado pelo caminho completo do System32, e só por HTTPS.
2. Se a versão for maior que a nossa (`project(... VERSION)` no `CMakeLists.txt`), baixa o pacote para `qwnext/update` e compara o SHA-256. Se não bater, para ali e nada é trocado.
3. O `tar.exe` do Windows abre o pacote. `installFiles` renomeia cada arquivo antigo para `.old`, o que funciona até com o programa aberto, e copia o novo. Se um falhar, todos voltam como estavam.
4. Com "Restart now", o cliente fecha e abre o novo com os mesmos argumentos, mais `--updated VERSÃO`, que mostra o aviso e pula a procura dessa vez. Os `.old` são apagados nessa abertura.

Tudo roda fora do quadro. Fechar o cliente no meio encerra o download.

- **Só em pacote instalado:** vale quando existe `qwnext/ui` ao lado do `.exe`. A compilação do repositório nunca se troca sozinha.
- **Segurança:** o SHA-256 vem da mesma release, então protege de download cortado ou corrompido, não de uma conta do GitHub invadida. ponytail: assinar o `update.txt` com uma chave nossa se o público crescer.
- **Linux:** igual, com `update-linux.txt` e `qwnext-linux64.tar.gz`, usando o `curl` e o `tar` do sistema. "Restart now" troca o programa por `execv`, no mesmo processo: o Steam continua vendo o jogo aberto. Só x86_64. Se a pasta não puder ser escrita, nada muda e a caixa mostra o motivo. A 0.1.2 de Linux ainda não tinha isso.

## Para publicar uma versão

1. Subir a versão em `project(qwnext VERSION x.y.z)` e compilar `build/win`.
2. Escrever a parte `## x.y.z` no topo do `CHANGELOG.md`: é o texto da página da release.
2. `sh tools/release.sh "uma linha sobre ela"` monta `dist/release` com o pacote e o `update.txt`, baixa do CI o pacote de Linux do mesmo commit (já enviado) e faz o `update-linux.txt`, e para se um dos programas não for dessa versão.
3. Com `--publish` no fim, cria a release `vX.Y.Z` no GitHub. A partir daí todos os clientes atualizam.

Teste: `testUpdater` cobre versões, hash, `update.txt` inválido, pacote trocado e volta atrás. Na prática, `python -m http.server --bind 127.0.0.1 --directory dist/release 8123` e `--update-from http://127.0.0.1:8123/` usam uma pasta no lugar do GitHub (o cliente só aceita http e https).
