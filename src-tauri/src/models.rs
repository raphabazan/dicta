pub const POLICY_REVISION: &str = "dicta-openai-2026-12-21.1";
pub const DEFAULT_COMMAND: &str = "gpt-6.1-sol";
pub const LIGHT_COMMAND: &str = "gpt-6-luna";
pub const FILE_TRANSCRIPTION: &str = "gpt-transcribe";
pub const SPEECH: &str = "gpt-realtime-2.1-mini";
pub const COMMAND_ENDPOINT: &str = "https://api.openai.com/v1/responses";
pub const TRANSCRIPTION_ENDPOINT: &str = "https://api.openai.com/v1/audio/transcriptions";
pub const SPEECH_ENDPOINT: &str = "wss://api.openai.com/v1/realtime";

pub fn transcription_model(model: &str) -> Option<&'static str> {
    match model {
        "whisper-1" | "gpt-transcribe" => Some(FILE_TRANSCRIPTION),
        _ => None,
    }
}

pub fn normalize(model: &str) -> &str {
    match model {
        "gpt-5.4" | "gpt-4o" => DEFAULT_COMMAND,
        "gpt-4o-mini" => LIGHT_COMMAND,
        "gpt-6.1-sol" | "gpt-6-luna" => model,
        _ => "transcribe-only",
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn restores_saved_whisper_jobs_using_the_supported_transcription_route() {
        assert_eq!(
            super::transcription_model("whisper-1"),
            Some("gpt-transcribe")
        );
        assert_eq!(
            super::transcription_model("gpt-transcribe"),
            Some("gpt-transcribe")
        );
        assert_eq!(super::transcription_model("unknown"), None);
    }

    #[test]
    fn migrates_each_command_tier_without_changing_dictation() {
        assert_eq!(super::normalize("gpt-5.4"), "gpt-6.1-sol");
        assert_eq!(super::normalize("gpt-4o-mini"), "gpt-6-luna");
        assert_eq!(super::normalize("transcribe-only"), "transcribe-only");
        assert_eq!(super::normalize("unknown"), "transcribe-only");
    }
}
