// Writes src/design-tokens.css and the manifest of the installed Web App from vertrag/design-tokens.json. With --check it
// only checks that both are up to date.
import { readFileSync, writeFileSync } from 'node:fs';

const { color, font } = JSON.parse(readFileSync(new URL('../../vertrag/design-tokens.json', import.meta.url), 'utf8'));

const property = (prefix, name) => `--${prefix}-${name.replace(/[A-Z]/g, (letter) => `-${letter.toLowerCase()}`)}`;
const tokens = (group) => Object.entries(group).filter(([name]) => !name.startsWith('$'));
const css = [
  '/* Generated from vertrag/design-tokens.json by scripts/tokens.mjs. Do not edit. */',
  ':root {',
  ...tokens(color.light).map(([name, { $value }]) => `  ${property('color', name)}: light-dark(${$value}, ${color.dark[name].$value});`),
  ...tokens(font).map(([name, { $value }]) => `  ${property('font', name)}: ${$value};`),
  '}',
  '',
].join('\n');

const icon = (file, size, purpose) => ({ src: file, sizes: `${size}x${size}`, type: 'image/png', purpose });
const manifest = {
  id: '/app/',
  name: 'MHC Private Cloud',
  short_name: 'Private Cloud',
  start_url: '/app/',
  scope: '/app/',
  display: 'standalone',
  theme_color: color.light.primary.$value,
  background_color: color.light.background.$value,
  icons: [
    icon('icon-192.png', 192, 'any'),
    icon('icon-512.png', 512, 'any'),
    icon('icon-maskable-192.png', 192, 'maskable'),
    icon('icon-maskable-512.png', 512, 'maskable'),
  ],
};

const outputs = { 'src/design-tokens.css': css, 'public/manifest.webmanifest': `${JSON.stringify(manifest, null, 2)}\n` };
for (const [file, content] of Object.entries(outputs)) {
  const output = new URL(`../${file}`, import.meta.url);
  if (process.argv[2] !== '--check') {
    writeFileSync(output, content);
  } else if (readFileSync(output, 'utf8') !== content) {
    console.error(`ERROR: ${file} is not generated from vertrag/design-tokens.json; run node web/scripts/tokens.mjs`);
    process.exit(1);
  }
}
