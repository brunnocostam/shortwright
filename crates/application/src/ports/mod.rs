pub mod narrator;
pub mod script_writer;

pub use narrator::{
    NarratedSegment, Narration, NarrationRequest, Narrator, NarratorError, WordTiming,
};
pub use script_writer::{
    IdeaRequest, IdeaSuggestion, ScriptRequest, ScriptWriter, ScriptWriterError, Usage,
    WriterBrief, Written,
};
