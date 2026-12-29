## ADDED Requirements
### Requirement: Bounded pending audio
Dicta SHALL limit managed pending recordings to 200000000 bytes after startup and after recording or recovery, expiring the oldest whole sessions first.

#### Scenario: Over budget
- **WHEN** unclaimed pending audio exceeds the limit
- **THEN** save available previews without replacing history and remove expired items from retry before removing their audio

#### Scenario: Protected data
- **WHEN** cleanup encounters active work, exports or a text-only request
- **THEN** leave them untouched

### Requirement: Installed version
Dicta SHALL display the installed version and expose a manual update check without interrupting dictation.

#### Scenario: Background update
- **WHEN** a new version starts
- **THEN** the user can see the new version and inspect update status in Settings
