# Dicta

Aplicativo Windows de ditado com Tauri 2, Rust e React. O backend local captura áudio, persiste sessões em SQLite e chama a API OpenAI diretamente. Não há servidor próprio intermediário.

Versão: **0.5.15**. A interface foi reorganizada para priorizar a prévia, com histórico e fila compactos. O aceite de colagem entre aplicativos, hibernação e qualidade de fala real continua pendente; consulte [o change OpenSpec](openspec/changes/review-dicta-reliability-and-streaming/tasks.md).

## Ditado

Em Configurações, escolha o modelo de transcrição: Whisper ou GPT-Transcribe. O padrão permanece Whisper até a avaliação com fala real.

A opção **Transcrever enquanto gravo** começa ativada em perfis sem essa preferência salva. Uma escolha anterior é preservada. Quando ativada:

1. Após o alvo de 10, 20 ou 30 segundos, o Dicta procura uma pausa acústica de 300, 500 ou 700 ms.
2. O trecho é salvo localmente e enviado, com até duas requisições simultâneas. A captura continua.
3. Sem pausa, o limite é o alvo mais 10 segundos. Esse corte usa 500 ms de sobreposição para proteger a borda.
4. Ao parar, a cauda é enviada imediatamente. O backend reúne os resultados na ordem, processa o comando opcional e tenta colar o texto inteiro uma vez.

Pausa acústica não garante fim de frase ou palavra. A reconciliação das bordas ainda exige avaliação com nomes, números e repetições reais. Com a opção desligada, a gravação inteira é enviada depois de parar. O limite de gravação é de seis minutos.

Para comandos, estão disponíveis GPT-6.1 Sol e GPT-6 Luna. Preferências antigas de GPT-5.4/GPT-4o migram para Sol; GPT-4o-mini migra para Luna, inclusive em pendências. São modelos de texto, separados do ASR. Busca na web e modo de jogo começam ativados quando não há preferência salva. Uma escolha explícita anterior é preservada. A rota Realtime antiga foi retirada; esta versão usa arquivos inteiros ou segmentos.

## Atalhos

| Atalho | Ação |
|---|---|
| Ctrl+Espaço | Iniciar/parar ditado |
| Ctrl+Shift+Espaço | Iniciar/parar com o modelo de comando salvo |
| Ctrl+Alt+Espaço | Iniciar/parar com GPT-6.1 Sol |
| Alt+Shift+Z | Tentar colar o último resultado salvo |
| Ctrl+B | Abrir comando por texto/imagem |
| Ctrl+Alt+S | Ativar/desativar leitura por voz |
| Alt+Shift+S | Interromper leitura por voz |

O modo de jogo pode bloquear esses atalhos. Conflitos de registro aparecem na janela principal e no log. Fechar a janela minimiza para o tray; **Sair** encerra o processo.

## Colagem e recuperação

Gravações, comandos e Alt+Shift+Z usam a mesma rotina serial de entrega. Ela aguarda a liberação dos modificadores, verifica o destino e preserva formatos restauráveis do clipboard. Se o foco mudou, a sessão foi bloqueada ou o formato original não pode ser preservado, o texto permanece no histórico para recuperação explícita.

“Atalho enviado” significa que o Windows recebeu a sequência de entrada. O Dicta não consegue confirmar universalmente que outro aplicativo consumiu a colagem. Não há repetição automática de uma tentativa ambígua.

Pendências aparecem na fila. **Recuperar** conclui o processamento e salva o texto, sem colá-lo automaticamente. Cancelar interrompe o processamento e preserva a sessão na fila; **Descartar** remove seu áudio pendente. Captura com perda de áudio é marcada como incompleta e exige revisão. A ação **Recuperar sessão e colagem** no tray interrompe recursos transitórios e invalida o destino antigo; não cola texto sozinha.

## Interface e custos

O início mostra a prévia e os controles de gravação. Histórico e fila usam linhas expansíveis. As preferências, os atalhos e a ajuda ficam em Ajustes. A janela ocupa a altura disponível; somente o conteúdo que precisa de mais espaço rola.

**Uso** registra cada tentativa à API: transcrição, comandos e leitura por voz. Inclui tokens de entrada (com contexto/imagens), cache, gravações de cache, saída, busca, duração de áudio e caracteres de voz. Raciocínio já está incluído na saída e não é cobrado duas vezes. Tentativas e sobreposições de áudio são contabilizadas individualmente.

Os valores são estimativas em USD pelas tarifas padrão de 17/10/2026, com precisão de bilionésimos no banco. A aplicação solicita processamento Standard. Chamadas canceladas, sem resposta ou com uso insuficiente ficam com custo desconhecido. Registros antigos não têm uso completo e não entram na soma nova. A fatura da OpenAI continua sendo a referência da cobrança.

Fontes: [preços](https://developers.openai.com/api/docs/pricing), [GPT-6.1 Sol](https://developers.openai.com/api/docs/models/gpt-6.1-sol), [GPT-6 Luna](https://developers.openai.com/api/docs/models/gpt-6-luna), [Whisper](https://developers.openai.com/api/docs/models/whisper-1), [GPT-Transcribe](https://developers.openai.com/api/docs/models/gpt-transcribe), [TTS](https://developers.openai.com/api/docs/models/tts-1).

## Desenvolvimento e testes

Requer Windows, WebView2, Node.js 22+, Rust estável e as ferramentas de compilação C++ para Tauri.

```powershell
rtk npm ci
rtk npm test
rtk npm run build
rtk cargo test --manifest-path src-tauri/Cargo.toml --locked
rtk cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
rtk cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --locked
```

Para desenvolvimento com Vite: `rtk npm run tauri dev`. O perfil de debug padrão é `%LOCALAPPDATA%\com.dicta.app-dev`, separado do perfil instalado. Para testar com a versão instalada aberta, use os atalhos isolados abaixo ou `DICTA_DISABLE_HOTKEYS=1`, evitando conflitos.

Para produzir um executável de teste com o frontend incorporado, sem instalar ou publicar:

```powershell
rtk npm run tauri build -- --debug --no-bundle
```

O resultado é `src-tauri\target\debug\dicta.exe`. Para um teste com áudio sintético e perfil dedicado:

```powershell
rtk proxy powershell.exe -NoProfile -File scripts/Generate-TestAudio.ps1 -OutputPath C:\Temp\dicta-test.wav
rtk proxy powershell.exe -NoProfile -File scripts/Start-IsolatedTest.ps1 -ProfilePath C:\Temp\dicta-test-profile -AudioPath C:\Temp\dicta-test.wav
```

Esse launcher abre a janela de teste e registra apenas **Ctrl+Alt+Shift+Espaço**. A captura usa o WAV em tempo real, sem microfone. As chamadas de transcrição continuam reais e podem gerar cobrança. Áudio sintético testa o contrato; não determina qualidade de transcrição. Essas opções de fixture existem somente em builds de debug.

## Dados, chave e diagnóstico

O perfil de produção é `%LOCALAPPDATA%\com.dicta.app`. Contém `dicta.db`, sessões pendentes e logs. `DICTA_DATA_DIR` permite selecionar outro perfil. Não aponte um build experimental para o perfil instalado.

Defina `OPENAI_API_KEY` no ambiente ou em `.env` no perfil. Debug pode consultar o `.env` do perfil instalado e, depois, o do checkout. Nunca comite a chave. Esta entrega mantém o mecanismo de credenciais existente; a migração para Windows Credential Manager continua pendente.

O SQLite contém o histórico e os dados para recuperar sessões. A partir da versão 0.5.15, ditados concluídos e recuperados mantêm o áudio contínuo local, sem as cópias de cada trecho. O aplicativo não criptografa esses arquivos. Em **Histórico → Áudio**, ouça o original ou use **Salvar WAV** para criar uma cópia em Downloads. A cópia fica fora da limpeza automática. A reprodução e a exportação são locais.

A fila e o histórico compartilham 200 MB (200.000.000 bytes, somando PCM e WAV). Ao abrir o Dicta e ao finalizar gravações ou recuperações, o aplicativo remove os áudios mais antigos por inteiro até respeitar esse limite. O texto e as prévias disponíveis permanecem no histórico. Durante a captura, o uso pode passar temporariamente desse limite. Descartar uma pendência remove o áudio dela. Gravações já apagadas pelas versões anteriores não podem ser recuperadas pelo aplicativo.

Ajustes exibe a versão instalada, o status e a ação **Verificar atualizações**. A instalação continua automática após o término das tarefas. O primeiro aviso da versão instalada permanece até ser dispensado. Não envie esses arquivos como diagnóstico sem revisar seu conteúdo.

`runtime.jsonl` tem rotação e registra identificação do build, estados, índices dos trechos, tempos, status da API e entrega. Não registra texto ditado, áudio, conteúdo do clipboard, chave ou título de janela. O build também aparece na interface.

## Atualização e rollback

A CI de push/PR compila o frontend, executa testes e verifica Rust. Publicação continua separada. Antes de atualizar o instalado, concluir o [test-plan](openspec/changes/review-dicta-reliability-and-streaming/test-plan.md), encerrar o aplicativo e fazer backup do perfil completo. O schema novo é 5. A atualização preserva histórico, configurações e pendências do schema 4. Para voltar a uma versão anterior, preservar o perfil atual e restaurar a cópia anterior; não forçar downgrade do banco nem apagar pendências.

Testes que suspendam ou hibernem o computador são manuais e coordenados. Devem respeitar as instruções do host para encerrar o Docker com segurança antes da mudança de energia.
