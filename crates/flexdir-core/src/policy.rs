//! Behaviors the spec marks as uncertain and `design/behavior-decisions.md` lists under B.
//!
//! One named function per item. Its body is the current C# behavior and its doc comment names
//! the spec item. Rule code calls the function and never inlines the decision, so flipping one
//! item is a one-line change here plus its test.

/// B-9 (spec 05 uncertain 4): a tab-strip wheel delta in whole 120-unit notches, by truncating
/// integer division. Precision touchpads send deltas under 120 and so never move the strip.
pub fn tab_strip_wheel_notches(delta: i32) -> i32 {
    delta / 120
}
