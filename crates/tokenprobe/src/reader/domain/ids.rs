//! Identifiers, each its own type.
//!
//! A request id, a message id, a session id and the others are all text on the
//! wire, and mixing one up with another silently joins the wrong records. Each
//! is a newtype that checks its text once, at the edge, so the rest of the
//! domain never holds an empty, oversized or control-laden id.
//!
//! An id is not empty, is not longer than `MAX_ID_BYTES` and has no control character (a line
//! break is one).
//!
//! # Errors
//!
//! [`IdError`] says why a text is not an id.
//!
//! - `Empty`: the text has no characters. A field that is missing is not an
//!   empty id; carry it as an absent value instead of building an id from it.
//! - `TooLong`: longer than the limit. Ids of this kind are short; an oversized
//!   value is a sign the wrong field was read.
//! - `ControlCharacter`: a character such as a line break or a tab. Ids are
//!   written on one line (see the canonical form of an observation key), so a
//!   control character would break that form. Strip it at the edge or reject
//!   the input there.

/// The longest an id may be, in bytes. The message of [`IdError::TooLong`]
/// is made from it.
const MAX_ID_BYTES: usize = 256;

/// Why a text is not an id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum IdError {
    /// The text is empty.
    #[error("an id cannot be empty")]
    Empty,
    /// The text is longer than the limit.
    #[error("an id cannot be longer than {} bytes", MAX_ID_BYTES)]
    TooLong,
    /// The text has a control character, a line break included.
    #[error("an id cannot contain a control character")]
    ControlCharacter,
}

/// Checks the one rule all text ids share.
pub(crate) fn validate(text: &str) -> Result<(), IdError> {
    if text.is_empty() {
        return Err(IdError::Empty);
    }
    if text.len() > MAX_ID_BYTES {
        return Err(IdError::TooLong);
    }
    if text.chars().any(char::is_control) {
        return Err(IdError::ControlCharacter);
    }
    Ok(())
}

/// The id a way to a prompt goes by, none when it cannot be used (ADR-161): the
/// ledger refuses one that is only space, too.
pub(crate) fn of_a_way<'a, T: TryFrom<&'a str>>(text: &'a str) -> Option<T> {
    let blank = text.trim().is_empty();
    (!blank).then(|| T::try_from(text).ok()).flatten()
}

/// Defines a text id: a newtype whose only way in is a checked `TryFrom<&str>`.
macro_rules! id_newtype {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(String);

        // The id of a message is only compared.
        #[allow(dead_code)]
        impl $name {
            /// The text of the id.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<&str> for $name {
            type Error = $crate::reader::domain::ids::IdError;

            fn try_from(text: &str) -> Result<Self, Self::Error> {
                $crate::reader::domain::ids::validate(text)?;
                Ok(Self(text.to_owned()))
            }
        }
    };
}
pub(crate) use id_newtype;

id_newtype!(
    /// The provider's id of one request. Observations that share it are one call.
    RequestId
);
id_newtype!(
    /// The provider's id of one message in a session record; with the request id
    /// it names one transcript observation.
    MessageId
);
id_newtype!(
    /// The id of a session, the unit a person thinks of as one sitting.
    SessionId
);
id_newtype!(
    /// The id of the prompt a call answers, so calls can be grouped by what was asked.
    PromptId
);
id_newtype!(
    /// The id of an agent, which names a run other than the main one.
    AgentId
);
id_newtype!(
    /// The name of the model a call used, as the provider reports it.
    ModelId
);
id_newtype!(
    /// The provider's id of one tool call.
    ToolCallId
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_of_257_bytes_is_too_long() {
        let text = "a".repeat(257);
        assert_eq!(MessageId::try_from(text.as_str()), Err(IdError::TooLong));
    }

    #[test]
    fn length_is_counted_in_bytes_not_characters() {
        // 129 two-byte characters are 258 bytes.
        let text = "é".repeat(129);
        assert_eq!(PromptId::try_from(text.as_str()), Err(IdError::TooLong));
    }

    #[test]
    fn line_break_is_a_control_character() {
        assert_eq!(AgentId::try_from("a\nb"), Err(IdError::ControlCharacter));
    }

    #[test]
    fn tab_is_a_control_character() {
        assert_eq!(RequestId::try_from("a\tb"), Err(IdError::ControlCharacter));
    }

    #[test]
    fn ids_of_the_same_kind_order_by_their_text() {
        let a = RequestId::try_from("a").expect("valid");
        let b = RequestId::try_from("b").expect("valid");
        assert!(a < b);
    }

    #[test]
    fn a_tool_call_id_reads_back_unchanged() {
        let id = ToolCallId::try_from("toolu_01").expect("valid");
        assert_eq!(id.as_str(), "toolu_01");
    }

    #[test]
    fn an_empty_tool_call_id_is_refused() {
        assert_eq!(ToolCallId::try_from(""), Err(IdError::Empty));
    }
}
