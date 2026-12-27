import fs from "node:fs";
import { spawn } from "node:child_process";
import { check, launch, prepare, sleep, total } from "./lib.mjs";
const NAME = "Jogo de Teste SavesGG", ID = "jogo-de-teste-savesgg";
const dir = prepare("backup", (d) => ({
  wizard_done: true, theme: "gamer", custom_folders: [d + "destino"], auto_destinations: ["pasta:" + (d + "destino").toLowerCase()],
  manual_games: [{ name: NAME, save_dir: d + "jogo/saves", exe: d + "jogo/JogoTeste.exe" }],
}));
const save = dir + "jogo/saves/slot1.sav", extra = dir + "jogo/saves/sub/slot2.sav";
fs.mkdirSync(dir + "jogo/saves/sub", { recursive: true });
fs.mkdirSync(dir + "destino");
fs.writeFileSync(save, "progresso 1");
fs.writeFileSync(extra, "fase 1");
fs.copyFileSync("C:/Windows/System32/ping.exe", dir + "jogo/JogoTeste.exe");
const read = (f) => fs.readFileSync(f, "utf8");
const versions = () => (fs.existsSync(`${dir}destino/SavesGG/${ID}`) ? fs.readdirSync(`${dir}destino/SavesGG/${ID}`).filter((f) => f.endsWith(".zip")).sort() : []);
const a = await launch(dir, 9341);
const gameItem = `[...document.querySelectorAll('.games > li')].find(l => l.innerText.includes(${JSON.stringify(NAME)}))`;
const backup = async () => {
  await a.click("Início");
  const box = `document.querySelector('input[aria-label="Selecionar ${NAME}"]')`;
  // Num portable novo, o app baixa e lê a lista de jogos (18 MB) antes da primeira varredura.
  await a.until(`!!${box}`, 120000, "jogo de teste na lista");
  await a.js(`${box}.checked || ${box}.click()`);
  await a.click("Fazer backup dos selecionados (1)");
  await a.until("!!document.querySelector('.modal input[aria-label=\"destino\"]')", 15000, "destino na janela");
  await a.js("(() => { const i = document.querySelector('.modal input[aria-label=\"destino\"]'); if (!i.checked) i.click(); })()");
  await a.click("Copiar", "document.querySelector('.modal')");
  await a.has("Backup concluído:", 40000);
  await a.until("!document.body.innerText.includes('Escaneando…')", 40000);
  return a.js("document.querySelector('.result').innerText.replace(/\\s+/g,' ')");
};
const openRestore = async () => {
  await a.click("Início"); await a.click("Restaurar", "document.querySelector('nav')");
  await a.until("!!document.querySelector('button.destination')", 15000, "destino com backup");
  await a.js("document.querySelector('button.destination').click()");
  await a.until(`!!(${gameItem})`, 15000, "jogo na tela Restaurar");
};
try {
  await a.has("Seus saves, protegidos");
  check("o app abre sem erro de tela", a.errors.length === 0, a.errors);
  check("backup pela tela", /1 versão nova/.test(await backup()) && versions().length === 1, versions());
  await a.click("Fechar");
  check("repetir sem jogar não cria versão", /1 sem mudança/.test(await backup()) && versions().length === 1, versions());
  await a.click("Fechar");
  fs.writeFileSync(save, "progresso 2");
  check("depois de jogar cria outra versão", /1 versão nova/.test(await backup()) && versions().length === 2, versions());

  // Restaura a mais antiga: volta o progresso 1 e guarda o que estava no PC.
  fs.writeFileSync(save, "progresso 3, ainda sem backup");
  fs.rmSync(extra);
  await openRestore();
  await a.js(`[...(${gameItem}).querySelectorAll('.versions li')].at(-1).querySelectorAll('button')[1].click()`);
  await a.has("Restaurar agora");
  check("o app avisa que vai substituir", (await a.text()).includes("1 arquivo já existe"), await a.text());
  await a.click("Restaurar agora");
  await a.has("2 arquivos restaurados");
  check("o save antigo voltou", read(save) === "progresso 1" && read(extra) === "fase 1", read(save));
  check("o que estava no PC virou versão de segurança", (await a.text()).includes("versão de segurança"), await a.text());

  // Volta para o que estava antes, pela versão de segurança.
  await a.js(`[...(${gameItem}).querySelectorAll('.versions li')].find(l => l.innerText.includes('versão de segurança')).querySelectorAll('button')[1].click()`);
  await a.click("Restaurar agora");
  await a.has("1 arquivo restaurado");
  check("a versão de segurança devolve o progresso", read(save) === "progresso 3, ainda sem backup", read(save));

  // Save preso pelo jogo aberto: nada pode mudar.
  const lock = spawn("powershell", ["-NoProfile", "-Command", `$f=[IO.File]::Open('${save}','Open','Read','Read'); 'preso'; Start-Sleep 25`]);
  await new Promise((r) => lock.stdout.once("data", r));
  await a.js(`[...(${gameItem}).querySelectorAll('.versions li')].at(-1).querySelectorAll('button')[1].click()`);
  await a.click("Restaurar agora");
  await a.until("!!document.querySelector('[role=alert]')", 10000, "aviso de arquivo em uso");
  check("com o save em uso, recusa e não muda nada", read(save).startsWith("progresso 3") && (await a.text()).includes("em uso"), await a.text());
  lock.kill();

  // Restaurar em lote.
  await openRestore();
  await a.click("Nenhum");
  await a.js(`(${gameItem}).querySelector('input[type=checkbox]').click()`);
  await a.click("Restaurar selecionados (1)");
  await a.has("1 restaurado", 20000);
  check("restauração em lote usa a mais recente que não é de segurança", read(save) === "progresso 2", read(save));
  await a.shot("restaurar.png");

  // Automático: o "jogo" abre, grava e fecha.
  const before = versions().length;
  const playing = spawn(dir + "jogo/JogoTeste.exe", ["-n", "13", "127.0.0.1"], { stdio: "ignore" });
  await sleep(7000);
  fs.writeFileSync(save, "progresso 4, jogando");
  await new Promise((r) => playing.once("exit", r));
  for (let i = 0; i < 45 && versions().length === before; i++) await sleep(1000);
  check("backup automático depois de fechar o jogo", versions().length === before + 1, a.log().slice(-600));
  check("nenhum erro de tela no caminho todo", a.errors.length === 0, a.errors.join(" | "));
} catch (e) {
  check("o teste chegou ao fim", false, e.message);
  await a.shot("falha.png").catch(() => {});
} finally {
  console.log("avisos no log:", a.log().split("\n").filter((l) => /WARN|ERROR/.test(l)).slice(-6).join("\n") || "nenhum");
  a.close();
  total();
}
