import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';

const retired = /(?:^|[^a-z\d])(?:chatgpt-4o-latest|gpt-4o|gpt-4[.]1|gpt-4-turbo|whisper-1|tts-1)(?![a-z\d])/i;
const legacyMedia = /(?:^|[^a-z\d])gpt-(?:audio|realtime)(?:-mini)?(?:-\d{4}-\d{2}-\d{2})?(?![a-z\d_.-])/i;
const retiredRoute = /\/v1\/(?:assistants|threads|audio\/speech)\b/i;

// Preserve legacy preference conversion, historical pricing, and local test
// data. No exception covers an entire runtime file or a provider request.
const compatibility = {
  'src-tauri/src/models.rs': [
    '"whisper-1" | "gpt-transcribe" => Some(FILE_TRANSCRIPTION),',
    '"gpt-5.4" | "gpt-4o" => DEFAULT_COMMAND,',
    '"gpt-4o-mini" => LIGHT_COMMAND,',
    'super::transcription_model("whisper-1"),',
    'assert_eq!(super::normalize("gpt-4o-mini"), "gpt-6-luna");',
  ],
  'src-tauri/src/usage.rs': [
    '"whisper-1" => 100,',
    'if (200..300).contains(&row.status) && row.model == "tts-1" {',
    'record("whisper-1", "asr", 200, None, None),',
    'speech(record("tts-1", "tts", 200, None, None), "Olá 🎙").cost_nanos,',
  ],
  'src-tauri/src/db.rs': [
    '.save_result_once("session-1", "novo", None, "gpt-4o-mini", "prompt")',
    'db.save_result_once("session-1", text, Some(262820), "whisper-1", mode)',
  ],
  'src-tauri/src/dictation.rs': [
    'fallback_model(&Err("empty_transcription".into()), "whisper-1"),',
    'assert_eq!(fallback_model(&Err(code.into()), "whisper-1"), None);',
    'assert_eq!(fallback_model(&Ok(String::new()), "whisper-1"), None);',
  ],
  'src/format.ts': [
    '"whisper-1": "Whisper",',
    '"tts-1": "Leitura por voz",',
  ],
  'src/preview.ts': [
    'model: i % 2 ? "gpt-6.1-sol" : "whisper-1",',
    'model: "whisper-1",',
  ],
};

function runtimePath(file) {
  return !/^(?:docs|openspec)\//.test(file) &&
    !/\.(?:test|spec)\.[^/]+$|(?:^|\/)(?:Cargo.lock|package-lock.json)$/.test(file) &&
    /\.(?:rs|[cm]?[jt]sx?|ya?ml|json|sql|ps1|sh|toml)$|(?:^|\/)(?:Dockerfile|\.env)(?:[.-][^/]+)?$/i.test(file);
}

function violations(file, contents) {
  const permitted = new Set(compatibility[file] ?? []);
  return contents.split(/\r?\n/).flatMap((line, index) => {
    if (!retired.test(line) && !legacyMedia.test(line) && !retiredRoute.test(line)) return [];
    return permitted.delete(line.trim()) ? [] : [index + 1];
  });
}

test('Dicta runtime and executable examples do not reintroduce retired model routes', () => {
  const root = fileURLToPath(new URL('../', import.meta.url));
  const files = execFileSync('git', ['ls-files', '-z'], { cwd: root, encoding: 'utf8' })
    .split('\0').filter(runtimePath);
  const invalid = files.flatMap(file =>
    violations(file, readFileSync(join(root, file), 'utf8'))
      .map(line => file + ':' + line));
  assert.deepEqual(invalid, [], 'Unexpected retired model references (file and line)');
});

test('source policy rejects retired smoke requests and retains historical accounting', () => {
  assert.deepEqual(violations('src-tauri/examples/api_smoke.rs', 'let model = "whisper-1";'), [1]);
  assert.deepEqual(violations('src-tauri/src/openai.rs', '.post("https://api.openai.com/v1/audio/speech")'), [1]);
  assert.deepEqual(violations('.env.example', 'VOICE_MODEL=gpt-realtime-mini-2025-12-15'), [1]);
  assert.deepEqual(violations('.env.example', 'VOICE_MODEL=gpt-realtime-2.1-mini'), []);
  const legacyPrice = 'if (200..300).contains(&row.status) && row.model == "tts-1" {';
  assert.deepEqual(violations('src-tauri/src/usage.rs', legacyPrice + '\n' + legacyPrice), [2]);
});
