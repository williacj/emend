// ABOUTME: The words a failed run's card shows (FR-X-5, FR-X-7, ux-design.md J7): plain sentences
// ABOUTME: for the causes Emend recognises, with any provider or OS text quoted last.

//! A failed run's words are written here, or are a provider's or the OS's own text. Emend's own
//! words name no exit code, error code, module or process term, and quoted text always comes last
//! (ux-design.md §2, *Unattributed internal failure*, "The class").
//!
//! A provider failure is recognised only from an unsuccessful terminal result, by the shapes Claude
//! Code documents: <https://code.claude.com/docs/en/errors> for the message openings,
//! <https://code.claude.com/docs/en/headless> and
//! <https://code.claude.com/docs/en/agent-sdk/typescript> for `api_error_status` and the assistant
//! message's `error` category.

use crate::commands::path_confine::ConfineError;
use crate::store::log::{ErrorValue, FailureCause};
use crate::store::service::SidecarError;

pub const NOT_INSTALLED: &str =
    "Claude Code is not installed on this computer. Install it, then try again.";
const SIGN_IN: &str =
    "Your Claude Code sign-in is missing or has expired. Sign in to Claude Code again, then retry.";
const LIMIT: &str = "Claude Code's rate or usage limit was reached. Try again later.";
const TIMEOUT: &str = "The provider took too long to answer. Try again.";
const CONNECTION: &str =
    "The connection to the provider failed. Check your internet connection, then try again.";

const TIMEOUT_OPENINGS: [&str; 3] = [
    "Request timed out",
    "No response from API",
    "Stream idle timeout",
];

const CONNECTION_OPENINGS: [&str; 6] = [
    "Unable to connect to API",
    "Connection refused —",
    "Can't reach the API server —",
    "No internet route —",
    "Couldn't connect through your proxy",
    "Connection dropped",
];

const LIMIT_OPENINGS: [&str; 3] = [
    "You've hit your",
    "Request rejected (429)",
    "Server is temporarily limiting requests",
];

const SIGN_IN_OPENINGS: [&str; 7] = [
    "Not logged in",
    "Authentication required",
    "Login expired",
    "OAuth token revoked",
    "Failed to authenticate: OAuth",
    "Failed to authenticate. API Error: 401",
    "Please run /login · API Error: 401",
];

/// A failed run: its card's words, and what the log records in their place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunFailure {
    pub message: String,
    pub cause: FailureCause,
    pub error: Option<ErrorValue>,
}

impl RunFailure {
    pub fn new(cause: FailureCause, message: impl Into<String>) -> RunFailure {
        RunFailure {
            message: message.into(),
            cause,
            error: None,
        }
    }

    pub fn with_error(mut self, error: ErrorValue) -> RunFailure {
        self.error = Some(error);
        self
    }
}

/// The card's words for a turn the provider ended in error. `text` is the result's own text,
/// `status` its `api_error_status`, and `category` the `error` of the turn's latest assistant
/// message. An unrecognised cause is the provider's text alone.
pub fn provider_failure(text: &str, status: Option<u64>, category: Option<&str>) -> RunFailure {
    let opening = text.strip_prefix("API Error: ").unwrap_or(text);
    let opens_with = |openings: &[&str]| openings.iter().any(|o| opening.starts_with(o));
    let (cause, message) = if opening.starts_with("Invalid API key") {
        // A rejected API key is not the user's sign-in, though the provider calls it
        // authentication.
        (FailureCause::ProviderError, text.to_string())
    } else if opens_with(&TIMEOUT_OPENINGS) {
        (FailureCause::Timeout, TIMEOUT.to_string())
    } else if opens_with(&CONNECTION_OPENINGS) {
        (FailureCause::Connection, CONNECTION.to_string())
    } else if opens_with(&LIMIT_OPENINGS) || status == Some(429) || category == Some("rate_limit") {
        // The provider's text names when the limit resets.
        (FailureCause::Limit, quoting(LIMIT, text))
    } else if opens_with(&SIGN_IN_OPENINGS)
        || status == Some(401)
        || category == Some("authentication_failed")
    {
        (FailureCause::SignIn, SIGN_IN.to_string())
    } else {
        (FailureCause::ProviderError, text.to_string())
    };
    RunFailure::new(cause, message)
}

/// Emend's sentence followed by someone else's text, when there is any.
pub fn quoting(sentence: &str, text: impl std::fmt::Display) -> String {
    let text = text.to_string();
    if text.is_empty() {
        sentence.to_string()
    } else {
        format!("{sentence} {text}")
    }
}

/// A run refused because its documents could not be placed inside the project.
pub fn project_access(error: ConfineError) -> String {
    match error {
        ConfineError::Io(os) => quoting("Emend could not open the project folder.", os),
        _ => "Emend can only work on documents inside the project folder.".to_string(),
    }
}

/// A run refused, or concluded badly, because Emend's record of comments could not be used.
pub fn comment_records(error: SidecarError) -> String {
    let sentence = "Emend could not read or save this document's comments.";
    match error {
        SidecarError::Io(os) => quoting(sentence, os),
        _ => sentence.to_string(),
    }
}
