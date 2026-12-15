//! Unit tests for the Edge TTS narrator, using a fake speech engine.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;

use async_trait::async_trait;
use shortwright_application::ports::{NarrationRequest, Narrator, NarratorError, WordTiming};
use shortwright_domain::VoiceId;

use super::{EdgeTtsConfig, EdgeTtsNarrator, EngineError, RawWord, SpeechClip, SpeechEngine};

const VOICE: &str = "pt-BR-AntonioNeural";
/// 6000 bytes of 48 kbit/s MP3 = exactly 1 second.
const ONE_SECOND_OF_AUDIO: usize = 6000;

enum Reply {
    Clip(SpeechClip),
    Fail(EngineError),
    Hang,
}

/// Fake engine: plays queued replies and records `(text, voice)` per call.
#[derive(Default)]
struct FakeEngine {
    replies: Mutex<VecDeque<Reply>>,
    calls: Mutex<Vec<(String, String)>>,
}

impl FakeEngine {
    fn with(replies: Vec<Reply>) -> Self {
        Self {
            replies: Mutex::new(replies.into()),
            calls: Mutex::default(),
        }
    }

    fn calls(&self) -> Vec<(String, String)> {
        self.calls.lock().unwrap().clone()
    }
}

#[async_trait]
impl SpeechEngine for FakeEngine {
    async fn synthesize(&self, ssml_text: &str, voice: &str) -> Result<SpeechClip, EngineError> {
        self.calls
            .lock()
            .unwrap()
            .push((ssml_text.to_owned(), voice.to_owned()));
        let reply = self
            .replies
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected extra synthesize call");
        match reply {
            Reply::Clip(clip) => Ok(clip),
            Reply::Fail(error) => Err(error),
            Reply::Hang => {
                tokio::time::sleep(Duration::from_secs(5)).await;
                unreachable!("the narrator should have timed out")
            }
        }
    }
}

fn clip(audio_bytes: usize, fill: u8, words: &[(&str, u64, u64)]) -> Reply {
    Reply::Clip(SpeechClip {
        audio_mp3: vec![fill; audio_bytes],
        words: words
            .iter()
            .map(|&(text, offset_ms, duration_ms)| RawWord {
                text: text.to_owned(),
                offset_ticks: offset_ms * 10_000,
                duration_ticks: duration_ms * 10_000,
            })
            .collect(),
    })
}

fn request(segments: &[&str]) -> NarrationRequest {
    NarrationRequest {
        voice: VoiceId::new(VOICE).unwrap(),
        segments: segments.iter().map(|&s| s.to_owned()).collect(),
    }
}

fn narrator(engine: FakeEngine) -> EdgeTtsNarrator<FakeEngine> {
    EdgeTtsNarrator::with_engine(
        EdgeTtsConfig {
            timeout_per_segment: Duration::from_millis(50),
            max_attempts: 2,
        },
        engine,
    )
}

fn word(text: &str, start_ms: u64, end_ms: u64) -> WordTiming {
    WordTiming {
        text: text.to_owned(),
        start: Duration::from_millis(start_ms),
        end: Duration::from_millis(end_ms),
    }
}

#[tokio::test]
async fn single_segment_maps_audio_words_and_duration() {
    let engine = FakeEngine::with(vec![clip(
        ONE_SECOND_OF_AUDIO,
        1,
        &[("Olá", 100, 300), ("mundo", 450, 400)],
    )]);
    let narrator = narrator(engine);

    let narration = narrator.narrate(&request(&["Olá mundo"])).await.unwrap();

    assert_eq!(narration.audio_mp3, vec![1; ONE_SECOND_OF_AUDIO]);
    assert_eq!(narration.duration, Duration::from_secs(1));
    assert_eq!(narration.segments.len(), 1);
    assert_eq!(narration.segments[0].start, Duration::ZERO);
    assert_eq!(narration.segments[0].end, Duration::from_secs(1));
    assert_eq!(
        narration.segments[0].words,
        vec![word("Olá", 100, 400), word("mundo", 450, 850)]
    );
    assert_eq!(
        narrator.engine.calls(),
        vec![("Olá mundo".to_owned(), VOICE.to_owned())]
    );
}

#[tokio::test]
async fn later_segments_are_shifted_by_the_audio_before_them() {
    let engine = FakeEngine::with(vec![
        clip(ONE_SECOND_OF_AUDIO * 2, 1, &[("Gancho", 0, 500)]),
        clip(ONE_SECOND_OF_AUDIO, 2, &[("Cena", 200, 300)]),
    ]);

    let narration = narrator(engine)
        .narrate(&request(&["Gancho", "Cena"]))
        .await
        .unwrap();

    let mut expected_audio = vec![1; ONE_SECOND_OF_AUDIO * 2];
    expected_audio.extend(vec![2; ONE_SECOND_OF_AUDIO]);
    assert_eq!(narration.audio_mp3, expected_audio);
    assert_eq!(narration.duration, Duration::from_secs(3));
    let second = &narration.segments[1];
    assert_eq!(second.start, Duration::from_secs(2));
    assert_eq!(second.end, Duration::from_secs(3));
    assert_eq!(second.words, vec![word("Cena", 2200, 2500)]);
}

#[tokio::test]
async fn text_is_xml_escaped_for_the_service_and_unescaped_in_words() {
    let engine = FakeEngine::with(vec![clip(
        ONE_SECOND_OF_AUDIO,
        1,
        &[
            ("Grêmio", 0, 100),
            ("&amp;", 100, 100),
            ("<Náutico>", 200, 100),
        ],
    )]);
    let narrator = narrator(engine);

    let narration = narrator
        .narrate(&request(&["Grêmio & <Náutico>"]))
        .await
        .unwrap();

    assert_eq!(narrator.engine.calls()[0].0, "Grêmio &amp; &lt;Náutico&gt;");
    let texts: Vec<_> = narration.segments[0]
        .words
        .iter()
        .map(|w| w.text.as_str())
        .collect();
    // "&" alone has no letters, so it is not a caption word.
    assert_eq!(texts, vec!["Grêmio", "<Náutico>"]);
}

#[tokio::test]
async fn punctuation_only_boundaries_are_dropped() {
    let engine = FakeEngine::with(vec![clip(
        ONE_SECOND_OF_AUDIO,
        1,
        &[
            ("Gol", 0, 100),
            ("!", 100, 10),
            ("—", 110, 10),
            ("2005", 200, 300),
        ],
    )]);

    let narration = narrator(engine)
        .narrate(&request(&["Gol! — 2005"]))
        .await
        .unwrap();

    let texts: Vec<_> = narration.segments[0]
        .words
        .iter()
        .map(|w| w.text.as_str())
        .collect();
    assert_eq!(texts, vec!["Gol", "2005"]);
}

#[tokio::test]
async fn blank_segment_is_rejected_before_calling_the_service() {
    let narrator = narrator(FakeEngine::default());

    let result = narrator.narrate(&request(&["Gancho", "   "])).await;

    assert_eq!(result, Err(NarratorError::BlankSegment { index: 1 }));
    assert_eq!(narrator.engine.calls().len(), 0);
}

#[tokio::test]
async fn transient_failure_is_retried() {
    let engine = FakeEngine::with(vec![
        Reply::Fail(EngineError::Connect("connection reset".to_owned())),
        clip(ONE_SECOND_OF_AUDIO, 1, &[("Gol", 0, 100)]),
    ]);
    let narrator = narrator(engine);

    let narration = narrator.narrate(&request(&["Gol"])).await.unwrap();

    assert_eq!(narration.duration, Duration::from_secs(1));
    assert_eq!(narrator.engine.calls().len(), 2);
}

#[tokio::test]
async fn persistent_connection_failure_means_unavailable() {
    let engine = FakeEngine::with(vec![
        Reply::Fail(EngineError::Connect("offline".to_owned())),
        Reply::Fail(EngineError::Connect("offline".to_owned())),
    ]);

    let result = narrator(engine).narrate(&request(&["Gol"])).await;

    assert_eq!(
        result,
        Err(NarratorError::Unavailable("offline".to_owned()))
    );
}

#[tokio::test]
async fn protocol_failure_means_failed() {
    let engine = FakeEngine::with(vec![
        Reply::Fail(EngineError::Protocol("bad message".to_owned())),
        Reply::Fail(EngineError::Protocol("bad message".to_owned())),
    ]);

    let result = narrator(engine).narrate(&request(&["Gol"])).await;

    assert_eq!(result, Err(NarratorError::Failed("bad message".to_owned())));
}

#[tokio::test]
async fn empty_audio_points_at_the_voice() {
    let engine = FakeEngine::with(vec![clip(0, 0, &[]), clip(0, 0, &[])]);

    let result = narrator(engine).narrate(&request(&["Gol"])).await;

    let Err(NarratorError::Failed(reason)) = result else {
        panic!("expected Failed, got {result:?}");
    };
    assert!(reason.contains(VOICE), "{reason}");
}

#[tokio::test]
async fn hanging_service_times_out() {
    let engine = FakeEngine::with(vec![Reply::Hang, Reply::Hang]);

    let result = narrator(engine).narrate(&request(&["Gol"])).await;

    assert_eq!(
        result,
        Err(NarratorError::Timeout(Duration::from_millis(50)))
    );
}

/// Calls the real Microsoft service. Run with:
/// `cargo test -p shortwright-adapters real_edge -- --ignored --nocapture`
#[tokio::test]
#[ignore = "network: calls the real Edge TTS service"]
async fn real_edge_tts_narrates_portuguese() {
    let narrator = EdgeTtsNarrator::new(EdgeTtsConfig::default());
    let narration = narrator
        .narrate(&request(&[
            "Maio de 2005. O Grêmio precisava de um milagre.",
            "Com sete jogadores em campo, aconteceu a Batalha dos Aflitos.",
        ]))
        .await
        .unwrap();

    let path = std::env::temp_dir().join("shortwright-narration.mp3");
    std::fs::write(&path, &narration.audio_mp3).unwrap();
    println!("audio: {} ({:?})", path.display(), narration.duration);
    for segment in &narration.segments {
        println!("segment {:?}..{:?}", segment.start, segment.end);
        for w in &segment.words {
            println!("  {:>7.2}s {}", w.start.as_secs_f64(), w.text);
        }
    }

    assert!(narration.duration > Duration::from_secs(3));
    assert_eq!(narration.segments.len(), 2);
    assert!(narration.segments.iter().all(|s| !s.words.is_empty()));
}
