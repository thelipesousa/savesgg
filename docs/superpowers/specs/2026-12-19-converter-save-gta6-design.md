# Converter save do GTA 6 (PS5 → PC): design

Issue: #50. Estado: **aprovado em 2026-12-23**, em desenvolvimento.

## Intenção
Quem jogou GTA 6 no PS5 leva o progresso para o PC sem sair do SavesGG. Esta é a etapa 1. PC → PS5, Xbox Series e baixar direto do console vêm depois, cada um com o próprio design.

## Objetivos
- Converter saves do PS5 já descriptografados para o VODKA (gravação direta) e o Victory (zip de importação).
- Nunca perder o save que já estava no PC: cópia antes de gravar e "Desfazer".
- Recurso isolado, fácil de remover sem mexer no resto do app.

## Fora do escopo
- Descriptografar o save ou falar com o PS5, o GarlicSaves ou o Xbox.
- Editar o conteúdo do save.
- Baixar, instalar ou indicar o jogo ou os projetos que o rodam.
- Colocar esses saves no backup automático (sugestão para outra issue).

## Abordagens
1. **Reescrever só o necessário num crate próprio** (proposta). Usa como referência o `gta6-save-to-anything` (Rust, MIT). Pouco código, testável e separado do motor de backup.
2. Usar o projeto inteiro como dependência: traz a interface, o acesso ao Xbox e os valores secretos do jogo para dentro do instalador.
3. Chamar o programa pronto por fora: mais rápido, mas não é um recurso do SavesGG, e o usuário dependeria de outro executável.

## O que o código de referência mostrou
Lido em 2026-12-19, sem executar.

- PS5 e PC usam o mesmo conteúdo criptografado. Mudam a versão no cabeçalho (1 → 2), a soma de verificação do cabeçalho e o selo de integridade de 32 bytes no fim.
- Refazer o selo exige dois valores secretos do jogo (`INNER_STATE` e `OUTER_STATE`). **A chave AES não é necessária** para converter: o selo já cobre o cabeçalho e os dados, que são copiados sem mudança.
- Nome, data e espaço do save estão no cabeçalho, legíveis sem descriptografar. O progresso em porcentagem não está, então a tela não promete mostrá-lo.
- O jogo no PC abre a pasta `v<N>` de maior número e apaga as antigas.

## Chaves
- O repositório e o instalador **não** trazem nenhum valor, nem endereço para baixá-lo.
- O usuário escolhe o arquivo `gta6_save_tool.py`. O SavesGG lê como **texto** só as duas linhas de que precisa, com limite de 1 MB, e nunca executa o arquivo.
- Para saber se os valores servem, confere o selo do próprio save. Se nenhum save conferir: "Estas chaves não servem para este save, ou o save está danificado".
- Os dois valores ficam em `Pastas::atual().local\gta6\chaves.json` para não pedir de novo. Não vão para log, backup nem nuvem. A tela permite esquecê-los.

## Leitura do save
- Aceita zip ou pasta. O zip é lido em memória, nunca extraído, com limite de arquivos e de tamanho total.
- Usa arquivos com cabeçalho `ASAV`, versão 1 e espaço no formato `SARC` + 4 dígitos; qualquer outro nome é recusado. Isso evita gravar fora da pasta.
- `memory.dat` é o salvamento automático. Cópias em `sce_bu` só entram se a principal faltar ou estiver danificada.
- O GarlicTransfer guarda o original em `chives.dat` (contêiner `SLAYER1`); o `SARC0000` ao lado é só uma cópia aberta (`JSAV`). O original é usado, e a tela avisa que alterações feitas na cópia aberta ao lado não entram.
- Versão de formato desconhecida: recusa com mensagem clara, sem tentar adivinhar.

## Destinos
| Destino | Como recebe |
|---|---|
| VODKA | Grava em `data\7952987A\saves\…`, achado em `%APPDATA%\app.skuza.vodka\data` ou escolhido pelo usuário |
| Victory | Gera um zip para importar no jogo com F1, incluindo o perfil e os outros saves do PC, se existirem (a importação troca a pasta de saves inteira) |

Para o VODKA, nesta ordem:
1. Recusa se o programa estiver aberto.
2. Confere se as pastas existentes seguem o formato conhecido; se não, para.
3. Guarda uma cópia e confere que ela abre.
4. Escreve em `v<N+1>.new` e renomeia no fim.
5. Lê de volta e compara.

Saves no mesmo espaço são substituídos, e a tela marca quais são antes de converter.

## Desfazer
O "Restaurar" atual não serve: ele grava os arquivos antigos, mas não remove a `v<N>` mais nova, que é a que o jogo abre.

- Cada conversão guarda em `Pastas::atual().local\gta6\copias` um zip e um registro com destino e espaços alterados.
- "Desfazer" exige o programa fechado, guarda antes uma cópia do estado atual e troca **só os espaços alterados**. Espaços que não existiam são removidos depois de copiados.
- O save antigo volta como uma versão nova, acima da atual, pelo mesmo caminho seguro da conversão.
- Se o save mudou depois da conversão, avisa que o progresso novo sai do jogo, mas continua na cópia.
- As cópias não são apagadas sozinhas nesta etapa.
- No Victory, quem grava é o jogo. O SavesGG guarda a cópia antes de gerar o zip, e o "Desfazer" funciona do mesmo jeito.

## Estrutura
Crate novo `crates/gta6-save`, com nomes em inglês:

- `domain`: cabeçalho, soma, selo e conversão. Sem arquivos nem rede.
- `application`: casos de uso `inspect`, `convert` e `undo`, e as portas `SaveSource`, `SlotStore`, `SafetyStore`, `KeyStore` e `ProcessProbe`.
- `infrastructure`: zip e pastas, VODKA, Victory, processos e arquivo de chaves.

Fora do crate: comandos novos em `src-tauri/src/gta6.rs` (o `commands.rs` já tem 1282 linhas), tela `src/screens/ConverterSave.svelte` e um item no menu. O crate não depende do `savesgg-core`; quem passa os caminhos é o app.

Caminhos escolhidos pelo usuário vêm do seletor do Windows, e o Rust valida tudo de novo.

## Créditos
Aviso da licença MIT do `gta6-save-to-anything` (Noamb15) junto do crate, com crédito no Sobre e no README. O README diz que o recurso não é oficial nem ligado à Rockstar, Take-Two, Sony ou Microsoft.

## Testes
- Automáticos, com saves inventados e valores inventados: ida da versão 1 para a 2, selo errado, arquivo cortado, nome de espaço malicioso, zip grande demais, programa aberto, falha no meio da gravação, desfazer com espaço novo e desfazer depois de jogar.
- Saves e chaves de verdade **nunca** entram no repositório nem são enviados a outros modelos.
- Antes de lançar: converter o save real do usuário, abrir no VODKA ou no Victory, salvar, fechar, abrir de novo e testar o "Desfazer".

## Riscos
- Uma atualização do jogo pode mudar o formato. O app recusa o que não conhece.
- A Take-Two já derrubou projetos ligados ao GTA 6 no PC, e este repositório também hospeda o instalador. Sem chaves no código o risco diminui, mas não some.
- O autor da referência relata que saves do PS5 abriram no VODKA e no Victory. Em 2026-12-22 o save do usuário, convertido com esse programa, carregou no VODKA. Falta repetir o teste com a conversão do SavesGG.

## Segurança (itens do checklist que se aplicam)
Segredos fora do Git, validação de toda entrada no Rust, arquivos restritos por tipo e tamanho, texto do save escapado na tela, mensagens sem valores secretos e dependências verificadas. Login, banco, cookies e API não se aplicam: tudo roda no PC.
