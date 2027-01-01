# O serviço do QWNext na Cloudflare

Recebe o hardware e o fps de quem aceitou enviar, e mostra o resumo ao dono do projeto. Um arquivo (`worker.js`), um banco D1 (`schema.sql`), plano grátis.

- `POST /v1/report`: um trecho de jogo de pelo menos 30 s. Só entram os campos conhecidos, com limite de tamanho. 40 por dia para cada identificador.
- `POST /v1/forget`: apaga tudo de um identificador.
- `GET /results`: o resumo dos últimos 90 dias, com senha (qualquer nome de usuário, senha em `RESULTS_KEY`).

O identificador é sorteado no PC de quem joga e não diz nada sobre a pessoa. O endereço de rede serve só para o limite de 20 pedidos por minuto e não é guardado. Nome, servidor e cfg não são enviados.

O cliente só oferece o envio quando `QWNEXT_CLOUD`, no `CMakeLists.txt`, tem o endereço do serviço. Hoje está vazio: nada aparece e nada é enviado.

## Testar neste computador

```sh
echo 'RESULTS_KEY=local-test' > .dev.vars
npx wrangler d1 execute qwnext --local --file schema.sql
npx wrangler dev --local --ip 127.0.0.1 --port 28890
node test.mjs http://127.0.0.1:28890 local-test
```

O cliente usa esse serviço em `--selftest` com `QWNEXT_CLOUD_TEST=http://127.0.0.1:28890`. A resposta do teste fica ao lado da cfg do teste (`.share`), nunca na do jogador.

## Publicar

`npx wrangler d1 create qwnext` (pôr o `database_id` em `wrangler.jsonc`), `npx wrangler d1 execute qwnext --remote --file schema.sql`, `npx wrangler secret put RESULTS_KEY`, `npx wrangler deploy`. A senha nunca vai para o repositório.
