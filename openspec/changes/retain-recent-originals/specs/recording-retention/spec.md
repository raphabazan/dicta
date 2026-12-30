## ADDED Requirements
### Requirement: Shared recording storage
Dicta SHALL retain recent successful and recovered recordings with pending audio in the same 200000000 byte budget, evicting oldest recordings first.

#### Scenario: Successful dictation
- **WHEN** delivery finishes
- **THEN** retain the continuous PCM and remove redundant segment WAVs

#### Scenario: Storage pressure
- **WHEN** a completed recording ages out
- **THEN** preserve its history and ready state without creating a retry item

### Requirement: History recording access
Dicta SHALL let users listen to and export retained audio locally by history entry.

#### Scenario: Local playback and export
- **WHEN** an original exists
- **THEN** return a mono WAV with the original sample rate, order and final samples without a provider request

#### Scenario: Audio unavailable
- **WHEN** no original is present
- **THEN** keep the text accessible and hide audio controls
