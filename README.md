# Backseat

Transmita a tela e o som para um grupo de amigos, cifrados de ponta a ponta. A voz continua no Discord.

> Em construção. O app para Windows, a página para assistir e o servidor de salas funcionam em desenvolvimento. O servidor está no ar, e o instalador para Windows fica nos [lançamentos](https://github.com/Marck-vsv/backseat/releases/latest).

- [Rodar no seu PC](#rodar-no-seu-pc)
- [Arquitetura](#arquitetura): as partes e como elas conversam
- [Criptografia](#criptografia): as chaves, os envelopes e o que o servidor consegue ver
- [Servidor](#servidor): publicar, copiar os dados, o que um reinício perde, custo e métricas
- [Versões do app](#versões-do-app): publicar uma, interromper uma ruim e a chave que assina
- [Captura no Windows](#captura-no-windows): o que foi medido em tela e som
- [Desenvolvimento](#desenvolvimento): testar, mudar a API e convenções
- [Rotas e mensagens da API](packages/api-types/openapi.json), geradas do código

## Rodar no seu PC

Precisa de Windows 11, Rust estável, Node 26 e um Docker.

Uma vez:

1. `npm ci --ignore-scripts`
2. Baixe o `livekit-server` 1.14.1 para Windows nos [lançamentos oficiais](https://github.com/livekit/livekit/releases/tag/v1.14.1) e coloque o executável em `prototypes/video-probe/.tools/livekit-server/`.

Sempre:

```sh
docker compose -f infra/compose.dev.yml up -d --wait
npm run dev
```

A página das salas abre em `http://127.0.0.1:5173`, e a landing em `http://127.0.0.1:5174`. O banco é só de teste e perde tudo ao parar.

Com isso no ar, abra o app em outro terminal:

```sh
npm run app
```

A primeira compilação demora. O app cria a sala, transmite a tela com o som e assiste aos outros. `Ctrl+Shift+P` pausa e volta, mesmo com o jogo na frente.

Para ter o que assistir sem o app, use o transmissor de teste:

```sh
cd prototypes/video-probe
cargo run --release -- sala --padrao
```

Ele cria uma sala, mostra o link e transmite uma imagem com um bipe. Sem `--padrao`, transmite a sua tela.

`PORT_OFFSET=100` muda todas as portas, para rodar um segundo conjunto ao lado do primeiro.

## Arquitetura

Quem transmite envia uma única cópia cifrada ao LiveKit, que a redistribui sem conseguir abrir. A API cuida de quem está na sala e repassa as chaves, também cifradas.

```mermaid
flowchart LR
  T[Quem transmite] -- vídeo e som cifrados --> L[LiveKit]
  L -- só o que a pessoa escolheu --> A[Quem assiste]
  T -- envelopes --> S[API]
  S -- envelopes --> A
  S --- B[(PostgreSQL)]
```

### Da entrada à imagem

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

Quando alguém sai, quem transmite cria outra chave de mídia e a envia só a quem ficou. Os detalhes estão em [criptografia](#criptografia).

### Partes

| Pasta | O que faz | Estado |
| --- | --- | --- |
| `apps/desktop` | App para Windows, em Tauri: cria a sala, transmite e assiste | Funciona |
| `apps/landing` | A página inicial: apresenta o app, baixa o instalador e leva até a sala | Funciona |
| `apps/web` | Página para entrar pelo link e assistir | Funciona |
| `packages/ui` | Telas em React, usadas pelas páginas e pelo app | Funciona |
| `packages/room` | Entrada, reconexão, chaves e LiveKit, sem interface | Funciona |
| `packages/e2ee` | Abre envelopes no navegador | Funciona |
| `packages/i18n` | Textos em pt-BR e inglês | Funciona |
| `packages/api-types` | Tipos gerados do OpenAPI | Gerado, não editar |
| `services/api` | Salas, presença, envelopes e tokens | Funciona |
| `crates/capture` | Captura o som por programa e a tela, e codifica na GPU | Funciona |
| `crates/e2ee` | Fecha e abre envelopes no Rust | Funciona |
| `crates/api-types` | Contrato da API, fonte dos tipos | Funciona |
| `infra` | O servidor em contêineres: proxy, API, LiveKit, banco e backup | Funciona |
| `shared/testdata` | Vetores que conferem Rust e web | |
| `prototypes` | Medem `crates/capture` com tons e imagens de teste, fora do workspace | Ferramentas de teste |

O painel que mostra as [métricas](#métricas) fica em outro repositório.

### Regras que atravessam o código

- **O contrato nasce no Rust.** `crates/api-types` gera o OpenAPI, que gera os tipos da web. Ninguém escreve esses tipos à mão.
- **Erro é código, não texto.** A API devolve `room_full`, e a interface traduz.
- **Só o que a pessoa assiste gasta banda.** A primeira transmissão abre sozinha, e as outras esperam a escolha. Parar de assistir encerra o recebimento.
- **Uma pessoa, duas conexões no LiveKit.** Quem publica usa a identidade `<person_id>`, e quem assiste, `<person_id>:watch`. Cada token só permite a sua parte.
- **O nome da faixa descreve a tela.** `screen:1:60` aparece como "Tela 1" a 60 fps. O servidor vê esse nome, então ele nunca leva título de janela.
- **O link contém o código da sala.** Endereços de página não podem ir para logs.

## Criptografia

Esta seção é a especificação do protocolo. O código está em `crates/e2ee` (Rust) e `packages/e2ee` (web), e `shared/testdata/envelopes.json` confere os dois.

### As três chaves

| Chave | O que é | Quem cria | Quanto dura | O servidor vê |
| --- | --- | --- | --- | --- |
| **Chave do dispositivo** (`Device`, campo `public_key`) | Par P-256 que **recebe** envelopes | Cada pessoa, antes de entrar na sala | Uma entrada na sala | Só a parte pública |
| **Chave de envio** (`Sender`, campo `sender_key`) | Par P-256 que **fecha** envelopes | Quem transmite | Uma transmissão | Só a parte pública |
| **Chave de mídia** (`MediaKey`) | 32 bytes aleatórios que cifram tela e som, em AES-GCM | Quem transmite | Até alguém sair da sala | Nunca |

Nenhuma delas é uma identidade permanente. São todas temporárias, e nenhuma prova quem é a pessoa por trás do nome.

A chave do dispositivo e a de envio são diferentes de propósito. No app para Windows, a janela assiste e o Rust transmite, e as chaves privadas não passam de um para o outro. Por isso o servidor **não** compara `sender_key` com o `public_key` registrado: os dois nunca são iguais.

### O envelope

São 65 bytes: versão (1), geração (4, big-endian), nonce (12) e a chave de mídia cifrada (32, mais 16 da etiqueta).

1. ECDH P-256 entre a chave de envio e a chave do dispositivo de quem recebe.
2. HKDF-SHA-256, com `salt` = chave pública de envio ‖ chave pública do dispositivo, e `info` = contexto.
3. AES-256-GCM com um nonce novo a cada envelope, e o contexto como dado autenticado.

O contexto é: versão, sala, remetente, destinatário e geração, cada campo precedido do seu tamanho em 4 bytes.

As chaves públicas têm 65 bytes, sem compressão. Outros formatos são recusados.

### Quem garante o quê

| Afirmação | Quem garante |
| --- | --- |
| O envelope veio da pessoa X | **O servidor.** Ele preenche o remetente (`from`) pela sessão, e o cliente não escolhe esse campo |
| A chave de dispositivo é da pessoa X | **O servidor.** Quem transmite usa a que ele informou |
| O envelope foi feito para esta sala, este destinatário e esta geração | A criptografia, pelo contexto |
| O envelope foi fechado com o `sender_key` que veio junto | A criptografia, pelo ECDH e pelo `salt` |
| A chave de mídia só foi vista por quem recebeu um envelope | A criptografia, se o servidor informou as chaves certas |

Com o servidor honesto, uma pessoa da sala não consegue se passar por outra. Se ela fechar um envelope em nome de outra, o servidor o entrega com o remetente verdadeiro, e o contexto não confere.

Um **servidor adulterado** pode trocar chaves públicas e ler a mídia sem ninguém notar. Isso é um limite aceito, e a interface avisa. Fechar esse buraco exige um segredo que não passe pelo servidor, ou que as pessoas comparem um código por voz.

### Regras das chaves

- **Troca da chave de envio.** Uma pessoa pode usar várias na mesma sala, uma por transmissão. O servidor guarda só o último envelope de cada remetente para cada destinatário.
- **Geração.** Começa em 1 em cada chave de envio e sobe quando alguém sai. Quem recebe recusa geração menor ou igual à última aceita **daquela chave de envio**.
- **Consequência.** Um envelope de uma transmissão antiga que nunca foi entregue ainda seria aceito depois. Só um servidor adulterado conseguiria fazer isso.
- **Envelope inválido.** É ignorado, e a sala segue. A tela de quem o enviou fica em "Abrindo" até mandar um válido. Encerrar a conexão deixaria qualquer pessoa da sala derrubar as outras, e não protegeria contra um servidor adulterado, que troca chaves sem gerar erro.
- **Saída.** Quem transmite cria outra chave de mídia e a envia só a quem ficou. Quem saiu não abre o que vem depois.
- **Sem criptografia, sem mídia.** Faixas abertas nunca são tocadas nem publicadas.

### O que ela não resolve

- Quem está na sala recebe as chaves e pode gravar.
- O servidor sabe quem está em qual sala, e quando. Sabe também se a fonte é uma tela ou uma janela, e o nome do programa dela.
- O nome é escolhido por quem entra. Qualquer pessoa com o link pode usar o nome de outra.
- Um aparelho invadido não está protegido.

## Servidor

Tudo roda em uma máquina só, descrito em `infra/compose.yml`:

| Contêiner | O que faz | Aberto para a internet |
| --- | --- | --- |
| `web` | Caddy: HTTPS, a landing na raiz e em `/download`, as salas nos outros endereços, e o repasse para a API e o LiveKit | 80 e 443 TCP |
| `livekit` | Mídia e TURN | 7881 TCP, 7882 UDP e 443 UDP |
| `api` | Salas, presença e envelopes | |
| `postgres` | Banco | |
| `backup` | Uma cópia do banco por dia, guardada por uma semana | |

- **O TURN atende redes que bloqueiam quase tudo.** Ele usa a porta 443, em UDP e em TLS. A de TLS é a mesma da página, e o Caddy separa as duas pelo nome `turn.`.
- **O Caddy é o único proxy.** A API confia no endereço que ele informa para limitar tentativas. Outro proxy na frente, como o da Cloudflare, faria todos parecerem a mesma pessoa.
- **Não há registro de acessos.** Os erros saem sem o endereço da página, que contém o código da sala, e sem os tokens. O LiveKit registra o IP de quem conecta.
- **A administração do LiveKit não é exposta.** O proxy só repassa `/rtc`.

### Publicar

Precisa de uma máquina Linux com Docker e IPv4 público, ARM64 ou AMD64, e de um domínio.

Uma vez:

1. Na máquina, crie a rede por onde as métricas saem: `docker network create monitoring`. Sem ela, os contêineres não sobem.
2. No DNS, aponte o domínio e o `turn.` dele para a máquina, só com registros A. Com IPv6, o Docker pode esconder o endereço de quem conecta, e o limite de tentativas passaria a valer para todos juntos.
3. No firewall do provedor, abra as portas da tabela acima. O SSH deve aceitar só chave.
4. No PC, copie `infra/.env.example` para `.env`, na mesma pasta, e preencha. Guarde uma cópia: ele fica fora do git.
5. No PC, crie o atalho para o Docker da máquina: `docker context create backseat --docker host=ssh://USUARIO@IP`.

Sempre:

```sh
docker --context backseat compose -f infra/compose.yml up -d --build --wait
```

O código vai do PC para a máquina e compila lá. A versão antiga continua no ar enquanto isso, e depois só troca o que mudou. Trocar a API ou o `web` derruba as conexões por alguns segundos. O [`release:fast`](#publicar-uma-versão) também faz isso. Para voltar atrás, abra o commit anterior e repita o comando.

O app precisa ser compilado com o endereço: `VITE_SERVER=https://DOMINIO`.

### Copiar e restaurar o banco

As cópias diárias ficam na própria máquina. Para trazê-las ao PC:

```sh
docker --context backseat compose -f infra/compose.yml cp backup:/backups ./backups
```

Para restaurar uma:

```sh
docker --context backseat compose -f infra/compose.yml exec backup pg_restore --clean --if-exists -d backseat /backups/ARQUIVO.dump
docker --context backseat compose -f infra/compose.yml restart api
```

### Premissa: existe um só processo da API

As pessoas, as sessões e os envelopes ficam na memória (`services/api/src/rooms.rs`). Rodar duas cópias da API ao mesmo tempo **não funciona**: pessoas da mesma sala cairiam em cópias diferentes e não se veriam. O Compose para a antiga antes de ligar a nova.

O banco guarda o identificador, o código e as datas de cada sala, e as [versões do app](#versões-do-app).

### O que um reinício faz

| | |
| --- | --- |
| Continua | As salas e seus códigos. O LiveKit não cai junto, mas cada pessoa refaz a conexão de mídia ao entrar de novo |
| Perde | Sessões, lista de pessoas, envelopes e contadores de tentativas |

Cada cliente recebe `session_invalid`, entra de novo com o código e ganha outro `person_id`. Isso não preserva a sessão: para os outros, é uma pessoa nova, e quem transmite precisa publicar de novo.

### Um mutex para todas as salas

Todo o estado fica em um `Mutex`. Nada espera por rede ou banco enquanto o segura.

Medido em 30/12/2026 neste PC, sem otimização de compilação, com 100 salas cheias (1.100 pessoas):

| Operação | Mediana | p99 |
| --- | --- | --- |
| Repassar um envelope | 1,3 µs | 6,1 µs |
| Conectar, incluindo assinar os tokens | 64 µs | 307 µs |
| Varredura, uma vez por segundo | 60 µs | |

O vídeo não passa por aqui. Só vale dividir o estado se a espera pelo mutex aparecer nas métricas. O primeiro passo seria assinar os tokens fora dele, que é quase todo o custo de conectar.

### Métricas

Duas portas no formato do Prometheus, só nas redes internas do Docker. Nenhuma é publicada nem passa pelo Caddy.

| Endereço | Rede | O que tem |
| --- | --- | --- |
| `backseat-api:9091/metrics` | `monitoring` | Os números da tabela abaixo |
| `livekit:6789/metrics` | `backseat_public` | Banda, faixas e participantes, com nomes `livekit_*` |

| Nome | Tipo | Labels | O que conta |
| --- | --- | --- | --- |
| `backseat_rooms_open` | gauge | | Salas abertas, mesmo vazias: elas fecham 10 minutos depois |
| `backseat_participants` | gauge | `client`: `app` ou `web` | Pessoas nas salas. Quem caiu conta por mais 20 segundos |
| `backseat_streams_active` | gauge | | Pessoas transmitindo, mesmo em pausa. `NaN` quando o LiveKit não responde |
| `backseat_joins_total` | counter | `client` | Entradas, incluindo a de quem cria a sala |
| `backseat_join_failures_total` | counter | `reason`: `wrong_code` ou `rate_limited` | Códigos errados, e tentativas de entrar ou criar sala barradas pelo limite |
| `backseat_http_requests_total` | counter | `route`, `status` | Pedidos à API |
| `backseat_http_request_duration_seconds` | histogram | `route` | Tempo de resposta. Em `/session`, só o início da conexão |

- **Nenhum label identifica alguém.** Nada de IP, código de sala, nome ou id. `route` é o molde da rota, como `/updates/{version}`, e o que não existe vira `unmatched`.
- **Só o LiveKit sabe quem transmite.** A API pergunta a ele a cada 10 segundos, em `LIVEKIT_API_URL`.
- **O LiveKit não entra na `monitoring`.** Uma segunda rede pode mudar a rota dele e as portas por onde passa a mídia. Por isso é o Prometheus que entra na `backseat_public`.

Com o `npm run dev`, os números da API ficam em `http://localhost:9091/metrics`.

Ainda não são medidos: reconexões, sessões expiradas, falhas de mídia vistas pelo cliente e a espera pelo mutex.

## Versões do app

O app procura uma versão nova ao abrir e a cada 3 minutos, e mostra um botão na barra do topo. Ele também fica em Configurações. A API responde qual versão cada app instala, e os instaladores ficam nos lançamentos do GitHub.

Os botões de baixar da landing abrem `/download`. O botão dessa tela usa `/api/download`, que leva direto ao instalador da versão mais nova.

- **Só instala o que a nossa chave assinou.** A assinatura cobre também o número da versão. Um servidor adulterado não consegue entregar outro programa, nem uma versão antiga com número novo.
- **Quem transmite não é interrompido.** O instalador fecha o app. Por isso, a janela e o Rust recusam atualizar durante uma transmissão, mesmo pausada.
- **O app pergunta de novo antes de baixar.** Uma versão interrompida depois do aviso não é instalada.
- **A chave não pode se perder.** Sem ela, quem já instalou precisa baixar o instalador à mão.
- **O número da versão fica em `apps/desktop/package.json`.**

### Publicar uma versão

```sh
npm run release:fast
```

Testa, gera o instalador, assina, cria a Release, atualiza o servidor e avisa os apps, que já recebem a versão. Não pergunta nada, a não ser a senha da chave na primeira vez, que fica em `~/.tauri/backseat.key.password` e só a sua conta do Windows abre. Para esquecê-la, apague esse arquivo.

O número e o texto da Release são opcionais: `npm run release:fast 0.2.0 "O que mudou"`. Sem o texto, valem os commits desde a última versão. Ele não espera os testes do GitHub, e para se o Defender acusar o instalador. Atualizar o servidor derruba as conexões por alguns segundos, então evite publicar com gente nas salas.

Se ela sair com defeito, [interrompa](#interromper-uma-versão-ruim).

Para conferir antes de publicar, use `npm run release`, descrito abaixo. Ele não atualiza o servidor: se o site ou a API mudaram, [atualize](#publicar) antes.

Os dois precisam da `main` sem mudanças pendentes, do `gh` conectado, do atalho `backseat` do Docker, do `.env` do [servidor](#publicar) e da chave em `~/.tauri/backseat.key`. O número sobe sozinho, de 0.1.2 para 0.1.3. Para escolher outro, use `npm run release 0.2.0`. O `npm run release`:

1. Pergunta o que mudou e a senha da chave.
2. Roda os testes rápidos, gera o instalador e o assina.
3. Confere a assinatura e passa o Defender.
4. Pergunta se pode publicar. Até aqui, nada saiu do PC, e desistir volta o número da versão.
5. Envia a `main`, cria a Release, confere o arquivo no GitHub e avisa a API. A partir daqui, os apps já recebem a versão.

Os testes de ponta a ponta não estão incluídos: rode antes o que a mudança pedir.

Se só o último passo falhar, a Release existe, mas nenhum app foi avisado. Avise à mão:

```sh
docker --context backseat compose -f infra/compose.yml exec api backseat-api release add 0.1.3 https://github.com/Marck-vsv/backseat/releases/download/v0.1.3/Backseat_0.1.3_x64-setup.exe "$(cat target/release/bundle/nsis/Backseat_0.1.3_x64-setup.exe.sig)"
```

### Interromper uma versão ruim

```sh
docker --context backseat compose -f infra/compose.yml exec api backseat-api release hold 0.1.1
```

Vale na hora, sem reiniciar a API. Quem ainda não atualizou, ou baixa pela landing, recebe a versão anterior a ela, ou nada. `release resume` volta a oferecer, `release add --hold` registra uma já interrompida, e `release` mostra a lista.

Quem já instalou não volta sozinho: publique o código anterior com um número maior.

## Captura no Windows

O que `crates/capture` precisa respeitar, provado pelos `autoteste` de `prototypes/audio-probe` e `prototypes/video-probe`. Medido em dezembro de 2026, no Windows 11 build 26300, em um notebook com placas Intel e NVIDIA. AMD não foi testada.

### Som

O som é capturado programa por programa, para deixar o Discord e o próprio Backseat de fora.

- **A captura alcança o processo e os filhos diretos, não os netos.** A Microsoft não documenta a profundidade. Um programa só conta como coberto pelo pai direto. Se outra versão do Windows alcançar os netos, o volume deles dobra, e o `autoteste` reprova.
- **O volume do programa no mixer do Windows afeta a transmissão.** Em 25%, a captura caiu 12 dB.
- **Um programa excluído, aberto por um já capturado, vaza por um instante.** Medido entre 130 e 150 ms.
- **Trocar de captura causa uma falha curta**, de até uns 10 ms.
- **Não dá para separar abas.** O som do navegador vai inteiro.
- **Se um programa tem um excluído abaixo dele, o som do próprio programa se perde.**
- **O que sai do app não volta para a sala.** O `e2e:app` confere isso, e reprova com a exclusão desligada.

#### O que dá para escolher

| Modo | O que vai |
| --- | --- |
| Tudo | Todos os programas, menos os desligados na lista. Os que abrirem depois entram sozinhos |
| Só a janela | O programa da janela transmitida. Só aparece com uma janela escolhida, e já vem marcado |
| Um programa | Ele e o que ele abriu |
| Sem som | Nada |

Discord e Backseat ficam fora em todos. Desligar um programa no "Tudo" não tira o que ele abriu: sem a Steam, o jogo continua. O contrário não dá: desligar o jogo também cala a Steam, e a lista mostra isso.

**Discord no navegador.** A voz da chamada iria junto com o som do navegador, então o app avisa. Ele lê só os nomes das abas, pela acessibilidade do Windows, e nunca o conteúdo das páginas. No Chrome, acha também em segundo plano e minimizado. No Edge minimizado, não acha. Firefox não foi testado.

`cargo run --release -- autoteste`, em `prototypes/audio-probe`, confere os modos com tons. `abas` diz em quais navegadores o Discord foi encontrado.

Não testados: troca de fone durante a captura, e mixers virtuais como Voicemeeter e Sonar, que podem levar a voz do Discord para outro processo.

### Vídeo

O app captura, codifica na GPU com Media Foundation e entrega pronto ao LiveKit. O SDK Rust do LiveKit (0.15.0) não usa o codificador da GPU no Windows, e assim funciona em NVIDIA e Intel sem manter um fork dele.

- **Folga do codificador: 1/8 de segundo, e quadro-chave só a pedido.** Com folga maior, trocas de cena geravam quadros de até 783 KB e travavam a imagem. Depois do ajuste, o maior teve 71 KB.
- **Todo início de bloco H.264 precisa ter 4 bytes.** Com 3, o vídeo da Intel não decifra.
- **Na Intel, o modo de baixa latência não sustenta 60 fps.** Desligado, o atraso é de cerca de 25 ms, contra 2,5 ms na NVIDIA.
- **Em notebook híbrido, o DXGI pode dizer que o monitor é da placa errada.** A ligação real vem do `QueryDisplayConfig`. A NVIDIA só libera o codificador se o programa exporta `NvOptimusEnablement`.
- **Captura e codificador podem parar sem dar erro.** A sala fica com a última imagem, e o som continua. Se o codificador passa 2 s sem aceitar imagem, ou o driver reinicia, o app reabre tudo. Sem imagem nova por 3 s, ele recomeça só a captura, porque uma tela parada parece igual. A espera dobra até 30 s enquanto a tela não muda. No Windows 10, a borda amarela pisca nesse recomeço.
- **Uma imagem pode ser maior que a textura em que chega.** Acontece logo depois de as texturas crescerem junto com a janela: a conversão recusa a imagem inteira. Por isso o recorte segue o tamanho real da textura, e não o que foi pedido.
- **O cliente nativo do LiveKit não conecta mídia por 127.0.0.1.**
- **Compilar o SDK exige `+crt-static` e caminhos curtos.** Por isso há uma só pasta de saída, na raiz.

#### Uma só janela

Entram na lista as que aparecem na barra de tarefas, pelo nome do programa. O título fica só na dica do mouse. Discord e Backseat ficam de fora, pela mesma regra do som. O Windows não dá imagem de uma minimizada: ela aparece sem miniatura, e abre sozinha quando a transmissão começa.

Os amigos leem o nome do programa, como em "Chrome, 1080p a 60 fps". Ele vai no nome da faixa, que o servidor lê, e a tela de criptografia avisa disso. O título da janela nunca sai do PC.

Sem o app, em `prototypes/video-probe`: `cargo run --release -- listar` numera as janelas, e `transmitir --janela 3` mostra a terceira numa página deste PC.

| Situação | O que acontece |
| --- | --- |
| Coberta por outra janela | Continua a 60 fps, e a de cima não aparece |
| Mudando de tamanho | Continua a 60 fps, com a proporção mantida e faixas pretas |
| Minimizada ou fechada | Fica a última imagem, e quem assiste é avisado. A transmissão não termina |
| Em tela cheia, sem borda ou exclusiva | Continua a 60 fps |
| Exclusiva, em jogo antigo com a otimização de tela inteira do Windows desligada | A imagem para. Capturar a tela inteira também não resolve |

O aviso vai como atributo de quem transmite no LiveKit, que o servidor lê. Ele só diz que a janela saiu, nunca qual é.

`cargo run --release -- janelas` confere tudo isso com uma janela própria, e `janelas --tela-cheia` ocupa a tela por uns 40 segundos em cada placa. Não testados: janela que muda de monitor e menus que o programa abre em janelas separadas.

Cada miniatura é uma captura curta: uns 50 ms na Intel e 220 ms na NVIDIA adormecida, com menos de 2% de um núcleo. No Windows 10, que desenha uma borda amarela a cada captura, só a primeira é feita. Isso não foi testado.

#### Trocar de fonte ao vivo

A fonte nova entra antes de a antiga sair, e as duas ficam juntas no ar por 1 s. A página troca de imagem só quando a nova já tem o que mostrar. Sem isso, cada troca congelava a imagem por uns 330 ms, com 120 ms de tela preta. Agora, em 5 trocas seguidas no mesmo PC, o maior intervalo entre quadros foi de 97 ms, com no máximo um quadro vazio. O `e2e:app` reprova se voltar a piorar. Não foi medido pela internet.

Ao trocar para "Sem som", o som antigo para na hora, sem esperar esse 1 s.

#### A bolinha de transmissão

Enquanto transmite, uma bolinha vermelha aparece e some no canto inferior direito do monitor transmitido, com até 90% de opacidade. Ela fica acima da barra de tarefas, ou no canto mesmo quando um jogo cobre o monitor. Ela some quando o Backseat está na frente ou a transmissão está pausada, e fica parada se as animações do Windows estão desligadas.

Os amigos não a veem, porque o Windows a deixa fora de qualquer captura, e os cliques passam por ela. Um jogo em tela cheia exclusiva de verdade a esconde. `cargo run --release -- bolinha` confere isso cobrindo a tela por uns 20 segundos. Não foi medido se ela aumenta o atraso dos comandos em jogos.

#### Intel ocupada perde quadros

A placa padrão é a que alimenta o monitor, para a imagem não ser copiada entre placas. Quando é a Intel, e ela também atende navegador e outros programas, o transmissor atrasa e pula quadros: houve segundos com 34 a 50, e trechos piores. Na mesma cena, a NVIDIA ficou em 60 fps. Medido na bateria.

Capturar e codificar, sozinhos, sustentam 60 fps mesmo com a Intel lotada. Dar prioridade de GPU ao app não trouxe ganho medível, então não foi feito. A queda aparece quando o navegador que assiste usa a mesma placa: o app entregou 60 quadros por segundo, e o Chrome só decodificou de 18 a 39. É o caso dos testes, em que os dois rodam no mesmo PC. O app ainda não deixa escolher a placa.

Falta uma reserva para PC sem codificador na GPU.

## Desenvolvimento

### Testar

| Comando | O que confere | Precisa de |
| --- | --- | --- |
| `cargo test --workspace` | API, criptografia, captura e chaves do app | Banco de teste |
| `npm run check` | Tipos e este README | |
| `npm test` | Sessão, chaves, volume e textos | |
| `npm run build` e `npm run e2e` | Vídeo e som reais no Chrome | Windows, banco, LiveKit e o `video-probe` compilado com `--release` |
| `npm run e2e:server` | As páginas e o servidor de verdade: TURN, limites, logs, reinício e backup | Windows, Docker e o `video-probe` compilado com `--release` |
| `npm run e2e:server -- app` | O app contra o servidor de verdade, por HTTPS | O mesmo, mais o `audio-probe` compilado com `--release` |
| `npm run build` e `npm run e2e:update` | Um app de teste, com outro nome e uma chave temporária, se atualiza de verdade | Windows, banco e LiveKit |
| `npm run build` e `npm run e2e:app` | O app de verdade: transmitir a tela ou uma janela, pausar, trocar de fonte e não devolver o som dos amigos | O mesmo, mais o `audio-probe` e o `video-probe` compilados com `--release` |

A cada envio à `main` e em todo PR, o GitHub roda as três primeiras linhas, `cargo fmt --check` e `cargo clippy --workspace --all-targets -- -D warnings`. Ficam de fora os testes que precisam de tela, GPU, Chrome ou LiveKit: rode-os no PC.

O `e2e:update` instala e remove o "Backseat Teste", sem mexer no seu Backseat, e também transmite a tela em uma sala local.

O `e2e:app` mostra a sua tela em uma sala local, toma o foco por um instante e toca um tom baixo.

O `e2e:server` monta os contêineres de `infra`, usa as portas 443, 7881, 7882, 8090 e 8443 do PC e apaga tudo no fim. `DOCKER_CONTEXT` escolhe o Docker.

Se o `e2e` falhar por poucos quadros, a placa pode estar ocupada. `E2E_GPU=NVIDIA` escolhe outra para codificar. O motivo está em [captura](#intel-ocupada-perde-quadros).

### Mudar a API

Edite `crates/api-types` ou as rotas e rode `npm run generate:api`. O arquivo gerado vai no mesmo commit.

### Mudar a criptografia

Mude juntos [a especificação](#criptografia), `crates/e2ee` e `packages/e2ee`. Os vetores vêm de `shared/testdata/generate-envelopes.mjs`, que usa outra implementação de propósito.

### Convenções

- Comentários no código só quando necessários, e em inglês. Documentação e commits em português.
- Todo texto da interface fica em `packages/i18n`, nos dois idiomas.
- O visual segue o protótipo de design à risca. O que ele não prevê é decidido antes, não inventado.

## Licença

[MIT](LICENSE).
