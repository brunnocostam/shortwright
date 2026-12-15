//! Test doubles shared by the adapters' unit tests.

use std::collections::VecDeque;
use std::sync::Mutex;

use async_trait::async_trait;

use crate::process::{CommandRunner, Invocation, RunError, RunOutput};

/// Fake runner: returns queued results and records every invocation.
#[derive(Default)]
pub struct FakeRunner {
    responses: Mutex<VecDeque<Result<RunOutput, RunError>>>,
    calls: Mutex<Vec<Invocation>>,
}

impl FakeRunner {
    pub fn with(responses: Vec<Result<RunOutput, RunError>>) -> Self {
        Self {
            responses: Mutex::new(responses.into()),
            calls: Mutex::default(),
        }
    }

    pub fn calls(&self) -> Vec<Invocation> {
        self.calls.lock().unwrap().clone()
    }
}

#[async_trait]
impl CommandRunner for FakeRunner {
    async fn run(&self, invocation: &Invocation) -> Result<RunOutput, RunError> {
        self.calls.lock().unwrap().push(invocation.clone());
        self.responses
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected extra invocation")
    }
}
