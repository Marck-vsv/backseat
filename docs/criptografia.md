# Criptografia

Este documento é a especificação do protocolo. O código está em `crates/e2ee` (Rust) e `packages/e2ee` (web), e `shared/testdata/envelopes.json` confere os dois.

## As três chaves

| Chave | O que é | Quem cria | Quanto dura | O servidor vê |
| --- | --- | --- | --- | --- |
| **Chave do dispositivo** (`Device`, campo `public_key`) | Par P-256 que **recebe** envelopes | Cada pessoa, antes de entrar na sala | Uma entrada na sala | Só a parte pública |
| **Chave de envio** (`Sender`, campo `sender_key`) | Par P-256 que **fecha** envelopes | Quem transmite | Uma transmissão | Só a parte pública |
| **Chave de mídia** (`MediaKey`) | 32 bytes aleatórios que cifram tela e som, em AES-GCM | Quem transmite | Até alguém sair da sala | Nunca |

Nenhuma delas é uma identidade permanente. São todas temporárias, e nenhuma prova quem é a pessoa por trás do nome.

A chave do dispositivo e a de envio são diferentes de propósito. No app para Windows, a janela vai assistir e o Rust transmitir, e as chaves privadas não passam de um para o outro. Por isso o servidor **não** compara `sender_key` com o `public_key` registrado: os dois nunca são iguais.

## O envelope

São 65 bytes: versão (1), geração (4, big-endian), nonce (12) e a chave de mídia cifrada (32, mais 16 da etiqueta).

1. ECDH P-256 entre a chave de envio e a chave do dispositivo de quem recebe.
2. HKDF-SHA-256, com `salt` = chave pública de envio ‖ chave pública do dispositivo, e `info` = contexto.
3. AES-256-GCM com um nonce novo a cada envelope, e o contexto como dado autenticado.

O contexto é: versão, sala, remetente, destinatário e geração, cada campo precedido do seu tamanho em 4 bytes.

As chaves públicas têm 65 bytes, sem compressão. Outros formatos são recusados.

## Quem garante o quê

| Afirmação | Quem garante |
| --- | --- |
| O envelope veio da pessoa X | **O servidor.** Ele preenche o remetente (`from`) pela sessão, e o cliente não escolhe esse campo |
| A chave de dispositivo é da pessoa X | **O servidor.** Quem transmite usa a que ele informou |
| O envelope foi feito para esta sala, este destinatário e esta geração | A criptografia, pelo contexto |
| O envelope foi fechado com o `sender_key` que veio junto | A criptografia, pelo ECDH e pelo `salt` |
| A chave de mídia só foi vista por quem recebeu um envelope | A criptografia, se o servidor informou as chaves certas |

Com o servidor honesto, uma pessoa da sala não consegue se passar por outra. Se ela fechar um envelope em nome de outra, o servidor o entrega com o remetente verdadeiro, e o contexto não confere.

Um **servidor adulterado** pode trocar chaves públicas e ler a mídia sem ninguém notar. Isso é um limite aceito, e a interface avisa. Fechar esse buraco exige um segredo que não passe pelo servidor, ou que as pessoas comparem um código por voz.

## Regras

- **Troca da chave de envio.** Uma pessoa pode usar várias na mesma sala, uma por transmissão. O servidor guarda só o último envelope de cada remetente para cada destinatário.
- **Geração.** Começa em 1 em cada chave de envio e sobe quando alguém sai. Quem recebe recusa geração menor ou igual à última aceita **daquela chave de envio**.
- **Consequência.** Um envelope de uma transmissão antiga que nunca foi entregue ainda seria aceito depois. Só um servidor adulterado conseguiria fazer isso.
- **Envelope inválido.** É ignorado, e a sala segue. Quem o enviou aparece como "esperando a chave" até mandar um válido. Encerrar a conexão deixaria qualquer pessoa da sala derrubar as outras, e não protegeria contra um servidor adulterado, que troca chaves sem gerar erro.
- **Saída.** Quem transmite cria outra chave de mídia e a envia só a quem ficou. Quem saiu não abre o que vem depois.
- **Sem criptografia, sem mídia.** Faixas abertas nunca são tocadas nem publicadas.

## Limites

- Quem está na sala recebe as chaves e pode gravar.
- O servidor sabe quem está em qual sala, e quando.
- O nome é escolhido por quem entra. Qualquer pessoa com o link pode usar o nome de outra.
- Um aparelho invadido não está protegido.
