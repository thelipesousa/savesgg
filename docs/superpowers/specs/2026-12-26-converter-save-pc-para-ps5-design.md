# Converter save do GTA 6 (PC → PS5): design

Issue: #51. Estado: **aguardando aprovação**. Depende da #50 (PS5 → PC).

## Intenção
Quem levou o save do PS5 para o PC e avançou na história consegue voltar ao console com esse progresso.

## Objetivos
- Converter saves do VODKA e do Victory para o formato do PS5, prontos para criptografar e enviar.
- Só ler os saves do PC: nada neles muda.
- Não deixar a pessoa trocar, sem perceber, um save mais novo do PS5 por um mais antigo do PC.

## Fora do escopo
- Criptografar para a conta PSN e enviar ao console. Continuam no GarlicTransfer e no GarlicSaves; entram no app só depois da decisão de licença da etapa 2.
- Criar no PS5 um espaço de save que não existe lá.
- Perfil e configurações: os do PS5 têm campos próprios e ficam como estão.
- Outras edições do jogo (a saída mantém a edição do save modelo).

## Abordagens
1. **Só converter, com o save do PS5 como modelo** (proposta). Funciona sem rede, mantém a licença MIT e aproveita o crate atual. A pessoa ainda faz dois passos fora do app.
2. Converter e criptografar pela API do GarlicSaves. Um passo a menos, mas exige conta, envia o save a terceiros a partir do nosso app e depende da fila deles, que fechou de 12 a 15/12/2026 e hoje aceita 50 pedidos grátis por dia.
3. Fazer tudo, até enviar ao PS5. É o objetivo final, mas o envio ainda é experimental, e aproveitar o código do GarlicTransfer obriga a mudar para GPL-3.0.

## Como funciona
O conteúdo criptografado é o mesmo nos dois lados. É a conversão da #50 ao contrário:

1. Lê a versão completa mais nova de cada save na pasta do programa do PC, com ele fechado.
2. Lê o zip do PS5 já descriptografado (o **modelo**). Um save do PS5 tem arquivos que só a conta da pessoa gera (`keystone`, `param.sfo`, `chives.json`).
3. Para cada espaço que existe nos dois: troca a versão (2 → 1) e refaz a soma e o selo, com as mesmas chaves da #50.
4. Põe o save no lugar do original: `SARCnnnn`, ou `memory.dat` no automático, que mantém o tamanho fixo e a sobra do modelo.
5. Atualiza no `param.sfo` só dois campos, os que o menu do PS5 mostra: `SUBTITLE` (nome da missão, até 128 bytes) e `SAVEDATA_LIST_PARAM` (de onde vem a porcentagem).
6. Copia o resto da pasta do modelo sem mudar um byte, menos o `chives.dat`, que guarda o save antigo.

No zip real do usuário, conferido em 2026-12-26, esses arquivos e campos existem nos dois saves. O `SARC0000` e o `memory.dat` de lá são cópias abertas (`JSAV`): o convertido entra no lugar delas.

## Saída
Uma pasta nova, escolhida pela pessoa, com **um zip por save** (`SARC0000.zip`, `Automatico.zip`) e um `COMO ENVIAR AO PS5.txt`. O GarlicSaves criptografa um save por vez.

O texto explica: guardar os originais, criptografar para a conta certa, enviar **um save primeiro**, conferir no jogo e só então enviar os outros. Também avisa que o envio comum do GarlicTransfer pede apagar antes, no console, os saves escolhidos. A versão 0.4.31 traz um modo guiado (prévia) que faz a cópia e troca só os espaços enviados; não testamos.

## O que é recusado ou avisado
| Situação | O que acontece |
|---|---|
| Programa do PC aberto | Para e pede para fechar |
| Espaço existe no PC, mas não no modelo | Aparece desmarcado: "Crie um save neste espaço no PS5 e exporte de novo" |
| Save do PC mais antigo que o do modelo | Vem desmarcado, com aviso; dá para marcar |
| Save do PC ou do modelo danificado, ou chaves erradas | Não converte |
| `param.sfo` ausente ou diferente do conhecido | Não converte esse save |
| Automático maior que o espaço do `memory.dat` | Não converte esse save |
| Modelo ainda criptografado, ou zip do PC no lugar dele | Erro que diz qual arquivo escolher |

Depois de gravar, o SavesGG reabre cada zip e converte o save de volta para o PC: precisa sair idêntico ao de origem. Se não sair, apaga o que gerou e avisa. Não há "Desfazer", porque nada da pessoa é alterado.

## Tela
A mesma tela **Converter save**, com a escolha de direção no topo:

```
Converter save
[ PS5 para PC ]  [ PC para PS5 ]

1. Saves do PC        (•) VODKA   ( ) Victory      Encontrado neste PC
2. Save do PS5        PPSA01547_dec.zip            [Trocar arquivo]
3. Escolha os saves
   [x] Nome da missão   hoje 14:10   no PS5: 20/12 15:30
   [ ] Outra missão     18/12 09:00  O do PS5 é mais novo
   [ ] SARC0004         Não existe no PS5

O SavesGG não envia ao PS5.              [Gerar arquivos para o PS5]
```

O desenho sai do Stitch como edição da tela atual e passa pela aprovação do usuário antes de programar a interface.

## Estrutura
Tudo no crate `gta6-save`, sem dependência nova:

- `domain`: `convert_to_ps5` em `asav.rs`, ao lado da ida, com a parte comum compartilhada; `param_sfo.rs` para ler e trocar os dois campos, com limites conferidos.
- `application`: `export_ps5.rs` (comparar os dois lados e montar os arquivos). Usa as portas que já existem (`SlotStore`, `SaveSource`, `KeyStore`, `ProcessProbe`).
- `infrastructure`: `zip_out` já grava e confere os zips.
- App: comandos novos em `src-tauri/src/gta6.rs`. A interface continua sem enviar caminhos.

## Testes
- Automáticos, com saves e chaves inventados: ida e volta idêntica byte a byte, cada linha da tabela acima, `param.sfo` cortado ou com tamanhos mentirosos, título longo com acento cortado sem quebrar a letra, sobra do `memory.dat` preservada e nenhum outro arquivo do modelo alterado.
- Neste PC, com o save real: PS5 → PC → PS5 tem que devolver o save original.
- No PS5 do usuário, antes de lançar: um save só, de menor importância, com cópia guardada em dois lugares.

## Riscos
- O autor da referência relata saves convertidos assim carregados num PS5 real. Nós não testamos.
- O envio ao console na versão 14.42, a do usuário, tem relatos de sucesso e de falha.
- Se o jogo do PC estiver em versão mais nova que a do PS5, o console pode recusar o save. Não encontramos teste disso: atualizar o jogo no PS5 antes.
- Para criptografar, o save e o ID da conta PSN vão para o GarlicSaves. A tela diz isso antes de gerar os arquivos.

## Segurança (itens do checklist que se aplicam)
Os da #50: chaves fora do Git e dos logs, entrada validada no Rust, limites de tamanho, nomes de arquivo fixos (nunca o título do save, que é texto livre) e texto escapado na tela.
