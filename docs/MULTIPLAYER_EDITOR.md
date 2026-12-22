# Multiplayer and World Editor Architecture (Design)

Status: **design only — not implemented.** No networking, serialization or
editor crates are added yet, and the shipped build stays offline with no
Android permissions. This document is the agreed starting point for the
milestones at the end; implementation needs a separate go-ahead.

## Goals and non-goals

Goals:

- Add optional host-authoritative multiplayer for small sessions (2–8 players)
  on top of the existing offline single-player game, without changing the
  single-player feel.
- Add an offline world editor that can place/move/rotate/scale/delete bundled
  assets, undo/redo, and save/load worlds locally; the same edit format is
  reused for networked edits.
- Keep the offline path the default: no account system, no downloads of game
  or executable content, no Mojang files, and the game remains playable
  without any network or permission.
- Android remains a first-class target (arm64-v8a, API 31+, landscape).

Non-goals for the first iteration:

- Peer-to-peer or serverless full-mesh networking, matchmaking, dedicated
  cloud hosting, accounts, purchases or telemetry.
- Downloading assets, code or scripts from other players. World files and
  network messages reference only compiled-in asset keys.
- Deterministic lockstep simulation. Physics remains host-authoritative with
  state replication.
- User-generated asset import (custom models/textures) on Android or desktop.

## Current baseline

- Single Bevy 0.20.1 + Avian3D 0.8.0 process. Worlds are built-in templates
  (`TemplateId::{Baseplate, Forest, Obby}`) registered in `TemplateRegistry`;
  `LoadTemplate` despawns every `TemplateEntity`, spawns the new world and
  teleports the player. Physics roots are top-level entities with colliders.
- Input is already unified into `PlayerInput` per frame, and movement uses
  velocity control on a dynamic body.
- The Android manifest declares no permissions and the app makes no network
  requests. Multiplayer sockets will require the Android `INTERNET`
  permission; see Open Questions for how to preserve the offline posture.

## World model and serialization

Separate immutable template definitions from editable instance data:

```text
WorldDoc {
  schema: u16,              // format version, bumped on breaking changes
  revision: u64,            // host-authoritative edit counter
  template: TemplateId,     // base generator to instantiate
  objects: Vec<WorldObject>,
}

WorldObject {
  net_id: NetId(u64),       // host-assigned stable id, unique per session
  asset: AssetKey,          // index into the compiled AssetCatalog
  name: String,             // display label, length-capped
  transform: Transform,     // finite f32 TRS, validated
  physics: PhysicsKind,     // None | Cuboid(half_extents) | TemplateDefault
  props: PropMap,           // small typed key/value bag (color, solid, ...)
}
```

- `AssetKey` is a `u16`/enum entry in a static `AssetCatalog` (grass floor,
  baseplate, tree/rock/barrel/bench meshes, future prop meshes). Network and
  save formats carry keys, never file paths or URLs, so clients cannot make
  the game load arbitrary files.
- `NetId` is a session-scoped `u64` allocated by the host. Each peer keeps an
  `NetId -> Entity` map; ECS `Entity` ids never cross the wire.
- Built-in templates become deterministic `WorldDoc` generators (their
  placements keep the existing fixed-seed LCG). `TemplateRegistry` remains the
  menu metadata source; a loaded template starts from its generator output,
  and edits layer on top as `WorldOp`s.
- Serialization:
  - Save files: versioned JSON (serde) written atomically (temp file +
    rename) under the app data directory (`saves/worlds/<name>.json`).
  - Network edits: compact binary encoding (postcard or equivalent) of the
    same types.
  - Parsing is treated as untrusted input: enforce file/message size caps,
    reject non-finite transforms, unknown asset keys, duplicate `NetId`s and
    object counts above a fixed limit. Unknown `schema` versions are rejected
    or migrated explicitly.
- The world document is the single source of truth for editable state; ECS
  entities are spawned/synced from it. Chat and transient effects stay out of
  `WorldDoc`.

## Multiplayer topology

- **Host-authoritative star**: one player hosts (listen server in-process) or,
  later, a headless dedicated server binary reuses the same Rust core. Clients
  connect to the host; hosts own the authoritative world, physics, health,
  scoring and `NetId` allocation.
- **Transport abstraction**: `trait NetTransport` exposing reliable-ordered
  and unreliable-sequenced message channels. First target is QUIC/UDP (Rust
  implementation) or, if that proves too heavy for Android, a minimal
  encrypted message layer; no plaintext internet protocol, no custom crypto.
  The transport is swappable so tests use an in-memory transport that can
  inject latency, reordering and loss.
- **Channels**:
  - Reliable ordered: handshake, join/leave, world snapshots and edits, chat,
    template switches, commands.
  - Unreliable sequenced: client input frames and host transform snapshots
    (newer sequence supersedes older).
- **Handshake**: protocol version, schema version, template/content-catalog
  hash, requested display name and session password (if the host set one).
  Mismatches are rejected with a readable reason. Session limits: at most 8
  peers, bounded message sizes, timeouts on idle/unresponsive peers.
- **Ticking**:
  - Host simulation fixed at 30 Hz; snapshots at 15–20 Hz using dirty tracking
    and delta encoding against the last acknowledged baseline.
  - Clients send `InputFrame { seq, ack_tick, PlayerInput }` at 30 Hz.
  - Host replies with `Snapshot { server_tick, acked_input_seq, local_state,
    remote_players, object_deltas, events }`.
- **Client prediction and reconciliation**:
  - The local player applies its own input immediately using the existing
    movement code, stores unacknowledged inputs, and on `acked_input_seq`
    re-simulates from the authoritative state to the latest tick (snap if the
    error exceeds a threshold, otherwise smoothly correct the visual).
  - Remote players and host-driven props are interpolated (about 100–150 ms
    buffer) using velocity/extrapolation capped to avoid rubber-banding.
  - Owned rigid bodies the client may predict are limited to the player
    controller; all other physics (props, collisions, obby pads/checkpoints,
    health, respawns) is host-only and replicated as state/events.

## Host authority and abuse limits

The host never trusts client messages:

- Movement/inputs are range-checked (`PlayerInput` axes clamped, jump edge
  only, sensitivity handled locally) and remote players cannot teleport.
- Every world edit is re-validated on the host (asset exists in catalog,
  finite transform, within world bounds, edit permission, entity/object cap).
  Edits are atomic per request: either all ops apply or none.
- Rate limits per peer for inputs, chat (line length and frequency), edit
  requests and template switches. Unknown message types or oversize frames
  close the connection.
- Chat text is plain text (no markup/commands), length-capped and sanitized
  before display.
- No peer can request an asset load, file write, or code execution. World
  saving is a local host/single-player action only.
- Malformed packets must fail parsing without panicking. Fuzz tests cover
  decoders.

## World editor

Editor mode is entered from the pause menu (`Edit World` on the Play tab or a
dedicated tab) for single-player or the host. `AppState::Editing` pauses
virtual time like `Paused`, keeps `DespawnOnExit`-style ownership of its UI
and unpauses simulation when exited.

- **Interaction**:
  - Select objects by tapping/clicking (UI button or 3D raycast against
    colliders/meshes). Selection outline + framing on the selected object.
  - Tools: Select, Move (drag on ground plane or axis handles), Rotate in 15°
    increments, Scale uniformly with limits, Place from the catalog panel,
    Delete, Duplicate.
  - Touch-first controls: a bottom tool strip, compact side panels for
    catalog/properties, large hit targets, all fitting short landscape screens
    using the same compact layout rules as the pause menu.
- **Local architecture**:
  - `EditSession` resource: active tool, selection (`Option<NetId>`), drag
    state, snapping settings, permission role.
  - `WorldOp` is the only mutation primitive:
    `Spawn { object } | Despawn { net_id } | SetTransform { net_id, .. } |
    SetProp { net_id, key, value } | SetName { .. } | Batch(Vec<WorldOp>)`.
    A small `apply_op` function updates `WorldDoc` and marks affected ECS
    entities dirty.
  - `CommandHistory` holds bounded undo/redo stacks of applied (and inverse)
    op batches. Undo/redo is disabled while a networked peer is not
    authoritative; in host/single-player mode it issues the inverse ops
    through the same validation path so history and replication stay
    consistent.
  - Drag previews mutate only a temporary visual entity; on release a single
    validated op is committed, so a failed/cancelled drag leaves `WorldDoc`
    unchanged.
  - Save / Load / New from template / Reset to template are explicit actions;
    saving captures the current `WorldDoc` (host/single-player only).
- **Networked editing**:
  - `EditRequest { req_id, expected_revision, ops }` from a peer with edit
    permission; host validates against `expected_revision`, applies atomically
    and bumps `revision`, then broadcasts `EditApplied { req_id, revision,
    ops }` (or `EditRejected { req_id, reason }`). Host's own edits broadcast
    the same `EditApplied` form.
  - Clients show a local preview, then reconcile with the authoritative
    broadcast. A rejected request rolls the preview back and surfaces the
    reason in chat/UI.
  - Initial policy: single-player and host have edit permission; connected
    clients start read-only until the host grants edit permission per player
    (toggle in the player list).

## Module plan (when implementation is approved)

Keep networking and editing out of the simulation hot paths and behind small
modules, mirroring the existing layout:

```text
src/world/      WorldDoc, WorldObject, AssetCatalog, WorldOp/apply_op, validation
src/net/        NetTransport trait, protocol messages/encoding, host, client,
                prediction/reconciliation, replication, in-memory test transport
src/editor/     EditSession, tools, CommandHistory, gizmo/selection rendering,
                editor UI and save/load
```

`templates/` builds `WorldDoc`s from built-in generators; `player/` exposes
movement and respawn as reusable functions for client prediction; `ui/` hosts
lobby/join/editor panels. New dependencies would be feature-gated behind a
Cargo feature where possible so the offline binary stays lean.

## Milestones

- **M0 — World document and catalog**: extract `WorldDoc`, `AssetCatalog`,
  `WorldOp` + pure `apply_op`/validation, JSON round-trip and migration tests.
  Built-in templates generate identical worlds to today.
- **M1 — Offline editor**: `AppState::Editing`, selection/tools/gizmo, undo/
  redo, save/load/reset, touch-first UI, tests for ops/history/validation.
  No permissions or network code required.
- **M2 — Transport and protocol**: `NetTransport` trait, binary protocol
  encode/decode with fuzz/property tests, in-memory transport, handshake and
  session limits.
- **M3 — Host-authoritative play**: listen-host and join flow (LAN/direct
  address), player join/leave, movement prediction/interpolation, chat,
  template/world sync. Adds Android network permission in the appropriate
  build configuration (see Open Questions).
- **M4 — Networked editing**: edit permissions, atomic revision-checked edit
  requests, rollback on rejection, host-authoritative props/checkpoints.
- **M5 — Hardening**: rate limits, fuzzing, long-session soak tests, optional
  headless dedicated server binary reusing the same core.

Each milestone must keep the host and `aarch64-linux-android` clippy passes and
CI tests green, and must not regress single-player startup, offline behavior,
or the no-permission posture of the single-player build.

## Open questions (need user approval before implementation)

1. Android networking permission: add `INTERNET` to the single APK when
   multiplayer ships, or publish a separate "online" flavor/APK so the
   standard offline build keeps zero permissions? (Recommended: separate
   flavor or explicit opt-in build once networking exists.)
2. Maximum session size and whether a dedicated server binary is wanted.
3. Whether connected clients may edit worlds (default above: read-only until
   the host grants permission).
4. Target transport: QUIC (encrypted UDP, heavier dependency) versus a simpler
   LAN-first encrypted layer; and whether internet play via port forwarding is
   a first-iteration goal or LAN/direct-IP only.
5. Editor scope: bundled assets only (this design) — confirm no custom
   model/texture import is planned.
