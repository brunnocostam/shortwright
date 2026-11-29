# Shortwright — Architecture

> Local-first desktop tool that helps creators produce narrated short-form videos
> (YouTube Shorts) with a human approving every step.

This document describes the system design: bounded contexts, domain model,
hexagonal boundaries, runtime topology, job processing and observability.
Diagrams use Mermaid and render natively on GitHub.

---

## 1. Goals and non-goals

**Goals**

- Turn an idea into a published Short with **two human approval gates**
  (script and preview). Nothing is published without explicit approval.
- **Niche-agnostic core.** Everything niche-specific (prompts, extra scenes,
  research sources) lives in declarative *niche packs*.
- **Local-first.** Runs entirely on the user's machine with the user's own
  credentials. No backend, no telemetry.
- **Deterministic rendering.** The LLM fills parameters of a fixed scene catalog;
  it never generates executable code.
- **Strong local observability.** Every failure must be diagnosable from local
  logs and job history.

**Non-goals (v1)**

- Windows/Linux builds (architecture keeps them possible).
- Fully unattended publishing (unaudited YouTube API projects upload as private).
- Plugin system with runtime code loading.
- Remote telemetry of any kind.

---

## 2. System context

```mermaid
flowchart LR
    user([Creator])
    phone([Creator on phone])

    subgraph mac[User's Mac]
        app[Shortwright.app]
    end

    claude[Claude Code CLI]
    tts[edge-tts]
    ffmpeg[ffmpeg]
    pexels[(Pexels API)]
    commons[(Wikimedia Commons)]
    wiki[(Wikipedia / Wikidata)]
    apifootball[(API-Football<br/>optional)]
    yt[(YouTube Data API)]
    tg[(Telegram Bot API)]

    user -->|approve script / preview| app
    phone <-->|approve via inline buttons| tg
    app <-->|long polling| tg
    app -->|claude -p| claude
    app --> tts
    app --> ffmpeg
    app --> pexels
    app --> commons
    app --> wiki
    app -.-> apifootball
    app -->|OAuth upload| yt
```

External programs (`claude`, `edge-tts`, `ffmpeg`, `node`) are **runtime
dependencies** checked by the setup screen, not bundled.

---

## 3. Runtime topology

```mermaid
flowchart TB
    subgraph app[Shortwright.app — Tauri v2]
        ui[UI<br/>React + TypeScript<br/>system WebView]
        subgraph core[Core — Rust]
            cmd[Tauri commands & events]
            appl[Application layer<br/>use cases]
            dom[Domain layer]
            adp[Adapters]
            jobs[Job runner]
            bot[Telegram poller]
        end
        db[(SQLite)]
        fs[(Media files<br/>Application Support)]
        kc[(macOS Keychain)]
    end
    sidecar[Renderer sidecar<br/>Node + Remotion]

    ui <-->|invoke / events| cmd
    cmd --> appl
    bot --> appl
    jobs --> appl
    appl --> dom
    appl --> adp
    adp --> db
    adp --> fs
    adp --> kc
    adp <-->|stdin/stdout JSON-lines| sidecar
```

- **UI** and **Remotion compositions** are two separate React trees. The UI never
  renders video; the sidecar never shows UI.
- The sidecar speaks a small **JSON-lines protocol** (render request in,
  progress/result/error events out), so it can be tested and replaced in isolation.
- The app keeps running in the **menu bar (tray)** when the window is closed so the
  job runner and Telegram poller stay alive.

---

## 4. Bounded contexts

```mermaid
flowchart LR
    subgraph ch[Channel Management]
        Channel
        NichePack[Niche Pack]
    end
    subgraph sc[Scripting]
        Idea
        Script
        Sources[Research sources]
    end
    subgraph pr[Production]
        Narration
        Footage
        Render
    end
    subgraph pu[Publishing]
        Upload
        Metadata
    end
    subgraph ap[Approval / Notification]
        Gate[Approval gates]
        Telegram
    end

    ch -->|channel config, pack| sc
    sc -->|approved script| pr
    pr -->|preview ready| ap
    ap -->|preview approved| pu
    sc -->|script ready| ap
```

| Context | Responsibility | Key ports |
|---|---|---|
| Channel Management | Channels, niche packs, voice, locale, credentials refs | `ChannelRepository`, `NichePackLoader`, `SecretStore` |
| Scripting | Idea backlog, script generation, fact sources | `ScriptWriter`, `ResearchSource` |
| Production | Narration, word timings, visuals, rendering | `Narrator`, `ImageSource`, `FootageSource`, `Renderer` |
| Publishing | Upload, metadata, attribution, AI-content disclosure | `Publisher` |
| Approval / Notification | Approval gates from desktop or Telegram | `Notifier` |

Contexts live as **modules inside one Rust crate family** (modular monolith).
They communicate through application services and domain events, not shared
mutable state.

---

## 5. Domain model

```mermaid
classDiagram
    class Channel {
        ChannelId id
        String name
        NichePackId niche
        Locale locale
        VoiceId voice
        PublisherAccountRef youtube
        Option~ChatId~ telegram
    }
    class Idea {
        IdeaId id
        ChannelId channel
        String title
        IdeaStatus status
        Fingerprint fingerprint
    }
    class Short {
        ShortId id
        ChannelId channel
        Option~IdeaId~ idea
        ShortState state
        Option~Script~ script
        Vec~ApprovalRecord~ approvals
    }
    class Script {
        String hook
        Vec~Scene~ scenes
        Vec~Source~ sources
        Metadata metadata
    }
    class Scene {
        SceneKind kind
        String narration
        SceneParams params
    }
    class Source {
        Url url
        String title
        DateTime accessedAt
    }

    Channel "1" --> "*" Idea
    Channel "1" --> "*" Short
    Idea "1" --> "0..1" Short
    Short "1" *-- "0..1" Script
    Script "1" *-- "1..*" Scene
    Script "1" *-- "1..*" Source
```

**Aggregates:** `Channel`, `Idea`, `Short`. Each is loaded and saved as a unit.

**Value objects (Rust newtypes):** `ChannelId`, `ShortId`, `Locale`, `VoiceId`,
`Url`, `Fingerprint`, `Duration`… They are validated when constructed, so an
invalid value can't exist.

**Key invariants (enforced in the domain, covered by unit tests):**

1. A script can't be approved without at least one `Source`.
2. A script must fit the target duration (e.g. ≤ 60 s of estimated narration).
3. Every scene kind must exist in the channel's scene catalog (core + niche pack).
4. A Short can't be published unless its current preview was approved.
5. Editing an approved script invalidates the downstream artifacts (narration,
   render, preview approval).
6. An idea whose fingerprint matches a done/discarded idea is flagged as a duplicate.

### 5.1 Short lifecycle

```mermaid
stateDiagram-v2
    [*] --> Draft
    Draft --> ScriptReady: script generated
    ScriptReady --> Draft: rejected / regenerate
    ScriptReady --> ScriptApproved: approve (needs sources)
    ScriptApproved --> Producing: start production
    Producing --> PreviewReady: render ok
    Producing --> ProductionFailed: step failed
    ProductionFailed --> Producing: retry step
    PreviewReady --> ScriptApproved: reject preview / edit
    PreviewReady --> PreviewApproved: approve
    PreviewApproved --> Uploading
    Uploading --> Published: upload ok (private)
    Uploading --> UploadFailed
    UploadFailed --> Uploading: retry (idempotent)
    Published --> [*]
```

The state is a Rust `enum` where **each variant carries only the data valid in
that state** (e.g. `PreviewReady { render: RenderRef }`). Illegal transitions
don't compile or return a typed `DomainError`.

---

## 6. Hexagonal architecture

```mermaid
flowchart LR
    subgraph driving[Driving adapters]
        tauri[Tauri commands]
        tgin[Telegram poller]
        runner[Job runner]
    end

    subgraph hex[Application + Domain]
        uc[Use cases<br/>GenerateIdeas · GenerateScript · ApproveScript<br/>StartProduction · ApprovePreview · Publish]
        domain[Domain<br/>aggregates · invariants · events]
        ports{{Ports — traits}}
    end

    subgraph driven[Driven adapters]
        claudecli[ClaudeCliScriptWriter]
        edge[EdgeTtsNarrator]
        pex[PexelsFootageSource]
        com[CommonsImageSource]
        wk[WikipediaResearch · WebSearch · ApiFootball]
        rem[RemotionRenderer]
        ytp[YouTubePublisher]
        tgo[TelegramNotifier]
        sql[SqliteRepositories]
        key[KeychainSecretStore]
    end

    tauri --> uc
    tgin --> uc
    runner --> uc
    uc --> domain
    uc --> ports
    ports -.implemented by.- claudecli & edge & pex & com & wk & rem & ytp & tgo & sql & key
```

Dependency rule: **domain ← application ← adapters/infrastructure**. The domain
crate doesn't depend on Tauri, SQLx, Tokio or HTTP clients.

### Proposed crate / package layout

```
apps/desktop/
  src/                    UI (React + TS)
  src-tauri/              Tauri shell: wiring, commands, tray
crates/
  domain/                 pure Rust: aggregates, value objects, invariants, events
  application/            use cases + port traits
  adapters/               driven adapters (sqlite, claude-cli, edge-tts, youtube…)
  scene-schema/           scene types (serde + schemars) → JSON Schema + TS
packages/
  renderer/               Remotion compositions + sidecar entrypoint
  scene-schema/           generated TS types (do not edit by hand)
niches/
  history-curiosities/    example niche pack shipped with the repo
```

---

## 7. Scene catalog and contract

```mermaid
flowchart LR
    rust[crates/scene-schema<br/>Rust types] -->|schemars| js[JSON Schema]
    rust -->|codegen| ts[packages/scene-schema<br/>TS types]
    js -->|output contract| claude[Claude CLI]
    js -->|validate| core[Core]
    ts --> ui[UI editor]
    ts --> rem[Remotion scenes]
```

- **Single source of truth:** scene definitions in Rust. The JSON Schema and TS
  types are generated, and CI fails if the generated files are stale.
- **Core scenes:** `TitleCard`, `Photo`, `Timeline`, `Quote`, `Scoreboard`.
- **Pack scenes:** declared by a niche pack (`scenes/` with a component + schema).
- **LLM output loop:** generate → validate against the schema → on failure,
  retry with the validation errors in the prompt (bounded attempts) → otherwise
  surface the error to the user.

### Niche pack (declarative)

```
niches/<name>/
  niche.toml     name, locale, default voice, enabled research sources, duration target
  prompts/       writer persona, story structure, tone, few-shot examples
  scenes/        Remotion components + their schemas
```

Packs are loaded from the **built-in** `niches/` folder and from the **user
folder** `~/Library/Application Support/Shortwright/niches/`. Private packs
never live in the repo.

---

## 8. Production pipeline and jobs

```mermaid
sequenceDiagram
    autonumber
    actor U as Creator
    participant UI
    participant App as Application
    participant Q as Job queue (SQLite)
    participant R as Job runner
    participant N as Narrator
    participant I as Image/Footage
    participant RD as Renderer sidecar
    participant T as Telegram

    U->>UI: Approve script
    UI->>App: ApproveScript
    App->>Q: enqueue Narrate, FetchVisuals, Render (deps)
    R->>Q: claim next job (lease)
    R->>N: synthesize(text, voice)
    N-->>R: audio + word timings
    R->>I: fetch per scene (Commons/Pexels)
    I-->>R: assets + attribution
    R->>RD: render(scene plan, assets, captions)
    RD-->>R: progress events…
    RD-->>R: mp4 path
    R->>App: ProductionCompleted
    App-->>UI: event: PreviewReady
    App-->>T: preview + Approve/Reject buttons
```

**Job properties**

- **Persisted** in SQLite (`jobs` table: id, kind, short_id, status, attempts,
  lease_until, last_error, timestamps). Survives restarts.
- **Leases:** a crashed run is detected by an expired lease, then retried or
  marked failed.
- **Idempotent steps:** outputs are addressed by content (e.g. a hash of
  narration text + voice), so re-running a step reuses valid artifacts.
- **Retry with exponential backoff and jitter** for transient errors (network,
  rate limits). Permanent errors (invalid credentials, schema violations)
  fail fast with an actionable message.
- **Upload idempotency:** the stored upload ID / idempotency key prevents
  double publishing on retry.
- **Quota awareness:** YouTube Data API quota is tracked locally; uploads are
  refused before hitting the daily limit.

---

## 9. Security and privacy

- Secrets (Pexels key, OAuth tokens, Telegram token, optional API keys) live in
  the **macOS Keychain**. Never in SQLite, config files or logs.
- Telegram bot accepts commands **only from allowlisted chat IDs**.
- LLM output is **data, never code**: validated JSON only.
- External processes are invoked with argument vectors (no shell string
  interpolation).
- **No telemetry.** Nothing leaves the machine except calls to services the
  user configured.
- "Remove all data" wipes the DB, media, logs and Keychain entries.

---

## 10. Observability (local only)

| Signal | Implementation |
|---|---|
| Structured logs | `tracing` + JSON file appender, daily rotation, in Application Support |
| Correlation | Every log line carries `short_id`, `job_id`, `step` spans |
| Job history | Per-job timeline in the UI: duration, attempts, error, retry button |
| Sidecar logs | Remotion stdout/stderr captured into the same log stream |
| Diagnostics | "Copy diagnostics": app/OS/dependency versions, recent errors, **secrets redacted** |
| Redaction | A redaction layer scrubs tokens/keys before anything is written |

---

## 11. Testing strategy (TDD)

```mermaid
flowchart TB
    e2e[Golden-frame tests<br/>Remotion scenes → reference PNGs]
    integ[Adapter integration tests<br/>real services, behind a flag, local only]
    app[Use-case tests<br/>fake ports, in-memory repos]
    dom[Domain unit tests<br/>state machine, invariants, value objects]
    dom --- app --- integ --- e2e
```

- Rust: `cargo nextest`. TS: Vitest.
- CI (GitHub Actions, macOS runner): fmt, clippy, lint, domain + use-case
  tests, schema freshness check, app build.

---

## 12. Milestones

| Milestone | Outcome |
|---|---|
| M0 Skeleton | Monorepo, Tauri window, CI green, domain model with TDD |
| M1 Script | Setup checks, channels, ideas, script via Claude CLI with sources, approval UI |
| M2 Video | edge-tts narration, word captions, Remotion core scenes, Commons photos, preview |
| M3 Publish | YouTube OAuth, private upload with metadata + attribution. **First Short published** |
| M4 Remote | Tray + Telegram approvals |
| M5 Polish | Private niche pack support, music ducking, diagnostics, remove-data, `.dmg` release |
