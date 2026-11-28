// Export and test the original CodeSheet in isolation with a synthetic label.
import { createRequire } from 'node:module';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';

const [source, output] = process.argv.slice(2).map((arg) => resolve(arg));
if (!source || !output) throw new Error('usage: node original.mjs <KeyHandoff checkout> <output>');
const requireOriginal = createRequire(resolve(source, 'package.json'));
const { build } = requireOriginal('esbuild');
const component = `
  import { CodeSheet } from './src/Visual.tsx';
  const view = {keys: [{label: 'Example'}]};
`;
const bundle = (contents, platform) => build({
  stdin: { contents: component + contents, loader: 'tsx', resolveDir: source },
  bundle: true,
  write: false,
  jsx: 'automatic',
  treeShaking: true,
  platform,
  define: {'process.env.NODE_ENV': '"production"'},
});

await mkdir(output, { recursive: true });
const { outputFiles: [server] } = await bundle(`
  import { renderToStaticMarkup } from 'react-dom/server';
  import { Check } from 'lucide-react';
  module.exports = {
    component: renderToStaticMarkup(<CodeSheet view={view} onClose={() => {}} />),
    check: renderToStaticMarkup(<Check size={15} strokeWidth={2} />),
  };
`, 'node');
const result = { exports: {} };
new Function('require', 'module', 'exports', server.text)(requireOriginal, result, result.exports);
await writeFile(resolve(output, 'component.html'), `${result.exports.component}\n`);
await writeFile(resolve(output, 'copied-icon.svg'), `${result.exports.check}\n`);

const { outputFiles: [browser] } = await bundle(`
  import { useState } from 'react';
  import { createRoot } from 'react-dom/client';
  function Demo() {
    const [open, setOpen] = useState(true);
    return open ? <CodeSheet view={view} onClose={() => setOpen(false)} /> : null;
  }
  createRoot(document.getElementById('root')).render(<Demo />);
`, 'browser');
await writeFile(resolve(output, 'original.js'), browser.contents);
const css = await readFile(resolve(source, 'src/styles.css'), 'utf8');
await writeFile(resolve(output, 'original.css'), css
  .replace('@import "@fontsource-variable/geist";', '')
  .replace('@import "@fontsource-variable/geist-mono";', ''));
await writeFile(resolve(output, 'tokens.css'), await readFile(resolve(source, 'src/tokens.css')));
for (const [family, file] of [['geist', 'geist'], ['geist-mono', 'geist-mono']]) {
  const font = resolve(source, `node_modules/@fontsource-variable/${family}/files/${file}-latin-wght-normal.woff2`);
  await writeFile(resolve(output, `${family}.woff2`), await readFile(font));
}
await writeFile(resolve(output, 'index.html'), `<!doctype html>
<meta charset="utf-8">
<title>CodeSheet browser reference</title>
<link rel="stylesheet" href="original.css">
<style>
  @font-face { font-family: "Geist Variable"; src: url(geist.woff2); font-weight: 100 900; }
  @font-face { font-family: "Geist Mono Variable"; src: url(geist-mono.woff2); font-weight: 100 900; }
  #root { position: relative; }
</style>
<div id="root"></div><script src="original.js"></script>
`);
