import fs from "node:fs";
import path from "node:path";
import { execFileSync, spawn } from "node:child_process";
import { check, env, launch, prepare, sleep, total } from "./lib.mjs";
const SRC = env("GTA6_SAVE"), KEYS = env("GTA6_KEYS"), REF = env("GTA6_EXPECTED"), IN = "/7952987A/saves/0009000000000001/00000000-0000-0000-0000-00007952987a/";
const S0 = "SARC0000~f3a9b4e1a0576c96", S15 = "SARC0015~f3ad35e1a05a7da0";
const dir = prepare("convert", () => ({ wizard_done: true, theme: "win11" }));
fs.copyFileSync(SRC, dir + "save-ps5.zip");
const vodka = dir + "vodka/data";
fs.mkdirSync(vodka + IN, { recursive: true });
fs.cpSync(REF + IN + S0, vodka + IN + S0, { recursive: true }); // um save que já estava no PC
// Outro progresso no mesmo espaço: o conteúdo do outro save, bem formado e diferente.
for (const f of ["0", "1"]) fs.copyFileSync(`${REF}${IN}${S15}/v1/${f}`, `${vodka}${IN}${S0}/v1/${f}`);
const mine = fs.readFileSync(`${vodka}${IN}${S0}/v1/0`);
fs.mkdirSync(dir + "saida");
const same = (a, b) => fs.existsSync(a) && fs.readFileSync(a).equals(fs.readFileSync(b));
const latest = (slot) => (fs.existsSync(vodka + IN + slot) ? fs.readdirSync(vodka + IN + slot).filter((v) => /^v\d+$/.test(v)).sort((x, y) => x.slice(1) - y.slice(1)).at(-1) : null);
const unzip = (zip, to) => { fs.mkdirSync(to, { recursive: true }); execFileSync("C:/Windows/System32/tar.exe", ["-xf", zip.replaceAll("/", "\\"), "-C", to.replaceAll("/", "\\")]); };
const walk = (d, b = d) => fs.readdirSync(d, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(d + "/" + e.name, b) : [(d + "/" + e.name).slice(b.length + 1)]));
const a = await launch(dir, 9342);
const pick = async (button, file) => { await a.click(button); return a.dialog(file); };
try {
  await a.click("Converter save");
  await a.has("1. Save do PS5");
  await pick("Escolher arquivo de chaves", KEYS);
  await a.has("Chaves guardadas neste PC", 20000);
  check("lê o arquivo de chaves pela janela do Windows", true);
  check("as chaves não aparecem no log", !/[0-9a-f]{16}/i.test(a.log()));
  await pick("Escolher pasta do VODKA", vodka);
  await a.has("vodka\\data", 15000);
  await pick("Escolher zip", dir + "save-ps5.zip");
  await a.has("SARC0015", 20000);
  check("lista os dois saves e avisa o que substitui", (await a.text()).includes("Substitui um save do PC"), await a.text());

  // Com o VODKA aberto tem de recusar.
  const exe = "vodka.exe";
  if (exe) {
    fs.copyFileSync("C:/Windows/System32/ping.exe", dir + exe);
    const open = spawn(dir + exe, ["-n", "60", "127.0.0.1"], { stdio: "ignore" });
    await sleep(800);
    await a.click("Converter 2 saves"); await a.click("Substituir e converter");
    await a.until("!!document.querySelector('[role=alert]')", 15000, "aviso de programa aberto");
    check(`com o ${exe} aberto, recusa e não grava`, latest(S0) === "v1" && latest(S15) === null, await a.text());
    open.kill(); await sleep(800);
  } else check("achei o nome do programa do VODKA", false);

  await a.click("Converter 2 saves");
  await a.has("Substituir saves no PC?");
  await a.click("Substituir e converter");
  await a.until("!!document.querySelector('.status-ok')", 20000, "conversão pronta");
  check("grava como versão nova, sem apagar por cima", latest(S0) === "v2" && latest(S15) === "v1", [latest(S0), latest(S15)]);
  check("saves iguais aos que carregaram no VODKA", [S0, S15].every((s) => same(`${vodka}${IN}${s}/${latest(s)}/0`, `${REF}${IN}${s}/v1/0`) && same(`${vodka}${IN}${s}/${latest(s)}/1`, `${REF}${IN}${s}/v1/1`)));
  await a.shot("ps5-para-pc.png");

  // A volta para o PS5.
  await a.click("PC para PS5");
  await a.has("3. Escolha os saves");
  await a.until("document.querySelectorAll('.save-item').length === 2", 20000, "dois saves comparados");
  await pick("Gerar arquivos para o PS5", dir + "saida");
  await a.has("saves prontos em", 20000);
  const out = dir + "saida/GTA 6 para PS5";
  check("gera um zip por save e as instruções", ["Automatico.zip", "COMO ENVIAR AO PS5.txt", "SARC0000.zip"].every((f) => fs.existsSync(`${out}/${f}`)), fs.readdirSync(dir + "saida"));
  unzip(dir + "save-ps5.zip", dir + "orig");
  let okRest = true, okSave = true, n = 0;
  for (const [zip, name] of [["SARC0000.zip", "SARC0000"], ["Automatico.zip", "memory.dat"]]) {
    unzip(`${out}/${zip}`, dir + "volta/" + zip);
    for (const f of walk(dir + "volta/" + zip)) {
      n++;
      const now = `${dir}volta/${zip}/${f}`;
      if (path.basename(f) === name) okSave &&= fs.readFileSync(`${dir}orig/${path.dirname(f)}/chives.dat`).includes(fs.readFileSync(now));
      else okRest &&= same(now, `${dir}orig/${f}`);
    }
  }
  check(`o save volta idêntico ao original do PS5 (${n} arquivos)`, okSave && okRest && n === 9, { okSave, okRest, n });
  await a.shot("pc-para-ps5.png");

  // Desfazer.
  await a.click("PS5 para PC");
  await a.click("Desfazer");
  await a.click("Desfazer conversão");
  await a.until("!document.querySelector('.modal') && !document.body.innerText.includes('Desfazer')", 20000);
  check("Desfazer devolve o save de antes e tira o que não existia", latest(S15) === null && latest(S0) === "v3" && fs.readFileSync(`${vodka}${IN}${S0}/v3/0`).equals(mine), [latest(S0), latest(S15)]);

  // Victory: zip para importar no jogo. A tela recomeçou, então o zip é escolhido de novo.
  await a.js("document.querySelector('input[type=radio][value=victory]').click()");
  await sleep(500);
  await pick("Escolher zip", dir + "save-ps5.zip");
  await a.has("SARC0015", 20000);
  await pick("Converter 2 saves", dir + "saida/victory-teste.zip");
  await a.has("IMPORT SAVE", 20000);
  unzip(dir + "gta6-victory.zip", dir + "victory"); // a janela de salvar abre na ultima pasta usada
  const files = walk(dir + "victory");
  const game = (s) => files.find((f) => f.includes(s + "~") && f.endsWith("/0"));
  check("o zip do Victory traz os dois saves certos", [["SARC0000", S0], ["SARC0015", S15]].every(([s, full]) => game(s) && same(dir + "victory/" + game(s), `${REF}${IN}${full}/v1/0`)), files);

  await a.click("Esquecer");
  await a.has("gta6_save_tool.py", 10000);
  check("Esquecer apaga as chaves do disco", !fs.existsSync(dir + "app/dados/gta6/keys.json"));
  check("nenhum erro de tela no caminho todo", a.errors.length === 0, a.errors.join(" | "));
} catch (e) {
  check("o teste chegou ao fim", false, e.message);
  await a.shot("falha.png").catch(() => {});
} finally {
  console.log("avisos no log:", a.log().split("\n").filter((l) => /WARN|ERROR/.test(l)).slice(-6).join("\n") || "nenhum");
  a.close();
  total();
}
