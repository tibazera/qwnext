# Módulos do cliente QWNext

Este é o mapa do código. Cada área do cliente tem um documento próprio com:
- propósito;
- arquivos;
- API pública;
- fluxo de dados;
- invariantes;
- tratamento de erro;
- formato de fio, com referência ao código do ezQuake/MVDSV;
- testes;
- limites conhecidos;
- como estender.

**Regra:** quem altera um módulo atualiza o documento dele no mesmo commit. Uma funcionalidade só está pronta quando o documento também está.

## Estado atual: piloto M1, espectador headless

```mermaid
flowchart LR
  APP[app/spectate.cpp<br/>sessão e CLI] --> NET[net/<br/>UDP + netchan]
  APP --> PROTO[proto/<br/>leitura de svc_*]
  APP --> FS[fs/<br/>VFS + checksum do mapa]
  APP --> DEMO[demo/<br/>gravador QWD + filtro]
  NET --> PROTO
  PROTO --> MSG[proto/msg.h<br/>MsgReader/MsgWriter]
  FS --> CK[proto/checksum<br/>MD4, CRC]
  APP --> CK
```

| Módulo | Documento | Arquivos | Responsabilidade |
|---|---|---|---|
| Protocolo | [proto.md](proto.md) | `src/proto/*` | Mensagens do servidor (`svc_*`), extensões, checksums, leitura e escrita de bytes |
| Rede | [net.md](net.md) | `src/net/*` | Socket UDP, netchan do QuakeWorld (sequências, reliable, qport) |
| Sistema de arquivos | [fs.md](fs.md) | `src/fs/*` | Leitura de arquivos soltos e `.pak`, checksum do mapa, contenção de caminhos, download de arquivos |
| Demo | [demo.md](demo.md) | `src/demo/*` | Gravação QWD compatível com o ezQuake, filtro de comandos perigosos |
| Aplicação | [app-spectate.md](app-spectate.md) | `src/app/spectate.cpp` | Handshake, signon, troca de mapa, laço principal, relatório |
| Testes | [testes.md](testes.md) | `tests/*`, `.github/workflows/ci.yml` | Unitários, fuzzing, testes ao vivo, CI |
| Cliente em Rust | [rust.md](rust.md) | `rust/*`, `.github/workflows/rust.yml` | Base da reescrita: workspace, convenções e CI |

## Fronteira do M1
- Não há renderização, som, entrada nem interface: o binário é um espectador de linha de comando.
- Toda a interface futura segue a decisão D13: tudo novo, sem o menu tradicional.
- O código de `proto/`, `net/`, `fs/` e `demo/` já é a base do cliente completo. `app/spectate.cpp` é o primeiro consumidor.

## Compilação
```sh
cmake -S . -B build -DCMAKE_BUILD_TYPE=RelWithDebInfo   # -DQWNEXT_SANITIZE=ON para ASan/UBSan
cmake --build build -j
./build/qwnext-tests
./build/qwnext-spectate 127.0.0.1:27500 --duration 60 --basedir ~/quake --record m1.qwd
```

| Alvo | O que é |
|---|---|
| `qwcore` | Biblioteca estática com os módulos `proto`, `net`, `fs` e `demo` |
| `qwnext-spectate` | O piloto |
| `qwnext-tests` | Testes unitários. Compila com `-UNDEBUG`, então os `assert`s valem em qualquer build |
| `fuzz-svc` | Alvo libFuzzer (`-DQWNEXT_FUZZ=ON`, precisa de clang) |

Servidores de teste rodam sempre em Linux (WSL), nunca no Windows.
