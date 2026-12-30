# Cliente em Rust (`rust/`)

A reescrita segue as etapas de [`docs/plano-rust.md`](../plano-rust.md), no branch `rust`. O cliente em C++ continua sendo o que se joga e a referência de comportamento até a etapa 23. Hoje existe só a base: o programa em Rust diz a versão e mais nada.

## Arquivos

| Caminho | O que é |
|---|---|
| `rust/Cargo.toml` | Workspace: versão, edição, lints e perfis, herdados por todos os crates |
| `rust/rust-toolchain.toml` | Versão exata do compilador; o `rustup` a instala sozinho |
| `rust/clippy.toml` | Exceções do clippy dentro de testes |
| `rust/Cargo.lock` | Versões exatas das dependências, no repositório |
| `rust/crates/qwcore` | Biblioteca sem janela nem Vulkan, como o `qwcore` do C++ |
| `rust/crates/qwnext` | O programa |
| `.github/workflows/rust.yml` | CI de Windows e Linux |

## Compilar e testar

Requer o [`rustup`](https://rustup.rs) e, no Windows, as ferramentas de C++ do Visual Studio (alvo MSVC, o mesmo da CI). Rode dentro de `rust/`:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --release --locked
./target/release/qwnext --version
```

A CI roda estes comandos nos dois sistemas quando muda algo em `rust/`, no `CMakeLists.txt` ou no próprio workflow. A CI do C/C++ (`ci.yml`) não mudou.

## Convenções

**Módulos**
- Cada pasta de `src/` vira um módulo de `qwcore` com o mesmo nome (`src/proto/` → `qwcore::proto`), criado pela etapa que o porta.
- Um crate novo só quando traz dependência que os outros não devem ter (Vulkan, janela, áudio).
- O que é público é o contrato da etapa; o resto fica `pub(crate)` ou privado.

**Erros**
- Dado de rede ou de arquivo nunca encerra o programa: a função devolve `Result`. O clippy recusa `unwrap`, `expect` e `panic!` fora de testes. Índice fora do limite ele não acusa: em leitura de dados externos, use `get`.
- Cada módulo tem o seu `enum` de erro, com `Display` e `std::error::Error`, e diz o que estava errado (o que se esperava, o que veio). Sem um tipo de erro global.
- Conta com número vindo de fora usa `checked_*`, `saturating_*` ou `wrapping_*`, conforme o que o C++ faz. O build de release também para em estouro (`overflow-checks`), para a diferença aparecer; a etapa 23 mede o custo e decide se fica.

**`unsafe`**
- Proibido no workspace. O módulo que precisar (Vulkan, sistema) usa `#[allow(unsafe_code)]` nele mesmo, e cada bloco leva um comentário `// SAFETY:` com o que precisa ser verdade.

**Dependências**
- Nenhuma por enquanto. Cada nova entra com a justificativa no PR e a versão em `[workspace.dependencies]`.

**Versão**
- É a do `project()` no `CMakeLists.txt`. Um teste compara as duas: quem muda uma muda a outra e roda `cargo generate-lockfile`.

## Testes

O inventário de paridade, dependências e corpus está em [rust-inventario.md](../rust-inventario.md). Execute `python tools/compat/check.py` na raiz para comparar a referência C++ com os cinco cenários sintéticos. O CI C++ executa essa comparação; um adapter Rust futuro pode ser passado com `--candidate`.

| Teste | Cobre |
|---|---|
| `qwcore`: `version_is_the_one_of_the_cpp_client` | Versão igual à do `CMakeLists.txt` |
| `qwnext`: `tests/cli.rs` | `--version`; qualquer outro argumento sai com código 2 e nada na saída padrão |

## Limites

### Etapa 03: primitivas binárias

Avanço em andamento: listas de modelos/sons, downloads clássico/chunked, baseline/delta clássico, histórico de frames, playerinfo live/MVD, sons e temporárias, replacement deltas e conversão de RD para jogadores. `incoming_sequence`, `outgoing_sequence` e `frames[slot].delta_sequence` são preenchidos pela sessão; downloads saem como eventos com bytes próprios, sem gravar arquivos. O decoder de efeitos emite dados para consumidores futuros, sem depender de áudio/Vulkan. As extensões continuam desabilitadas por padrão até a etapa fechar. Integração completa de CSQC, mensagens auxiliares e paridade diferencial de todo o parser ainda estão pendentes; a lista abaixo descreve o incremento inicial, não o limite atual de opcodes.

O incremento seguinte adiciona `proto::protocol` (identificadores, masks e `Usercmd`) e `proto::svc::{Parser, ServerData, Event, ProtocolError}`. São tratados `serverdata` live/MVD, negociação, nop, disconnect, time, print, stufftext como evento (nunca executado), lightstyle, frags, ping, perda, stats, pausa e centerprint. Extensões oferecidas são zero por padrão; masks declaradas não significam suporte completo. Falhas preservam mensagens anteriores já aplicadas; mensagens desconhecidas falham explicitamente.

Ainda faltam deltas de entidades, playerinfo, listas, downloads, sons, efeitos, CSQC e demais mensagens do parser C++. O parser incremental ainda não é utilizável para uma partida. `ServerData` é publicado somente após leitura completa; essa atomicidade é uma diferença deliberada de falha em relação à mutação parcial do C++.

Comparação real de primitivas C++ × Rust:

```sh
cd rust
cargo build -p qwcore --example wire --locked
cd ..
python tools/compat/check.py --scenario wire --candidate rust/target/debug/examples/wire.exe
```

No Linux use `wire` sem `.exe`. O CI Rust executa esta comparação no Linux. Localmente Windows/MSVC: onze testes passaram, Clippy sem avisos e ambos os adapters produziram os mesmos resultados do golden (inteiros, float, bytes não UTF-8, descarte de 0xff, cursor e erro de fim). Isso não demonstra paridade das mensagens de servidor completas.

`qwcore::proto::{Reader, Writer, ReadError}` implementa a base de `src/proto/msg.h`: inteiros little-endian, floats com bits preservados, strings terminadas em NUL (descartando 0xff), coordenadas e ângulos assinados. `Reader` empresta o buffer e valida os limites antes de avançar em leituras fixas; strings sem terminador consomem o restante e retornam erro, como a referência C++. Strings são bytes, não UTF-8. O formato normal/estendido é explícito em `coord`/`angle`; o futuro parser fará a negociação.

Validação local Windows/MSVC: fmt, Clippy sem avisos e sete testes passaram, incluindo quatro novos testes de wire/bounds/string/float. O parser `SvcParser`, constantes/extensões e comparação diferencial de mensagens ainda não foram portados: a etapa 03 permanece em andamento. Não usar estas primitivas como evidência de paridade do protocolo completo.

- A CI usa Windows com MSVC. O cliente em C++ é compilado com MinGW; o alvo GNU do Rust não é testado.
- Não há pacote nem instalador do programa em Rust (etapa 22).
