//! Behaviors the spec marks as uncertain and `design/behavior-decisions.md` lists under B.
//!
//! One named function per item. Its body is the current C# behavior and its doc comment names
//! the spec item. Rule code calls the function and never inlines the decision, so flipping one
//! item is a one-line change here plus its test.
