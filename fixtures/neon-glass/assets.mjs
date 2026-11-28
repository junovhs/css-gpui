import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { basename, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const pins = JSON.parse(await readFile(new URL('assets.json', import.meta.url)));
const normalizeUrl = 'https://public.codepenassets.com/css/normalize-5.0.0.min.css';
const sharedFrameUrl = 'https://cdpn.io/simeydotme/fullpage/jEOaeNd/63809857734821de257097bf620e7121.css';
export const sharedCssUrl = 'https://codepen.io/simeydotme/pen/jEOaeNd/63809857734821de257097bf620e7121.css';
export const imageUrls = [
    'https://assets.codepen.io/13471/abstract-light.jpg',
    'https://assets.codepen.io/13471/noise-base.png',
];

export const sha256 = (bytes) => createHash('sha256').update(bytes).digest('hex');

export async function fetchResource(url) {
    const expected = pins[url];
    assert(expected, 'Unpinned resource: ' + url);
    const response = await fetch(url, { signal: AbortSignal.timeout(30_000) });
    assert(response.ok, url + ' returned HTTP ' + response.status);
    const body = Buffer.from(await response.arrayBuffer());
    assert.equal(sha256(body), expected, url + ' SHA-256 mismatch');
    return { body, contentType: response.headers.get('content-type') };
}

export async function fetchSharedCss() {
    const { body } = await fetchResource(sharedFrameUrl);
    // The pinned full-page response wraps the authored stylesheet in a srcdoc attribute.
    const frame = body.toString('utf8').match(/srcdoc="([^"]+)"/)?.[1];
    const css = frame?.match(/<style>([\s\S]*?)<\/style>/)?.[1];
    assert(css, 'Shared Pen stylesheet is missing from the renderer');
    return css.replace(/&(quot|amp);/g, (_, name) => name === 'quot' ? '"' : '&');
}

async function prepareAssets(tools, output) {
    const require = createRequire(resolve(tools, 'package.json'));
    assert.equal(require('wawoff2/package.json').version, '2.0.1');
    const { decompress } = require('wawoff2');
    const fonts = resolve(output, 'fonts');
    await mkdir(fonts, { recursive: true });

    const fontUrls = Object.keys(pins).filter((url) => url.endsWith('.woff2'));
    const [normalize, shared, images, fontFiles] = await Promise.all([
        fetchResource(normalizeUrl),
        fetchSharedCss(),
        Promise.all(imageUrls.map(fetchResource)),
        Promise.all(fontUrls.map(fetchResource)),
    ]);
    await writeFile(resolve(output, 'linked.css'), normalize.body.toString('utf8') + '\n' + shared);
    for (const [index, url] of imageUrls.entries()) {
        await writeFile(resolve(output, basename(url)), images[index].body);
    }
    for (const [index, url] of fontUrls.entries()) {
        await writeFile(resolve(fonts, basename(url, '.woff2') + '.ttf'), await decompress(fontFiles[index].body));
    }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
    const [tools, output] = process.argv.slice(2);
    assert(process.argv.length === 4, 'Usage: node assets.mjs <WOFF2 tools directory> <output directory>');
    await prepareAssets(tools, output);
}
