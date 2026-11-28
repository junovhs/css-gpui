const code = document.querySelector("#code");
const codeLabel = document.querySelector("#code-label");
const status = document.querySelector("#status");
const preview = document.querySelector("#preview");
const stage = document.querySelector("#preview-stage");
const compileButton = document.querySelector("#compile");
const copyButton = document.querySelector("#copy");
const resetButton = document.querySelector("#reset");
const jumpButton = document.querySelector("#jump");
const files = [...document.querySelectorAll("[data-file]")];

let original;
let source;
let active = "css";
let rust = "";
let diagnostic = "";
let stale = false;
let previewTimer;
let worker;
let compileTimer;
let compiling = false;

function setStatus(message, error = false) {
  status.textContent = message;
  status.classList.toggle("error", error);
}

function showFile(file) {
  active = file;
  for (const button of files) {
    button.setAttribute("aria-pressed", String(button.dataset.file === file));
  }
  code.readOnly = file === "rust";
  code.value = file === "rust" ? rust || diagnostic : source[file];
  codeLabel.textContent = file === "rust" ? "Generated Rust or compiler diagnostics" : `Edit source.${file}`;
  code.scrollTop = 0;
  code.scrollLeft = 0;
  copyButton.hidden = file !== "rust" || !rust;
}

function updatePreview() {
  clearTimeout(previewTimer);
  const html = source.html.replace(/^\s*<!doctype[^>]*>/i, "");
  const css = source.css.replace(/<(?=\/style)/gi, "\\3c ");
  preview.srcdoc = `<!doctype html>
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:; form-action 'none'; base-uri 'none'">
<style>${css}</style>
${html}`;
}

new ResizeObserver(() => {
  preview.style.setProperty("--scale", stage.clientWidth / 1040);
}).observe(stage);

function finishCompilation(result, showOutput) {
  clearTimeout(compileTimer);
  compiling = false;
  compileButton.disabled = false;
  resetButton.disabled = false;
  rust = result.Ok ?? "";
  diagnostic = result.Err ?? "";
  if (showOutput || active === "rust") showFile("rust");
  if (diagnostic) {
    setStatus(
      stale ? "Source changed during compilation. Run Generate Rust again." :
        "Compilation stopped. See generated.rs for details.",
      true,
    );
  } else {
    setStatus(stale ? "Rust is from an earlier edit. Generate again to update it." : "Rust generated in your browser.");
  }
}

function compile(showOutput = true) {
  if (compiling) return;
  compiling = true;
  stale = false;
  compileButton.disabled = true;
  resetButton.disabled = true;
  setStatus("Compiling…");
  if (!worker) worker = new Worker("compiler-worker.js");
  worker.onmessage = ({ data }) => finishCompilation(data, showOutput);
  const resetWorker = (message) => {
    worker.terminate();
    worker = undefined;
    finishCompilation({ Err: message }, showOutput);
  };
  worker.onerror = () => resetWorker("The compiler worker stopped unexpectedly.");
  compileTimer = setTimeout(() => resetWorker("Compilation took too long. Try a smaller component."), 10000);
  worker.postMessage([source.html, source.css]);
}

for (const button of files) {
  button.addEventListener("click", () => showFile(button.dataset.file));
}

code.addEventListener("input", () => {
  source[active] = code.value;
  stale = true;
  clearTimeout(previewTimer);
  previewTimer = setTimeout(updatePreview, 250);
  setStatus("Source changed. Generate Rust to update the output.");
});

compileButton.addEventListener("click", () => compile());
resetButton.addEventListener("click", () => {
  source = { ...original };
  showFile("css");
  updatePreview();
  compile(false);
});

jumpButton.addEventListener("click", () => {
  if (active !== "css") showFile("css");
  const match = /#after-dark:checked\)\s*\{[^}]*?background-color:\s*([^;\n]+)/.exec(code.value);
  code.focus();
  if (!match) return;
  const start = match.index + match[0].lastIndexOf(match[1]);
  code.setSelectionRange(start, start + match[1].length);
  const lineHeight = parseFloat(getComputedStyle(code).lineHeight);
  code.scrollTop = Math.max(0, code.value.slice(0, start).split("\n").length * lineHeight - code.clientHeight / 2);
});

copyButton.addEventListener("click", async () => {
  try {
    await navigator.clipboard.writeText(rust);
    setStatus(stale ? "Copied Rust from the previous compilation." : "Rust copied.");
  } catch {
    code.focus();
    code.select();
    setStatus("Rust selected. Use your keyboard to copy it.");
  }
});

async function loadSource(file) {
  const response = await fetch(`source.${file}`);
  if (!response.ok) throw new Error(`Could not load source.${file}`);
  return response.text();
}

try {
  const [html, css] = await Promise.all([loadSource("html"), loadSource("css")]);
  original = { html, css };
  source = { ...original };
  for (const control of [code, ...files, jumpButton]) control.disabled = false;
  showFile("css");
  updatePreview();
  compile(false);
} catch (error) {
  setStatus(error.message, true);
}
