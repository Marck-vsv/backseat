# Backseat

Transmita a tela e o som para um grupo de amigos, cifrados de ponta a ponta. A voz continua no Discord.

> Em construção. A página para assistir e o servidor de salas funcionam em desenvolvimento. O app para Windows ainda não existe, e nada foi publicado.

## Rodar no seu PC

Precisa de Windows 11, Rust, Node 26, Docker e do LiveKit. A preparação, feita uma vez, está em [desenvolvimento](docs/desenvolvimento.md).

```sh
npm run dev
```

## Documentação

| Quero | Leia |
| --- | --- |
| Entender as partes e como elas conversam | [Arquitetura](docs/arquitetura.md) |
| Preparar o PC, rodar e testar | [Desenvolvimento](docs/desenvolvimento.md) |
| Auditar as chaves e os envelopes | [Criptografia](docs/criptografia.md) |
| Operar a API e saber o que um reinício perde | [Servidor](docs/servidor.md) |
| Mexer na captura de tela e de som no Windows | [Captura](docs/captura.md) |
| Ver as rotas e mensagens da API | [OpenAPI](packages/api-types/openapi.json), gerado do código |

## Licença

[MIT](LICENSE).
