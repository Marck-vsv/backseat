# Arquitetura

Quem transmite envia uma única cópia cifrada ao LiveKit, que a redistribui sem conseguir abrir. A API cuida de quem está na sala e repassa as chaves, também cifradas.

```mermaid
flowchart LR
  T[Quem transmite] -- vídeo e som cifrados --> L[LiveKit]
  L -- só o que a pessoa escolheu --> A[Quem assiste]
  T -- envelopes --> S[API]
  S -- envelopes --> A
  S --- B[(PostgreSQL)]
```

## Da entrada à imagem

```mermaid
sequenceDiagram
  participant T as Quem transmite
  participant S as API
  participant A as Quem assiste
  participant L as LiveKit
  T->>S: POST /rooms, com a chave pública
  S-->>T: código da sala e sessão
  T->>S: WebSocket /session
  T->>L: publica a mídia cifrada
  A->>S: POST /rooms/join, com código e chave pública
  A->>S: WebSocket /session
  S-->>A: pessoas, envelopes e tokens do LiveKit
  S-->>T: person_joined
  T->>S: envelope só para essa pessoa
  S-->>A: envelope
  A->>L: assina a faixa escolhida
  L-->>A: mídia cifrada, aberta no aparelho
```

Quando alguém sai, quem transmite cria outra chave de mídia e a envia só a quem ficou. Os detalhes estão em [criptografia](criptografia.md).

## Partes

| Pasta | O que faz | Estado |
| --- | --- | --- |
| `apps/web` | Página para entrar pelo link e assistir | Funciona |
| `packages/ui` | Telas em React, que o app também vai usar | Funciona |
| `packages/room` | Entrada, reconexão, chaves e LiveKit, sem interface | Funciona |
| `packages/e2ee` | Abre envelopes no navegador | Funciona |
| `packages/i18n` | Textos em pt-BR e inglês | Funciona |
| `packages/api-types` | Tipos gerados do OpenAPI | Gerado, não editar |
| `services/api` | Salas, presença, envelopes e tokens | Funciona |
| `crates/capture` | Captura o som por programa e a tela, e codifica na GPU | Funciona |
| `crates/e2ee` | Fecha e abre envelopes no Rust | Funciona |
| `crates/api-types` | Contrato da API, fonte dos tipos | Funciona |
| `shared/testdata` | Vetores que conferem Rust e web | |
| `prototypes` | Medem `crates/capture` com tons e imagens de teste, fora do workspace | Ferramentas de teste |

Ainda não existem: o app para Windows, o deploy e o painel.

## Regras que atravessam o código

- **O contrato nasce no Rust.** `crates/api-types` gera o OpenAPI, que gera os tipos da web. Ninguém escreve esses tipos à mão.
- **Erro é código, não texto.** A API devolve `room_full`, e a interface traduz.
- **Só o que a pessoa assiste gasta banda.** A primeira transmissão abre sozinha, e as outras esperam a escolha. Parar de assistir encerra o recebimento.
- **Uma pessoa, duas conexões no LiveKit.** Quem publica usa a identidade `<person_id>`, e quem assiste, `<person_id>:watch`. Cada token só permite a sua parte.
- **O nome da faixa descreve a tela.** `screen:1:60` aparece como "Tela 1" a 60 fps. O servidor vê esse nome, então ele nunca leva título de janela.
- **O link contém o código da sala.** Endereços de página não podem ir para logs.
