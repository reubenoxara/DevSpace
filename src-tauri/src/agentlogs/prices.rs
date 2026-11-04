//! Token prices, used only to split a session's cost across its agents. The
//! log reports the session's total cost exactly but nothing per agent, so
//! each agent's share is the session's cost in proportion to what its model
//! calls would cost at these prices. Only the ratios between them matter.
//!
//! Anthropic's first-party prices in US dollars per million tokens, from the
//! Claude API reference cached on 2026-10-06. A model not listed is weighted
//! with the usual ratios (cache read 0.1×, output 5× input).

use super::ModelCall;

/// Dollars per million tokens. Writing to the cache costs 1.25× input.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rates {
    pub input: f64,
    pub cache_read: f64,
    pub output: f64,
}

/// Longest prefix first, so `claude-opus-5-5` isn't read as `claude-opus-5`.
const RATES: &[(&str, Rates)] = &[
    ("claude-fable-5-1", rates(10.0, 0.25, 50.0)),
    ("claude-mythos-5-1", rates(10.0, 0.25, 50.0)),
    ("claude-fable-5", rates(10.0, 1.0, 50.0)),
    ("claude-opus-5-5", rates(4.0, 0.20, 20.0)),
    ("claude-opus-5", rates(5.0, 0.5, 25.0)),
    ("claude-opus-4", rates(5.0, 0.5, 25.0)),
    ("claude-sonnet-5-5", rates(2.0, 0.20, 10.0)),
    ("claude-sonnet-5", rates(2.0, 0.2, 10.0)),
    ("claude-sonnet-4", rates(3.0, 0.3, 15.0)),
    ("claude-haiku-5-5", rates(0.10, 0.01, 0.50)),
    ("claude-haiku-4", rates(1.0, 0.1, 5.0)),
];

const fn rates(input: f64, cache_read: f64, output: f64) -> Rates {
    Rates {
        input,
        cache_read,
        output,
    }
}

/// The usual ratios, for a model not in the table.
const OTHER: Rates = rates(1.0, 0.1, 5.0);

pub fn rates_for(model: Option<&str>) -> Rates {
    model
        .and_then(|m| RATES.iter().find(|(prefix, _)| m.starts_with(prefix)))
        .map_or(OTHER, |(_, r)| *r)
}

/// What a model call would cost at its model's prices, in dollars.
pub fn weight(call: &ModelCall) -> f64 {
    let r = rates_for(call.model.as_deref());
    (call.input_tokens as f64 * r.input
        + call.cache_creation_tokens as f64 * r.input * 1.25
        + call.cache_read_tokens as f64 * r.cache_read
        + call.output_tokens as f64 * r.output)
        / 1_000_000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agentlogs::Added;

    fn call(model: &str, input: u64, write: u64, read: u64, output: u64) -> ModelCall {
        ModelCall {
            at: None,
            model: Some(model.into()),
            input_tokens: input,
            cache_read_tokens: read,
            cache_creation_tokens: write,
            output_tokens: output,
            added_before: Added::default(),
        }
    }

    #[test]
    fn prices_a_call_at_its_models_rates() {
        let c = call(
            "claude-opus-5-5",
            1_000_000,
            1_000_000,
            1_000_000,
            1_000_000,
        );
        assert!((weight(&c) - (4.0 + 5.0 + 0.2 + 20.0)).abs() < 1e-9);
    }

    #[test]
    fn matches_the_longest_prefix() {
        assert_eq!(rates_for(Some("claude-opus-5-5")).input, 4.0);
        assert_eq!(rates_for(Some("claude-opus-5")).input, 5.0);
        assert_eq!(rates_for(Some("claude-sonnet-5-5-20261001")).input, 2.0);
        assert_eq!(rates_for(Some("<synthetic>")), OTHER);
        assert_eq!(rates_for(None), OTHER);
    }
}
