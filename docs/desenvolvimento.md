# Desenvolvimento

## Preparar, uma vez

1. Instale o Rust estável, o Node 26 e um Docker.
2. `npm ci --ignore-scripts`
3. Baixe o `livekit-server` 1.14.1 para Windows nos [lançamentos oficiais](https://github.com/livekit/livekit/releases/tag/v1.14.1) e coloque o executável em `prototypes/video-probe/.tools/livekit-server/`.

## Rodar

```sh
docker compose -f infra/compose.dev.yml up -d --wait
npm run dev
```

A página abre em `http://127.0.0.1:5173`. O banco é só de teste e perde tudo ao parar.

Para ter o que assistir enquanto o app não existe, use o transmissor de teste:

```sh
cd prototypes/video-probe
cargo run --release -- sala --padrao
```

Ele cria uma sala, mostra o link e transmite uma imagem com um bipe. Sem `--padrao`, transmite a sua tela.

`PORT_OFFSET=100` muda todas as portas, para rodar um segundo conjunto ao lado do primeiro.

## Testar

| Comando | O que confere | Precisa de |
| --- | --- | --- |
| `cargo test --workspace` | API e criptografia | Banco de teste |
| `npm run check` | Tipos e esta documentação | |
| `npm test` | Sessão, chaves, volume e textos | |
| `npm run build` e `npm run e2e` | Vídeo e som reais no Chrome | Windows, banco, LiveKit e o `video-probe` compilado com `--release` |

Por enquanto não há verificação automática no GitHub: rode a tabela, `cargo fmt --check` e `cargo clippy --workspace --all-targets -- -D warnings` antes de cada envio.

Se o `e2e` falhar por poucos quadros, a placa pode estar ocupada. `E2E_GPU=NVIDIA` escolhe outra para codificar. O motivo está em [captura](captura.md).

## Mudar a API

Edite `crates/api-types` ou as rotas e rode `npm run generate:api`. O arquivo gerado vai no mesmo commit.

## Mudar a criptografia

Mude juntos [a especificação](criptografia.md), `crates/e2ee` e `packages/e2ee`. Os vetores vêm de `shared/testdata/generate-envelopes.mjs`, que usa outra implementação de propósito.

## Convenções

- Comentários no código só quando necessários, e em inglês. Documentação e commits em português.
- Todo texto da interface fica em `packages/i18n`, nos dois idiomas.
- O visual segue o protótipo de design à risca. O que ele não prevê é decidido antes, não inventado.
