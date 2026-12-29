import { readFileSync } from 'node:fs';
import test from 'node:test';
import assert from 'node:assert/strict';
import ts from 'typescript';

const code = ts.transpileModule(readFileSync(new URL('../src/updates.ts', import.meta.url), 'utf8'), {
  compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 },
}).outputText;
const { updateMessage, updateSummary } = await import('data:text/javascript;base64,' + Buffer.from(code).toString('base64'));

test('settings show the verification time without a recurring home banner', () => {
  const current = { phase: 'current', at: new Date(2026, 4, 3, 11, 23).getTime() };
  assert.match(updateSummary(current), /11:23/);
  assert.equal(updateMessage(current), '');
  assert.match(updateSummary({ phase: 'checking' }), /Verificando/);
  assert.match(updateSummary({ phase: 'waiting', version: '1.2.3' }), /1\.2\.3/);
});
