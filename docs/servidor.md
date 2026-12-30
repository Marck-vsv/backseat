# Servidor

## Premissa: existe um só processo da API

As pessoas, as sessões e os envelopes ficam na memória (`services/api/src/rooms.rs`). Rodar duas cópias da API ao mesmo tempo **não funciona**: pessoas da mesma sala cairiam em cópias diferentes e não se veriam. O deploy precisa parar a antiga antes de ligar a nova.

O banco guarda só o identificador, o código e as datas de cada sala.

## O que um reinício faz

| | |
| --- | --- |
| Continua | As salas e seus códigos. O LiveKit não cai junto, mas cada pessoa refaz a conexão de mídia ao entrar de novo |
| Perde | Sessões, lista de pessoas, envelopes e contadores de tentativas |

Cada cliente recebe `session_invalid`, entra de novo com o código e ganha outro `person_id`. Isso não preserva a sessão: para os outros, é uma pessoa nova, e quem transmite precisa publicar de novo.

## Um mutex para todas as salas

Todo o estado fica em um `Mutex`. Nada espera por rede ou banco enquanto o segura.

Medido em 30/12/2026 neste PC, sem otimização de compilação, com 100 salas cheias (1.100 pessoas):

| Operação | Mediana | p99 |
| --- | --- | --- |
| Repassar um envelope | 1,3 µs | 6,1 µs |
| Conectar, incluindo assinar os tokens | 64 µs | 307 µs |
| Varredura, uma vez por segundo | 60 µs | |

O vídeo não passa por aqui. Só vale dividir o estado se a espera pelo mutex aparecer nas métricas. O primeiro passo seria assinar os tokens fora dele, que é quase todo o custo de conectar.

## Métricas a criar com o deploy

Sem pessoa nem sala como label.

| Evento | Como distinguir |
| --- | --- |
| Reconexão normal | Conexão de uma sessão que já tinha entrado |
| Sessão expirada | Remoção por passar do prazo sem voltar, e não por `/rooms/leave` |
| Servidor reiniciado | Horário de início do processo. `session_invalid` logo depois dele vem do reinício |
| Sala encerrada | Fechada por ficar vazia |
| Falha no LiveKit | Só o cliente vê. Precisa de um aviso anônimo do cliente à API |
| Espera pelo mutex | Histograma do tempo até obter a trava |
