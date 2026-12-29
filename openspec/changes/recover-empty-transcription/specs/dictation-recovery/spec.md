## ADDED Requirements

### Requirement: Recover a valid recording after an empty segment response
The application SHALL distinguish digital silence from a provider returning an explicitly empty text field on non-silent input.

#### Scenario: Empty final response with earlier successful segments
- **WHEN** a segment with appreciable signal receives an empty transcription
- **THEN** retry only that segment once without the hint, and deliver the assembled text through the normal finalization path if it succeeds.

#### Scenario: An unresolved segment remains
- **WHEN** a second attempt does not yield text
- **THEN** retain all recognized segments in order. For a segmented recording, retry the whole PCM journal once when possible, except on interruption or permanent provider errors. Accept a nonempty result only if it covers the known speech in order.

#### Scenario: A gap remains after retry
- **WHEN** the whole recording cannot be recovered or omits known speech
- **THEN** preserve audio for recovery and mark each gap in the preview. Save all available text as partial history in transcription-only mode and attempt one paste at the original destination. Retrying from the queue updates the same history entry without pasting again. Interrupted sessions and command mode must not paste a partial result.

#### Scenario: Empty response on a final segment at the microphone noise floor
- **WHEN** the provider returns a valid empty text for a stop or recovery tail whose new PCM16 samples have peak amplitude at most 16 and RMS at most 2
- **THEN** complete the tail without adding words or blocking earlier segments. Transport errors and malformed responses remain recoverable.

#### Scenario: Silence after an already transcribed segment
- **WHEN** new samples after the overlap contain only digital silence within one PCM16 step
- **THEN** omit those samples from ASR, retain earlier text and leave the previous paste result untouched if the entire recording is silent.
