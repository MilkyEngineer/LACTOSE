//! The two ends of input as plain values: directed cases, then random scripts against a
//! model, whose seed a failure prints.

mod queue;
mod sender;

use lactose_input::{Actions, PlayerInput};

/// A sample told from every other by its yaw, holding what `held` has bits for.
fn sample(yaw: u16, held: u32) -> PlayerInput {
    let mut sample = PlayerInput { held: Actions::from_bits(held), ..PlayerInput::IDLE };
    sample.yaw.0 = yaw;
    sample
}
