# Captura no Windows

O que `crates/capture` precisa respeitar, provado pelos `autoteste` de `prototypes/audio-probe` e `prototypes/video-probe`. Medido em dezembro de 2026, no Windows 11 build 26300, em um notebook com placas Intel e NVIDIA. AMD não foi testada.

## Som

O som é capturado programa por programa, para deixar o Discord e o próprio Backseat de fora.

- **A captura alcança o processo e os filhos diretos, não os netos.** A Microsoft não documenta a profundidade. Um programa só conta como coberto pelo pai direto. Se outra versão do Windows alcançar os netos, o volume deles dobra, e o `autoteste` reprova.
- **O volume do programa no mixer do Windows afeta a transmissão.** Em 25%, a captura caiu 12 dB.
- **Um programa excluído, aberto por um já capturado, vaza por um instante.** Medido entre 130 e 150 ms.
- **Trocar de captura causa uma falha curta**, de até uns 10 ms.
- **Não dá para separar abas.** O som do navegador vai inteiro.
- **Se um programa tem um excluído abaixo dele, o som do próprio programa se perde.**

Não testados: troca de fone durante a captura, e mixers virtuais como Voicemeeter e Sonar, que podem levar a voz do Discord para outro processo.

## Vídeo

O app captura, codifica na GPU com Media Foundation e entrega pronto ao LiveKit. O SDK Rust do LiveKit (0.15.0) não usa o codificador da GPU no Windows, e assim funciona em NVIDIA e Intel sem manter um fork dele.

- **Folga do codificador: 1/8 de segundo, e quadro-chave só a pedido.** Com folga maior, trocas de cena geravam quadros de até 783 KB e travavam a imagem. Depois do ajuste, o maior teve 71 KB.
- **Todo início de bloco H.264 precisa ter 4 bytes.** Com 3, o vídeo da Intel não decifra.
- **Na Intel, o modo de baixa latência não sustenta 60 fps.** Desligado, o atraso é de cerca de 25 ms, contra 2,5 ms na NVIDIA.
- **Em notebook híbrido, o DXGI pode dizer que o monitor é da placa errada.** A ligação real vem do `QueryDisplayConfig`. A NVIDIA só libera o codificador se o programa exporta `NvOptimusEnablement`.
- **O cliente nativo do LiveKit não conecta mídia por 127.0.0.1.**
- **Compilar o SDK exige `+crt-static` e caminhos curtos.** Por isso há uma só pasta de saída, na raiz.

### Pendente: Intel ocupada perde quadros

A placa padrão é a que alimenta o monitor, para a imagem não ser copiada entre placas. Quando é a Intel, e ela também atende navegador e outros programas, o transmissor atrasa e pula quadros: houve segundos com 34 a 50, e trechos piores. Na mesma cena, a NVIDIA ficou em 60 fps. Medido na bateria. O app precisa resolver isso, com prioridade de GPU ou outra escolha de placa.

Também falta uma reserva para PC sem codificador na GPU.
