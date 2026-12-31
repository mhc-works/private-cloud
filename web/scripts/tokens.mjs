// Writes src/design-tokens.css from vertrag/design-tokens.json. With --check it only checks that the file is up to date.
import { readFileSync, writeFileSync } from 'node:fs';

const output = new URL('../src/design-tokens.css', import.meta.url);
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

if (process.argv[2] !== '--check') {
  writeFileSync(output, css);
} else if (readFileSync(output, 'utf8') !== css) {
  console.error('ERROR: src/design-tokens.css is not generated from vertrag/design-tokens.json; run node web/scripts/tokens.mjs');
  process.exit(1);
}
