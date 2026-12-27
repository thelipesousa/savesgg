// Abre um SavesGG portable e clica nele pela ponte de depuração do WebView2.
// Tudo acontece em target/e2e, com configuração própria: não toca no app instalado.
import fs from "node:fs";
import { spawn, execFile } from "node:child_process";
import path from "node:path";
const here = import.meta.dirname;
const root = path.resolve(here, "../../target/e2e").replaceAll("\\", "/") + "/";
export const env = (name) => {
  if (!process.env[name]) throw new Error(`defina ${name}`);
  return process.env[name].replaceAll("\\", "/");
};
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let checks = 0, failed = 0;
export const check = (name, ok, extra = "") => {
  checks++;
  if (!ok) failed++;
  console.log(`${ok ? "OK   " : "FALHA"} ${name}${ok || !extra ? "" : " -> " + String(extra).slice(0, 400)}`);
};
export const total = () => {
  console.log(`${checks - failed} de ${checks} conferências`);
  process.exitCode = failed ? 1 : 0;
};

export function prepare(name, config) {
  const dir = root + name + "/";
  fs.rmSync(dir, { recursive: true, force: true });
  fs.cpSync(env("E2E_APP"), dir + "app", { recursive: true });
  fs.writeFileSync(dir + "app/dados/config.json", JSON.stringify(config(dir)));
  return dir;
}

export async function launch(dir, port) {
  const appEnv = { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`, WEBVIEW2_USER_DATA_FOLDER: (dir + "webview").replaceAll("/", "\\") };
  const app = spawn((dir + "app/SavesGG.exe").replaceAll("/", "\\"), { env: appEnv, stdio: "ignore" });
  let page;
  for (let i = 0; i < 100 && !page; i++) {
    await sleep(200);
    page = await fetch(`http://127.0.0.1:${port}/json`).then((r) => r.json()).then((l) => l.find((t) => t.type === "page")).catch(() => null);
  }
  if (!page) { app.kill(); throw new Error("o app não abriu a ponte de depuração"); }
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  let id = 0;
  const waiting = new Map(), errors = [];
  ws.onmessage = (m) => {
    const d = JSON.parse(m.data);
    if (d.id) waiting.get(d.id)?.(d);
    else if (d.method === "Runtime.exceptionThrown") errors.push(d.params.exceptionDetails.exception?.description ?? d.params.exceptionDetails.text);
  };
  const send = (method, params = {}) => new Promise((r) => { waiting.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
  await send("Runtime.enable");
  const js = async (expression) => {
    const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (r.result.exceptionDetails) throw new Error(r.result.exceptionDetails.exception?.description ?? "erro na página");
    return r.result.result.value;
  };
  const until = async (expression, ms = 15000, what = expression) => {
    for (const end = Date.now() + ms; Date.now() < end; await sleep(150)) { const v = await js(expression).catch(() => null); if (v) return v; }
    throw new Error(`não aconteceu: ${what}\nTELA: ${(await js("document.body.innerText")).slice(0, 1500)}`);
  };
  const find = (text, scope) => `[...(${scope ?? "document"}).querySelectorAll('button')].find(b => !b.disabled && ((b.getAttribute('aria-label') ?? '') === ${JSON.stringify(text)} || b.innerText.replace(/\\s+/g,' ').trim().endsWith(${JSON.stringify(text)})))`;
  const click = async (text, scope) => { await until(`!!(${find(text, scope)})`, 15000, `botão "${text}"`); await js(`(${find(text, scope)}).click()`); };
  const text = () => js("document.body.innerText.replace(/\\s+/g,' ')");
  const has = (t, ms) => until(`document.body.innerText.replace(/\\s+/g,' ').includes(${JSON.stringify(t)})`, ms, `texto "${t}"`);
  const dialog = (p) => new Promise((res, rej) => execFile("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", here + "/dialog.ps1", "-AppPid", String(app.pid), "-Path", p.replaceAll("/", "\\")], (e, out) => (e ? rej(new Error("janela do Windows: " + out)) : res(out.trim()))));
  const shot = async (file) => { const r = await send("Page.captureScreenshot", { format: "png" }); fs.writeFileSync(dir + file, Buffer.from(r.result.data, "base64")); };
  const close = () => { try { ws.close(); } catch {} app.kill(); };
  return { app, js, until, click, text, has, dialog, shot, close, errors, log: () => fs.readFileSync(dir + "app/dados/logs/savesgg.log", "utf8") };
}
